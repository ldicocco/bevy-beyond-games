//! The cable can be dropped while a switch it handed out still lives.

use std::time::{Duration, Instant};

use ch19_commissioning::cable::Cable;

#[test]
fn a_cable_drops_although_its_switch_lives_on() {
    let target = "127.0.0.1:9".parse().unwrap();
    let cable = Cable::start("127.0.0.1:0".parse().unwrap(), target).unwrap();
    let switch = cable.switch();
    switch(true);
    let started = Instant::now();
    drop(cable);
    assert!(started.elapsed() < Duration::from_secs(2));
    switch(false);
}

/// Bytes pass both ways while the cable is in; cut, the connection closes
/// and new ones are dropped at once; plugged back in, it carries again.
#[test]
fn a_cable_carries_bytes_until_it_is_cut() {
    use std::io::{ErrorKind, Read, Write};
    use std::net::{TcpListener, TcpStream};

    // An echo server on a free port of localhost.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = server.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let Ok(mut stream) = stream else { return };
            std::thread::spawn(move || {
                let mut buf = [0u8; 64];
                while let Ok(n @ 1..) = stream.read(&mut buf) {
                    if stream.write_all(&buf[..n]).is_err() {
                        return;
                    }
                }
            });
        }
    });
    let cable = Cable::start("127.0.0.1:0".parse().unwrap(), target).unwrap();
    let connect = || {
        let stream = TcpStream::connect(cable.addr()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream
    };
    let echo = |stream: &mut TcpStream| -> std::io::Result<Vec<u8>> {
        stream.write_all(b"ping")?;
        let mut buf = [0u8; 4];
        stream.read_exact(&mut buf)?;
        Ok(buf.to_vec())
    };
    let mut client = connect();
    assert_eq!(echo(&mut client).unwrap(), b"ping");

    cable.cut(true);
    // The proxy closes the connection: the next read ends, or sees a reset,
    // well before it would time out (which would mean it is still open).
    let closed = |stream: &mut TcpStream| match stream.read(&mut [0u8; 4]) {
        Ok(n) => n == 0,
        Err(error) => {
            !matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
        }
    };
    assert!(closed(&mut client));
    assert!(closed(&mut connect()));

    cable.cut(false);
    let mut client = connect();
    assert_eq!(echo(&mut client).unwrap(), b"ping");
}
