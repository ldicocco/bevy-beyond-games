//! A network cable you can pull: a TCP proxy between a client and a server,
//! on a thread of its own, that can be cut, stalled and restored.
//!
//! Cut: every connection through it is closed, and new ones are closed as
//! soon as they arrive, as when a device loses power. Stalled: connections
//! stay open but no byte passes, as when a cable is pulled somewhere in
//! between or a device hangs; only timeouts notice.

use std::net::SocketAddr;
use std::thread::JoinHandle;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// What the cable lets through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CableState {
    Connected,
    Stalled,
    Cut,
}

/// The proxy. Clients connect to [`Cable::addr`] instead of the server.
pub struct Cable {
    addr: SocketAddr,
    state: watch::Sender<CableState>,
    thread: Option<JoinHandle<()>>,
}

impl Cable {
    /// Starts a proxy on an OS-assigned port of 127.0.0.1 that forwards to
    /// `target`.
    pub fn start(target: SocketAddr) -> std::io::Result<Cable> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0"))?;
        let addr = listener.local_addr()?;
        let (state, watch) = watch::channel(CableState::Connected);
        let thread = std::thread::Builder::new()
            .name("cable".into())
            .spawn(move || runtime.block_on(accept(listener, target, watch)))?;
        Ok(Cable {
            addr,
            state,
            thread: Some(thread),
        })
    }

    /// Where clients connect.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Connects, stalls or cuts the cable.
    pub fn set(&self, state: CableState) {
        self.state.send_replace(state);
    }

    /// What the cable lets through now.
    pub fn state(&self) -> CableState {
        *self.state.borrow()
    }
}

impl Drop for Cable {
    fn drop(&mut self) {
        // Closing the channel ends the proxy's tasks and its thread.
        let (closed, _) = watch::channel(CableState::Cut);
        drop(std::mem::replace(&mut self.state, closed));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn accept(
    listener: TcpListener,
    target: SocketAddr,
    mut state: watch::Receiver<CableState>,
) {
    loop {
        let client = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((client, _)) => client,
                Err(_) => continue,
            },
            changed = state.changed() => match changed {
                Ok(()) => continue,
                Err(_) => return, // the cable was dropped
            },
        };
        if *state.borrow() == CableState::Cut {
            continue; // dropped at once: the far end is unreachable
        }
        let Ok(server) = TcpStream::connect(target).await else {
            continue;
        };
        tokio::spawn(forward(client, server, state.clone()));
    }
}

/// Copies bytes both ways while the cable is connected, pauses while it is
/// stalled, and closes both sockets when it is cut.
async fn forward(
    client: TcpStream,
    server: TcpStream,
    mut state: watch::Receiver<CableState>,
) {
    let _ = (client.set_nodelay(true), server.set_nodelay(true));
    let (mut client_in, mut client_out) = client.into_split();
    let (mut server_in, mut server_out) = server.into_split();
    let mut up = [0u8; 4096];
    let mut down = [0u8; 4096];
    loop {
        let current = *state.borrow_and_update();
        match current {
            CableState::Cut => return,
            CableState::Stalled => {
                if state.changed().await.is_err() {
                    return;
                }
            }
            CableState::Connected => {
                tokio::select! {
                    n = client_in.read(&mut up) => match n {
                        Ok(n) if n > 0 => {
                            if server_out.write_all(&up[..n]).await.is_err() {
                                return;
                            }
                        }
                        _ => return,
                    },
                    n = server_in.read(&mut down) => match n {
                        Ok(n) if n > 0 => {
                            if client_out.write_all(&down[..n]).await.is_err() {
                                return;
                            }
                        }
                        _ => return,
                    },
                    changed = state.changed() => if changed.is_err() {
                        return;
                    },
                }
            }
        }
    }
}
