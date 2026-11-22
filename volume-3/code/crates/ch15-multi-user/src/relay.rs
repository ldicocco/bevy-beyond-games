//! A UDP relay that counts what passes through it.
//!
//! The trial puts one between a client and the server, so that every
//! networking stack is measured the same way, by the bytes and packets that
//! reach the wire, whatever its own statistics count. The relay forwards
//! datagrams unchanged in both directions.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// IPv4 and UDP headers, which each datagram also costs on a real network.
pub const HEADER_BYTES: u64 = 28;

#[derive(Default)]
pub struct Counters {
    pub up_bytes: AtomicU64,
    pub up_packets: AtomicU64,
    pub down_bytes: AtomicU64,
    pub down_packets: AtomicU64,
}

/// A snapshot of the counters.
#[derive(Clone, Copy, Debug, Default)]
pub struct Traffic {
    pub up_bytes: u64,
    pub up_packets: u64,
    pub down_bytes: u64,
    pub down_packets: u64,
}

impl Traffic {
    /// Bytes on the wire, headers included, from server to client.
    pub fn down_wire(&self) -> u64 {
        self.down_bytes + self.down_packets * HEADER_BYTES
    }

    pub fn up_wire(&self) -> u64 {
        self.up_bytes + self.up_packets * HEADER_BYTES
    }

    pub fn since(&self, earlier: &Self) -> Self {
        Self {
            up_bytes: self.up_bytes - earlier.up_bytes,
            up_packets: self.up_packets - earlier.up_packets,
            down_bytes: self.down_bytes - earlier.down_bytes,
            down_packets: self.down_packets - earlier.down_packets,
        }
    }
}

pub struct Relay {
    pub addr: SocketAddr,
    counters: Arc<Counters>,
    stop: Arc<AtomicBool>,
}

impl Relay {
    /// Listens on a free port of localhost and forwards to `server`. One
    /// relay serves one client.
    pub fn start(server: SocketAddr) -> std::io::Result<Self> {
        let front = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let back = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        back.connect(server)?;
        let timeout = Some(Duration::from_millis(5));
        front.set_read_timeout(timeout)?;
        back.set_read_timeout(timeout)?;
        let addr = front.local_addr()?;
        let counters = Arc::new(Counters::default());
        let stop = Arc::new(AtomicBool::new(false));
        let client: Arc<Mutex<Option<SocketAddr>>> = Arc::default();

        // Client to server.
        {
            let (front, back) = (front.try_clone()?, back.try_clone()?);
            let (counters, stop, client) =
                (counters.clone(), stop.clone(), client.clone());
            thread::spawn(move || {
                let mut buffer = [0u8; 2048];
                while !stop.load(Ordering::Relaxed) {
                    if let Ok((len, from)) = front.recv_from(&mut buffer) {
                        *client.lock().unwrap() = Some(from);
                        counters.up_bytes.fetch_add(len as u64, Ordering::Relaxed);
                        counters.up_packets.fetch_add(1, Ordering::Relaxed);
                        let _ = back.send(&buffer[..len]);
                    }
                }
            });
        }
        // Server to client.
        {
            let (counters, stop) = (counters.clone(), stop.clone());
            thread::spawn(move || {
                let mut buffer = [0u8; 2048];
                while !stop.load(Ordering::Relaxed) {
                    if let Ok(len) = back.recv(&mut buffer)
                        && let Some(to) = *client.lock().unwrap()
                    {
                        counters.down_bytes.fetch_add(len as u64, Ordering::Relaxed);
                        counters.down_packets.fetch_add(1, Ordering::Relaxed);
                        let _ = front.send_to(&buffer[..len], to);
                    }
                }
            });
        }
        Ok(Self {
            addr,
            counters,
            stop,
        })
    }

    pub fn traffic(&self) -> Traffic {
        let c = &self.counters;
        Traffic {
            up_bytes: c.up_bytes.load(Ordering::Relaxed),
            up_packets: c.up_packets.load(Ordering::Relaxed),
            down_bytes: c.down_bytes.load(Ordering::Relaxed),
            down_packets: c.down_packets.load(Ordering::Relaxed),
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_relay_forwards_and_counts_both_ways() {
        let server = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        for socket in [&server, &client] {
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
        }
        let relay = Relay::start(server.local_addr().unwrap()).unwrap();
        let mut buffer = [0u8; 64];

        // The relay counts a datagram before it forwards it, so once it has
        // arrived, the counters show it.
        client.send_to(b"hello", relay.addr).unwrap();
        let (len, from) = server.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..len], b"hello");
        let before = relay.traffic();
        server.send_to(b"welcome back", from).unwrap();
        let (len, _) = client.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..len], b"welcome back");

        let traffic = relay.traffic();
        assert_eq!((traffic.up_bytes, traffic.up_packets), (5, 1));
        assert_eq!((traffic.down_bytes, traffic.down_packets), (12, 1));
        assert_eq!(traffic.up_wire(), 5 + HEADER_BYTES);
        assert_eq!(traffic.down_wire(), 12 + HEADER_BYTES);
        let since = traffic.since(&before);
        assert_eq!((since.up_packets, since.down_packets), (0, 1));
    }
}
