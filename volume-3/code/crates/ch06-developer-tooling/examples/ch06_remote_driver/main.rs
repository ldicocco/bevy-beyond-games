// harness: headless timeout=240
//! Drives the production cell from outside, the way a user would: key
//! presses, console commands, a screenshot, diagnostics, and a clean
//! shutdown, all over the Bevy Remote Protocol with `bevy_brp_extras`.
//!
//! The program starts itself a second time with `--app`: that process is
//! the windowed cell with the developer tools, on a free port given in
//! `BRP_EXTRAS_PORT`. The first process is the client, and exits when the
//! application has shut down. At the end it prints the application's audit
//! log: every command, and who sent it.
//!
//! With `--mcp PATH`, the client speaks the Model Context Protocol to
//! `bevy_brp_mcp` (installed with `cargo install bevy_brp_mcp`) at PATH,
//! which launches the application itself and offers BRP as tools.
//!
//! Run with: `cargo run -p ch06-developer-tooling --example ch06_remote_driver`

use std::fs::File;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use ch06_developer_tooling::cell_app;
use serde_json::{Value, json};

mod mcp;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--app") {
        cell_app(false).run();
        return;
    }
    let port = free_port();
    let result = match args.iter().position(|a| a == "--mcp") {
        Some(i) => {
            let server = args.get(i + 1).expect("--mcp needs the server's path");
            mcp::session(Path::new(server), port)
        }
        None => brp_session(port),
    };
    if let Err(error) = result {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

/// A port nobody listens on: the system picks one for a socket bound to
/// port 0. BRP's server fails silently on a busy port.
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("no free port");
    listener.local_addr().expect("no address").port()
}

// ANCHOR: client
/// A JSON-RPC 2.0 client for BRP, as in Volume 1, Chapter 17, that can
/// also send a batch: several requests in one HTTP request.
pub struct Brp {
    url: String,
    agent: ureq::Agent,
}

impl Brp {
    pub fn new(port: u16) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .build();
        Self {
            url: format!("http://127.0.0.1:{port}/"),
            agent: config.into(),
        }
    }

    fn request(id: usize, method: &str, params: Value) -> Value {
        let mut request = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if !params.is_null() {
            request["params"] = params;
        }
        request
    }

    fn post(&self, body: Value) -> Result<Value, String> {
        let mut response = self.agent.post(&self.url).send_json(body);
        let response = response.as_mut().map_err(|e| e.to_string())?;
        response.body_mut().read_json().map_err(|e| e.to_string())
    }

    /// One request; its `error` becomes an `Err` with the server's message.
    pub fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        unpack(self.post(Self::request(1, method, params))?)
    }

    /// Several requests in one batch. The server still answers them one
    /// after the other, one per frame.
    pub fn batch(
        &self,
        calls: &[(&str, Value)],
    ) -> Result<Vec<Result<Value, String>>, String> {
        let body: Vec<Value> = calls
            .iter()
            .enumerate()
            .map(|(id, (method, params))| Self::request(id, method, params.clone()))
            .collect();
        let replies = self.post(Value::Array(body))?;
        let mut replies = replies.as_array().cloned().ok_or("not a batch reply")?;
        replies.sort_by_key(|reply| reply["id"].as_u64());
        Ok(replies.into_iter().map(unpack).collect())
    }
}

fn unpack(response: Value) -> Result<Value, String> {
    match response.get("error") {
        Some(error) => Err(error["message"].as_str().unwrap_or("error").to_string()),
        None => Ok(response["result"].clone()),
    }
}
// ANCHOR_END: client

/// Starts this program again as the application, with its log in a file.
fn launch_app(port: u16, log: &Path) -> Child {
    let log = File::create(log).expect("cannot create the log file");
    Command::new(std::env::current_exe().expect("no executable"))
        .arg("--app")
        .env("BRP_EXTRAS_PORT", port.to_string())
        .stdout(log.try_clone().expect("cannot share the log file"))
        .stderr(log)
        .spawn()
        .expect("cannot start the application")
}

