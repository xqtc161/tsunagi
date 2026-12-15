//! every ssh channel has a task that waits for `PendingMenu::start` to hand it a child and its PTY.
//! the task forwards inputs to a menu and terminal output back to a client,
//! then reaps the child when a menu exits or a client disconnects

use std::{collections::HashMap, io, net::SocketAddr, sync::Arc, time::Duration};

use portable_pty::{Child, CommandBuilder, MasterPty, PtyPair, PtySize, native_pty_system};
use russh::keys::{HashAlg, PrivateKey};
use russh::{
    Channel, ChannelMsg, ChannelReadHalf,
    server::{self, Msg, Server},
};
use tokio::{io::AsyncWriteExt, net::TcpListener, sync::oneshot, task};
use tokio_util::io::SyncIoBridge;

use crate::registry::Registry;

pub async fn run(registry: Registry) -> Result<(), Box<dyn std::error::Error>> {
    let host_key = PrivateKey::read_openssh_file("ssh_host_ed25519_key")
        .map_err(|err| format!("Failed to load ssh_host_ed25519_key: {err}"))?;

    let fingerprint = host_key.public_key().fingerprint(HashAlg::Sha256);

    let config = server::Config {
        inactivity_timeout: Some(Duration::from_mins(20)),
        auth_rejection_time: Duration::from_secs(3),
        auth_rejection_time_initial: Some(Duration::ZERO),
        keys: vec![host_key],
        ..Default::default()
    };

    let listener = TcpListener::bind("127.0.0.1:4242").await?;

    tracing::info!(address = %listener.local_addr()?, %fingerprint, "tsunagi SSH listening");

    TsunagiServer {
        registry: Arc::new(registry),
    }
    .run_on_socket(Arc::new(config), &listener)
    .await?;

    Ok(())
}

struct TsunagiServer {
    registry: Arc<Registry>,
}

struct Client {
    registry: Arc<Registry>,
    pending: HashMap<russh::ChannelId, PendingMenu>,
}

impl Server for TsunagiServer {
    type Handler = Client;

    /// give each connection its own pending menus and access to the shared registry
    fn new_client(&mut self, _: Option<SocketAddr>) -> Self::Handler {
        Client {
            registry: Arc::clone(&self.registry),
            pending: HashMap::new(),
        }
    }
}

#[allow(clippy::unused_async_trait_impl)]
impl server::Handler for Client {
    type Error = russh::Error;

    /// allow login only if the verified key belongs to a maintainer of this ASN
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

    /// track channel so its later PTY and shell requests reach the same menu
    async fn channel_open_session(
        &mut self,
        channel: russh::Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        self.pending.insert(channel.id(), PendingMenu::new(channel));

        reply.accept().await;

        Ok(())
    }

    /// reserve a PTY matching the client's terminal before the menu starts
    async fn pty_request(
        &mut self,
        channel: russh::ChannelId,
        term: &str,
        col_width: u32,
        row_height: u32,
        pix_width: u32,
        pix_height: u32,
        _: &[(russh::Pty, u32)],
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        let Some(menu) = self.pending.get_mut(&channel) else {
            return session.channel_failure(channel);
        };

        let size = pty_size(col_width, row_height, pix_width, pix_height);

        match menu.allocate(term, size) {
            Ok(()) => session.channel_success(channel),
            Err(error) => {
                tracing::warn!(%error, ?channel, "pty request failed");
                session.channel_failure(channel)
            }
        }
    }

    /// start interactive menu when the client asks for a shell
    async fn shell_request(
        &mut self,
        channel: russh::ChannelId,
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        let Some(menu) = self.pending.remove(&channel) else {
            return session.channel_failure(channel);
        };

        match menu.start() {
            Ok(()) => session.channel_success(channel),
            Err(error) => {
                tracing::warn!(%error, ?channel, "could not start menu");
                session.channel_failure(channel)
            }
        }
    }

    /// release pending resources if the channel closes before menu starts
    async fn channel_close(
        &mut self,
        channel: russh::ChannelId,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        self.pending.remove(&channel);
        Ok(())
    }
}

fn pty_size(cols: u32, rows: u32, width: u32, height: u32) -> PtySize {
    let dimension = |value| u16::try_from(value).unwrap_or(u16::MAX);

    PtySize {
        rows: if rows == 0 { 24 } else { dimension(rows) },
        cols: if cols == 0 { 80 } else { dimension(cols) },
        pixel_width: dimension(width),
        pixel_height: dimension(height),
    }
}

