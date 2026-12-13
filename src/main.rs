use std::net::IpAddr;
use std::{collections::HashMap, net::SocketAddr, sync::Arc, time::Duration};

use russh::keys::{Algorithm, PrivateKey, PublicKey};
use russh::server::{self, Server};
use tokio::net::TcpListener;

use registry::Registry;

mod auth;
mod registry;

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

#[derive(Clone, Default)]
struct TsunagiServer {
    registry: std::sync::Arc<Registry>,
}

impl Server for TsunagiServer {
    type Handler = Self;

    fn new_client(&mut self, _: Option<SocketAddr>) -> Self::Handler {
        self.clone()
    }
}

impl server::Handler for TsunagiServer {
    type Error = russh::Error;

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: server::VerifiedPublicKey<'_>,
    ) -> Result<server::Auth, Self::Error> {
        Ok(if self.registry.authorizes(user, key.public_key) {
            server::Auth::Accept
        } else {
            server::Auth::reject()
        })
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    let registry = Registry::new(String::from("/home/xqtc/git/networking/registry"));
    let config = server::Config {
        inactivity_timeout: Some(Duration::from_mins(20)),
        auth_rejection_time: Duration::from_secs(3),
        auth_rejection_time_initial: Some(Duration::ZERO),
        keys: vec![PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)?],
        ..Default::default()
    };

    let listener = TcpListener::bind("127.0.0.1:2222").await?;
    tracing::info!(address = %listener.local_addr()?, "tsunagi SSH listening");
    TsunagiServer::default()
        .run_on_socket(Arc::new(config), &listener)
        .await?;
    Ok(())
}
