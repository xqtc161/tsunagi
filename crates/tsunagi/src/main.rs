use std::net::IpAddr;

use registry::Registry;

mod registry;
mod ssh;

struct Session {
    enabled: bool,
    wireguard: SessionWireguard,
    bgp: SessionBgp,
}

struct SessionWireguard {}
struct SessionBgp {}
struct Mnter {
    name: String,
    sessions: Vec<Session>,
}

struct Config {
    gh_access_token: String,
    repo_url: String,
    registry_path: String,
    listen_addr: IpAddr,
    listen_port: u32,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(std::io::stderr)
        .init();

    let registry = Registry::new("/home/xqtc/git/networking/registry");
    ssh::run(registry).await
}