/// holds optional pty pair and term type tuple
/// and tokio oneshot sender
struct PendingMenu {
    terminal: Option<(PtyPair, String)>,
    start: oneshot::Sender<Menu>,
}

impl PendingMenu {
    /// wait for menu handoff while watching for an early disconnect.
    fn new(mut channel: Channel<Msg>) -> Self {
        let (start, mut ready) = oneshot::channel::<Menu>();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;

                    menu = &mut ready => {
                        if let Ok(menu) = menu
                            && let Err(error) = menu.run(channel).await {
                            tracing::debug!(%error, "menu session ended");
                        }
                        return;
                    }
                    message = channel.wait() => {
                        if matches!(message, Some(ChannelMsg::Close | ChannelMsg::Eof) | None) {
                            return;
                        }
                    }
                }
            }
        });
        Self {
            terminal: None,
            start,
        }
    }

    /// save PTY and TERM value for later shell request
    fn allocate(&mut self, term: &str, size: PtySize) -> io::Result<()> {
        if self.terminal.is_some() {
            return Err(io::Error::other("channel already has a PTY"));
        }

        let pair = native_pty_system()
            .openpty(size)
            .map_err(io::Error::other)?;

        self.terminal = Some((pair, term.to_owned()));

        Ok(())
    }

    /// spawn menu on its PTY and hand it to the task that owns the ssh channel
    fn start(self) -> io::Result<()> {
        let (pair, term) = self
            .terminal
            .ok_or_else(|| io::Error::other("menu requires a PTY"))?;

        let mut command = CommandBuilder::new(std::env::current_exe()?.with_file_name("menu"));
        command.env("TERM", term);

        let reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;

        let child = pair
            .slave
            .spawn_command(command)
            .map_err(io::Error::other)?;

        let menu = Menu {
            master: pair.master,
            child,
            reader,
            writer,
        };

        self.start.send(menu).map_err(|menu| {
            task::spawn_blocking(move || reap(menu.child, true));
            io::Error::other("ssh channel closed before menu started")
        })
    }
}

struct Menu {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    reader: Box<dyn io::Read + Send>,
    writer: Box<dyn io::Write + Send>,
}

impl Menu {
    /// relay terminal io and reap child on exit or disconnect
    async fn run(self, channel: Channel<Msg>) -> io::Result<()> {
        let Self {
            master,
            child,
            mut reader,
            mut writer,
        } = self;
        let (mut output, to_ssh) = tokio::io::duplex(8192);
        let (input, from_ssh) = tokio::io::duplex(8192);

        let read_terminal =
            task::spawn_blocking(move || io::copy(&mut reader, &mut SyncIoBridge::new(to_ssh)));
        task::spawn_blocking(move || io::copy(&mut SyncIoBridge::new(from_ssh), &mut writer));

        let (requests, replies) = channel.split();

        let drained = tokio::select! {
            result = forward_input(requests, input, master) => result.map(|()| false),
            result = async {
                tokio::io::copy(&mut output, &mut replies.make_writer()).await?;
                read_terminal.await??;
                Ok::<_, io::Error>(())
            } => result.map(|()| true),
        };

        drop(output);

        let terminate = !matches!(drained, Ok(true));

        let finish = async {
            let status = task::spawn_blocking(move || reap(child, terminate)).await??;
            if drained? {
                replies
                    .exit_status(status)
                    .await
                    .map_err(io::Error::other)?;
                replies.eof().await.map_err(io::Error::other)?;
            }
            Ok(())
        }
        .await;

        finish.and(replies.close().await.map_err(io::Error::other))
    }
}

async fn forward_input(
    mut requests: ChannelReadHalf,
    input: tokio::io::DuplexStream,
    master: Box<dyn MasterPty + Send>,
) -> io::Result<()> {
    let mut input = Some(input);

    while let Some(message) = requests.wait().await {
        match message {
            ChannelMsg::Data { data } => {
                if let Some(writer) = &mut input {
                    writer.write_all(&data).await?;
                }
            }
            ChannelMsg::WindowChange {
                col_width,
                row_height,
                pix_width,
                pix_height,
            } => {
                master
                    .resize(pty_size(col_width, row_height, pix_width, pix_height))
                    .map_err(io::Error::other)?;
            }
            ChannelMsg::Eof => drop(input.take()),
            ChannelMsg::Close => break,
            _ => {}
        }
    }
    Ok(())
}

fn reap(mut child: Box<dyn Child + Send + Sync>, terminate: bool) -> io::Result<u32> {
    if terminate && child.try_wait()?.is_none() {
        child.kill()?;
    }
    Ok(child.wait()?.exit_code())
}
