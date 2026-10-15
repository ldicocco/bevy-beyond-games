//! A tiny stand-in for a manufacturing execution system (MES): an HTTP/1.1
//! server on localhost, on a plain thread, that publishes the current shift's
//! production orders as JSON and accepts "start order" requests.
//!
//! Its answers follow a script, so that the example's output is the same on
//! every run: the first poll gets revision 1 of the order list, the second
//! finds the MES in maintenance (HTTP 503), and later polls get revision 2.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};

/// The token the MES expects in the `Authorization` header.
pub const TOKEN: &str = "line-1-display";

// ANCHOR: api_types
/// The JSON document behind `GET /api/shifts/current/orders`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShiftOrders {
    pub shift: String,
    pub revision: u32,
    pub orders: Vec<OrderLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderLine {
    pub id: String,
    pub product: String,
    pub quantity: u32,
    pub due: String,
    pub status: String,
}

/// The body of `POST /api/orders/{id}/start`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartOrder {
    pub station: String,
}
// ANCHOR_END: api_types

pub struct Mes {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<u32>,
}

impl Mes {
    /// Stops the server and returns how many requests it answered.
    pub fn shutdown(self) -> u32 {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the thread, which is waiting in `accept`.
        let _ = TcpStream::connect(self.addr);
        self.thread.join().expect("MES thread panicked")
    }
}

/// Binds to a free port on localhost and starts the server thread.
pub fn start() -> Mes {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("local address");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let thread = std::thread::spawn(move || {
        let mut state = MesState::default();
        for stream in listener.incoming() {
            if stop_flag.load(Ordering::SeqCst) {
                break;
            }
            if let Ok(stream) = stream {
                // One connection at a time is plenty for a stand-in.
                let _ = handle(stream, &mut state);
            }
        }
        state.requests
    });
    println!("MES: listening on 127.0.0.1 (OS-assigned port)");
    Mes { addr, stop, thread }
}

#[derive(Default)]
struct MesState {
    requests: u32,
    polls: u32,
    started: Vec<String>,
}

fn handle(stream: TcpStream, state: &mut MesState) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut parts = request_line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let (mut content_length, mut authorized) = (0, false);
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').unwrap_or((header, ""));
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => content_length = value.trim().parse().unwrap_or(0),
            "authorization" => authorized = value.trim() == format!("Bearer {TOKEN}"),
            _ => {}
        }
    }
    let mut body = vec![0; content_length];
    reader.read_exact(&mut body)?;
    state.requests += 1;

    let (status, json) = if !authorized {
        (
            "401 Unauthorized",
            r#"{"error":"missing or wrong token"}"#.to_string(),
        )
    } else {
        route(method, path, &body, state)
    };
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{json}",
        json.len()
    )
}

fn route(
    method: &str,
    path: &str,
    body: &[u8],
    state: &mut MesState,
) -> (&'static str, String) {
    let start_id = path
        .strip_prefix("/api/orders/")
        .and_then(|rest| rest.strip_suffix("/start"));
    match (method, path, start_id) {
        ("GET", "/api/shifts/current/orders", _) => {
            state.polls += 1;
            if state.polls == 2 {
                return (
                    "503 Service Unavailable",
                    r#"{"error":"maintenance"}"#.into(),
                );
            }
            let orders = orders(if state.polls == 1 { 1 } else { 2 }, &state.started);
            ("200 OK", serde_json::to_string(&orders).expect("serialize"))
        }
        ("POST", _, Some(id)) => match serde_json::from_slice::<StartOrder>(body) {
            Ok(start) => {
                state.started.push(id.to_string());
                let reply = format!(
                    r#"{{"order":"{id}","station":"{}","status":"running"}}"#,
                    start.station
                );
                ("202 Accepted", reply)
            }
            Err(_) => (
                "400 Bad Request",
                r#"{"error":"expected {\"station\": ...}"}"#.into(),
            ),
        },
        _ => ("404 Not Found", r#"{"error":"no such resource"}"#.into()),
    }
}

/// The order list in a given revision. Orders someone started are running.
fn orders(revision: u32, started: &[String]) -> ShiftOrders {
    let line = |id: &str, product: &str, quantity, due: &str, status: &str| OrderLine {
        id: id.into(),
        product: product.into(),
        quantity,
        due: due.into(),
        status: if started.iter().any(|s| s == id) {
            "running"
        } else {
            status
        }
        .into(),
    };
    let orders = if revision == 1 {
        vec![
            line("PO-4711", "bracket-A", 120, "09:30", "released"),
            line("PO-4712", "bracket-B", 80, "11:00", "released"),
            line("PO-4713", "housing-C", 40, "13:15", "planned"),
        ]
    } else {
        // Planning moved PO-4712 to the next shift and added a rework order.
        vec![
            line("PO-4711", "bracket-A", 120, "09:30", "released"),
            line("PO-4713", "housing-C", 40, "13:15", "released"),
            line("PO-4714", "bracket-A", 60, "14:00", "released"),
        ]
    };
    ShiftOrders {
        shift: "2026-10-15 early".into(),
        revision,
        orders,
    }
}