/// Polls `rpc.discover` until the server answers, and returns the names of
/// its methods.
fn wait_for_server(brp: &Brp, app: &mut Child) -> Result<Vec<String>, String> {
    let start = Instant::now();
    loop {
        if let Ok(discovered) = brp.call("rpc.discover", Value::Null) {
            let methods = discovered["methods"].as_array().into_iter().flatten();
            return Ok(methods
                .filter_map(|m| m["name"].as_str().map(String::from))
                .collect());
        }
        if let Ok(Some(status)) = app.try_wait() {
            return Err(format!("the application exited early: {status}"));
        }
        if start.elapsed() > Duration::from_secs(90) {
            return Err("no BRP server after 90 s".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn brp_session(port: u16) -> Result<(), String> {
    let dir = std::env::temp_dir().join("ch06-remote-driver");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let log = dir.join("app.log");
    let mut app = launch_app(port, &log);
    let brp = Brp::new(port);

    // ANCHOR: discover
    let methods = wait_for_server(&brp, &mut app)?;
    let extras = methods
        .iter()
        .filter(|m| m.starts_with("brp_extras/"))
        .count();
    println!(
        "BRP is up: {} methods, {extras} from bevy_brp_extras",
        methods.len()
    );
    // ANCHOR_END: discover

    let schedules = brp.call("schedule.list", Value::Null)?;
    let count = |key: &str| schedules[key].as_array().map_or(0, Vec::len);
    println!(
        "schedule.list: {} schedules; running now, so not available: {}",
        count("schedule_labels"),
        schedules["unavailable_schedule_labels"]
    );

    // ANCHOR: keys
    // A batch: the server answers its requests one after the other, one per
    // frame, so the key press lands between the two status reports.
    let replies = brp.batch(&[
        ("cell.status", Value::Null),
        ("brp_extras/send_keys", json!({ "keys": ["Space"] })),
        ("cell.status", Value::Null),
    ])?;
    let (before, after) = (replies[0].clone()?, replies[2].clone()?);
    println!(
        "frame {}: paused {}; send_keys Space; frame {}: paused {}",
        before["frame"], before["paused"], after["frame"], after["paused"]
    );
    // ANCHOR_END: keys

    // ANCHOR: commands
    for line in ["speed 8", "resume", "fail oven --for 60", "fail presss"] {
        match brp.call("cell.command", json!({ "line": line })) {
            Ok(reply) => println!("cell.command {line:?}: {}", reply["reply"]),
            Err(error) => println!("cell.command {line:?} failed: {error}"),
        }
    }
    // ANCHOR_END: commands

    // Three seconds of real time are 24 simulated seconds at 8x.
    std::thread::sleep(Duration::from_secs(3));
    let status = brp.call("cell.status", Value::Null)?;
    print_status(&status);

    // ANCHOR: screenshot
    let path = dir.join("cell.png");
    let asked = Instant::now();
    let shot = brp.call(
        "brp_extras/screenshot",
        json!({ "path": path.to_string_lossy() }),
    )?;
    let (width, height) = png_size(&path)?;
    println!(
        "screenshot: {} after {} ms, {width} x {height} pixels",
        shot["status"].as_str().unwrap_or("?"),
        asked.elapsed().as_millis()
    );
    // ANCHOR_END: screenshot

    // ANCHOR: shutdown
    let diagnostics = brp.call("brp_extras/get_diagnostics", Value::Null)?;
    println!(
        "diagnostics: {:.0} fps, {:.1} ms per frame (averages), frame {}",
        diagnostics["fps"]["average"].as_f64().unwrap_or(0.0),
        diagnostics["frame_time_ms"]["average"]
            .as_f64()
            .unwrap_or(0.0),
        diagnostics["frame_count"].as_f64().unwrap_or(0.0)
    );
    let bye = brp.call("brp_extras/shutdown", Value::Null)?;
    let asked = Instant::now();
    let exit = app.wait().map_err(|e| e.to_string())?;
    println!("shutdown: {}", bye["message"].as_str().unwrap_or("?"));
    println!(
        "the application exited ({exit}) {} ms later",
        asked.elapsed().as_millis()
    );
    // ANCHOR_END: shutdown

    print_audit(&log);
    Ok(())
}

/// A PNG's size, from its header: the IHDR chunk's first eight bytes.
fn png_size(path: &Path) -> Result<(u32, u32), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let field = |at: usize| -> Result<u32, String> {
        let raw = bytes.get(at..at + 4).ok_or("not a PNG")?;
        Ok(u32::from_be_bytes(raw.try_into().map_err(|_| "not a PNG")?))
    };
    Ok((field(16)?, field(20)?))
}

fn print_status(status: &Value) {
    let names = |list: &Value, f: &dyn Fn(&Value) -> String| -> String {
        let items: Vec<String> = list.as_array().into_iter().flatten().map(f).collect();
        items.join(", ")
    };
    println!(
        "cell.status at t {} s: {}; belts {}",
        status["time_s"],
        names(&status["stations"], &|s| format!(
            "{} {}",
            s["name"].as_str().unwrap_or("?"),
            s["state"].as_str().unwrap_or("?")
        )),
        names(&status["belts"], &|b| format!(
            "{}/{}",
            b["parts"], b["capacity"]
        )),
    );
}

/// The application's audit lines, without timestamps and colors.
fn print_audit(log: &Path) {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    println!("audit log of the application:");
    for line in text.lines() {
        let line = strip_ansi(line);
        if let Some((_, audit)) = line.split_once("audit: ") {
            println!("  {audit}");
        }
    }
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

// Run with `cargo test -p ch06-developer-tooling --examples`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_leaves_out_missing_params() {
        let plain = Brp::request(3, "cell.status", Value::Null);
        assert_eq!(
            plain,
            json!({ "jsonrpc": "2.0", "id": 3, "method": "cell.status" })
        );
        let with = Brp::request(0, "cell.command", json!({ "line": "pause" }));
        assert_eq!(with["params"]["line"], "pause");
    }

    #[test]
    fn a_reply_is_its_result_or_its_error_message() {
        let ok = json!({ "jsonrpc": "2.0", "id": 1, "result": { "reply": "done" } });
        assert_eq!(unpack(ok), Ok(json!({ "reply": "done" })));
        let refused = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": { "code": -32600, "message": "this server is read-only" }
        });
        assert_eq!(unpack(refused), Err("this server is read-only".to_string()));
        // A result of null is still a result.
        assert_eq!(unpack(json!({ "id": 1, "result": null })), Ok(Value::Null));
    }

    #[test]
    fn colors_are_stripped_from_log_lines() {
        let line = "\u{1b}[2m2026-11-22T10:00:00Z\u{1b}[0m \u{1b}[32m INFO\u{1b}[0m \
                    \u{1b}[2maudit\u{1b}[0m: remote: speed 8 -> running at 8x";
        assert_eq!(
            strip_ansi(line),
            "2026-11-22T10:00:00Z  INFO audit: remote: speed 8 -> running at 8x"
        );
        assert_eq!(strip_ansi("plain"), "plain");
    }
}
