//! Gives the Windows exe its icon and the details Explorer shows under
//! Properties > Details.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico")
        .set("ProductName", "Secret Tunnel")
        .set("FileDescription", "Secret Tunnel: play LAN games with friends over the internet")
        .set("LegalCopyright", "Copyright (c) 2026 Tristan Russell")
        .set("OriginalFilename", "secret-tunnel.exe")
        .set("InternalName", "secret-tunnel");
    if let Err(e) = res.compile() {
        // Building without the icon beats not building at all.
        println!("cargo:warning=couldn't add the Windows icon: {e}");
    }
}
