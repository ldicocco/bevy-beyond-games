//! A network cable you can pull (as in Chapter 13): a TCP proxy between a
//! controller and the twin, on a thread of its own, here listening on an
//! address of your choice, so that a PLC in a container can reach it.

use std::net::SocketAddr;
use std::thread::JoinHandle;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{oneshot, watch};

/// The proxy. Clients connect to [`Cable::addr`] instead of the server.
pub struct Cable {
    addr: SocketAddr,
    cut: watch::Sender<bool>,
    /// Ends the proxy when the cable is dropped. Only the cable holds it: the
    /// switches handed out hold `cut`, and may outlive it.
    shutdown: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Cable {
    /// Starts a proxy on `listen` that forwards to `target`.
    pub fn start(listen: SocketAddr, target: SocketAddr) -> std::io::Result<Cable> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = runtime.block_on(TcpListener::bind(listen))?;
        let addr = listener.local_addr()?;
        let (cut, watch) = watch::channel(false);
        let (shutdown, stopped) = oneshot::channel();
        let thread =
            std::thread::Builder::new()
                .name("cable".into())
                .spawn(move || {
                    runtime.block_on(async {
                        tokio::select! {
                            _ = accept(listener, target, watch) => {}
                            _ = stopped => {}
                        }
                    });
                })?;
        Ok(Cable {
            addr,
            cut,
            shutdown: Some(shutdown),
            thread: Some(thread),
        })
    }

    /// Where clients connect.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Cuts the cable (`true`): every connection closes, new ones close as
    /// soon as they arrive. `false` plugs it back in.
    pub fn cut(&self, cut: bool) {
        self.cut.send_replace(cut);
    }

    /// A switch for the fault suite.
    pub fn switch(&self) -> impl Fn(bool) + Send + Sync + 'static {
        let cut = self.cut.clone();
        move |on| {
            cut.send_replace(on);
        }
    }
}

impl Drop for Cable {
    fn drop(&mut self) {
        // Ends the proxy's accept loop and its thread; the runtime goes with
        // the thread, and the connections with the runtime.
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn accept(
    listener: TcpListener,
    target: SocketAddr,
    mut cut: watch::Receiver<bool>,
) {
    loop {
        let client = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((client, _)) => client,
                Err(_) => continue,
            },
            changed = cut.changed() => match changed {
                Ok(()) => continue,
                Err(_) => return, // the cable was dropped
            },
        };
        if *cut.borrow() {
            continue; // dropped at once: the far end is unreachable
        }
        let Ok(server) = TcpStream::connect(target).await else {
            continue;
        };
        tokio::spawn(forward(client, server, cut.clone()));
    }
}

/// Copies bytes both ways until the cable is cut.
async fn forward(client: TcpStream, server: TcpStream, mut cut: watch::Receiver<bool>) {
    let _ = (client.set_nodelay(true), server.set_nodelay(true));
    let (mut client_in, mut client_out) = client.into_split();
    let (mut server_in, mut server_out) = server.into_split();
    let mut up = [0u8; 4096];
    let mut down = [0u8; 4096];
    while !*cut.borrow_and_update() {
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
            changed = cut.changed() => if changed.is_err() {
                return;
            },
        }
    }
}
