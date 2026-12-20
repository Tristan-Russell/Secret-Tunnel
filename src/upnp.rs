//! Ask the home router to open the host's port (UPnP), so friends can
//! reach it without changing router settings by hand.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use igd_next::PortMappingProtocol;
use igd_next::aio::Gateway;
use igd_next::aio::tokio::{Tokio, search_gateway};

pub struct Mapping {
    gateway: Gateway<Tokio>,
    port: u16,
    pub external_ip: Option<IpAddr>,
}

pub async fn open_port(local_ip: IpAddr, port: u16) -> Option<Mapping> {
    let mut opts = igd_next::SearchOptions::default();
    opts.timeout = Some(Duration::from_secs(3));
    let gateway = match search_gateway(opts).await {
        Ok(g) => g,
        Err(e) => {
            tracing::info!("No router answered the automatic port request ({e}).");
            return None;
        }
    };
    let local = SocketAddr::new(local_ip, port);
    // Some routers refuse permanent mappings, so fall back to a long lease.
    let mut res = gateway
        .add_port(PortMappingProtocol::UDP, port, local, 0, "secret-tunnel")
        .await;
    if res.is_err() {
        res = gateway
            .add_port(
                PortMappingProtocol::UDP,
                port,
                local,
                24 * 3600,
                "secret-tunnel",
            )
            .await;
    }
    if let Err(e) = res {
        tracing::info!("The router didn't open port {port} automatically ({e}).");
        return None;
    }
    let external_ip = gateway.get_external_ip().await.ok();
    tracing::info!("Router opened UDP port {port} automatically.");
    Some(Mapping {
        gateway,
        port,
        external_ip,
    })
}

impl Mapping {
    pub async fn close(self) {
        let _ = self
            .gateway
            .remove_port(PortMappingProtocol::UDP, self.port)
            .await;
    }
}
