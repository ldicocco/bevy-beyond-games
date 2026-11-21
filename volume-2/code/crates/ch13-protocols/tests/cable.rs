//! The cable between a client and a server on localhost: it lets bytes
//! through, closes every connection when cut, holds them while stalled.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use ch13_protocols::cable::{Cable, CableState};

/// A server that echoes what it reads, on a free port of 127.0.0.1.
fn echo_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut buffer = [0u8; 256];
                while let Ok(n @ 1..) = stream.read(&mut buffer) {
                    if stream.write_all(&buffer[..n]).is_err() {
                        return;
                    }
                }
            });
        }
    });
    addr
}

/// A client through the cable. The timeout only keeps a broken test from
/// hanging: every read below returns as soon as the cable acts.
fn client(cable: &Cable) -> TcpStream {
    let stream = TcpStream::connect(cable.addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
}

fn echo(stream: &mut TcpStream, text: &[u8]) -> Vec<u8> {
    stream.write_all(text).unwrap();
    let mut answer = vec![0; text.len()];
    stream.read_exact(&mut answer).unwrap();
    answer
}

/// Whether the cable closed the connection: the next read sees its end.
fn closed(stream: &mut TcpStream) -> bool {
    let mut byte = [0u8; 1];
    matches!(stream.read(&mut byte), Ok(0) | Err(_))
}

#[test]
fn a_connected_cable_lets_bytes_through_both_ways() {
    let cable = Cable::start(echo_server()).unwrap();
    assert_eq!(cable.state(), CableState::Connected);
    let mut stream = client(&cable);
    assert_eq!(echo(&mut stream, b"ping"), b"ping");
    assert_eq!(echo(&mut stream, b"pong"), b"pong");
}

#[test]
fn a_cut_closes_every_connection_until_it_is_restored() {
    let cable = Cable::start(echo_server()).unwrap();
    let mut before = client(&cable);
    assert_eq!(echo(&mut before, b"ping"), b"ping");
    cable.set(CableState::Cut);
    assert_eq!(cable.state(), CableState::Cut);
    assert!(closed(&mut before));
    // A device without power: new connections are closed at once.
    assert!(closed(&mut client(&cable)));
    cable.set(CableState::Connected);
    let mut after = client(&cable);
    assert_eq!(echo(&mut after, b"again"), b"again");
}

#[test]
fn a_stall_keeps_the_connection_and_delivers_after_it() {
    let cable = Cable::start(echo_server()).unwrap();
    let mut stream = client(&cable);
    assert_eq!(echo(&mut stream, b"ping"), b"ping");
    cable.set(CableState::Stalled);
    stream.write_all(b"held").unwrap();
    cable.set(CableState::Connected);
    let mut answer = [0u8; 4];
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"held");
}
