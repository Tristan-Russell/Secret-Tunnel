//! QUIC setup and the byte pump between a game's TCP socket and a stream.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::net::TcpStream;

use crate::proto::ALPN;

// ring builds anywhere with no extra tools (aws-lc-rs needs CMake/NASM on
// some setups). It lacks post-quantum key exchange, which is fine for games.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn transport() -> Result<quinn::TransportConfig> {
    let mut t = quinn::TransportConfig::default();
    t.keep_alive_interval(Some(Duration::from_secs(3)));
    t.max_idle_timeout(Some(Duration::from_secs(12).try_into()?));
    t.max_concurrent_bidi_streams(1024u32.into());
    Ok(t)
}

/// Host side: a fresh self-signed certificate each run. Traffic is
/// encrypted; who may join is decided by the room code.
pub fn server_config() -> Result<quinn::ServerConfig> {
    let ck = rcgen::generate_simple_self_signed(vec!["secret-tunnel".to_string()])?;
    let cert = CertificateDer::from(ck.cert.der().to_vec());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
    let mut tls = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let mut cfg = quinn::ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls)?));
    cfg.transport_config(Arc::new(transport()?));
    Ok(cfg)
}

pub fn client_config() -> Result<quinn::ClientConfig> {
    let p = provider();
    let mut tls = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyHostCert(p)))
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let mut cfg = quinn::ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
    cfg.transport_config(Arc::new(transport()?));
    Ok(cfg)
}

/// Hosts use a throwaway certificate, so there is nothing to check it
/// against. The handshake signature is still verified.
#[derive(Debug)]
struct AnyHostCert(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyHostCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// Listen on one UDP port for both IPv4 and IPv6 players. Windows makes
/// IPv6 sockets IPv6-only by default, so that is switched off by hand.
pub fn server_endpoint(port: u16) -> Result<quinn::Endpoint> {
    let dual = || -> std::io::Result<std::net::UdpSocket> {
        let s = socket2::Socket::new(
            socket2::Domain::IPV6,
            socket2::Type::DGRAM,
            Some(socket2::Protocol::UDP),
        )?;
        s.set_only_v6(false)?;
        s.bind(&SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, port)).into())?;
        Ok(s.into())
    };
    let socket = match dual() {
        Ok(s) => s,
        Err(_) => UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?,
    };
    let endpoint = quinn::Endpoint::new(
        quinn::EndpointConfig::default(),
        Some(server_config()?),
        socket,
        Arc::new(quinn::TokioRuntime),
    )?;
    Ok(endpoint)
}

/// Copy bytes both ways between a game socket and a tunnel stream until
/// either side closes.
pub async fn pump(mut tcp: TcpStream, send: quinn::SendStream, recv: quinn::RecvStream) {
    use std::sync::atomic::Ordering;
    struct Link;
    impl Drop for Link {
        fn drop(&mut self) {
            crate::report::ACTIVE_LINKS.fetch_sub(1, Ordering::Relaxed);
        }
    }
    crate::report::ACTIVE_LINKS.fetch_add(1, Ordering::Relaxed);
    let _link = Link;
    let _ = tcp.set_nodelay(true);
    let mut stream = tokio::io::join(recv, send);
    match tokio::io::copy_bidirectional(&mut tcp, &mut stream).await {
        Ok((up, down)) => tracing::debug!("connection closed ({up} bytes up, {down} bytes down)"),
        Err(e) => tracing::debug!("connection ended: {e}"),
    }
}

/// This computer's address on its local network, found without sending
/// anything (connecting a UDP socket only picks a route).
pub fn local_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect(SocketAddr::from(([1, 1, 1, 1], 53))).ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}

/// This network's public address, asked of api.ipify.org (which only sees
/// the address the request comes from). `None` if it can't be reached.
pub async fn public_ip() -> Option<IpAddr> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let ask = async {
        let mut s = TcpStream::connect("api.ipify.org:80").await.ok()?;
        s.write_all(b"GET / HTTP/1.0\r\nHost: api.ipify.org\r\nUser-Agent: secret-tunnel\r\n\r\n")
            .await
            .ok()?;
        let mut body = Vec::new();
        s.take(4096).read_to_end(&mut body).await.ok()?;
        let text = String::from_utf8_lossy(&body);
        let (head, ip) = text.split_once("\r\n\r\n")?;
        if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
            return None;
        }
        ip.trim().parse::<IpAddr>().ok()
    };
    tokio::time::timeout(Duration::from_secs(4), ask)
        .await
        .ok()
        .flatten()
}
