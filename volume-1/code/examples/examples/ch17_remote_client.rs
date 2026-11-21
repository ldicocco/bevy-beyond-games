// harness: headless timeout=30
//! A Bevy Remote Protocol client that inspects and drives a production line.
//!
//! To be runnable unattended, this example starts the `ch17_remote_server` app
//! itself, on a background thread and a free local port. Everything after that
//! is a plain HTTP client (`ureq` + `serde_json`) speaking JSON-RPC 2.0, exactly
//! as a dashboard, a test harness or a script in another language would.
//!
//! Demonstrates: `rpc.discover`, `world.query`, custom methods (`line.step`,
//! `line.status`), `world.mutate_components`, a streaming `+watch` request,
//! `world.get_resources`, and stopping the app with `world.write_message`.
//!
//! Run with: `cargo run --example ch17_remote_client`

use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

// The server example, compiled into this binary as a module. Its `main` and
// argument parsing are not used here, hence the `allow`.
#[allow(dead_code)]
#[path = "ch17_remote_server.rs"]
mod server;

fn main() -> Result<()> {
    // ANCHOR: start_server
    // Ask the OS for a free port so we never collide with another BRP app.
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let server_thread = thread::spawn(move || {
        server::build_app(server::ServerOptions {
            port,
            // A safety net: the server stops by itself if we never tell it to.
            exit_after: Some(Duration::from_secs(30)),
            start_paused: true,
            read_only: false,
            log_status: false,
        })
        .run()
    });
    let brp = BrpClient::new(format!("http://127.0.0.1:{port}/"));
    brp.wait_until_ready()?;
    println!("server is up on a free local port\n");
    // ANCHOR_END: start_server

    // ANCHOR: discover
    let discovery = brp.call("rpc.discover", Value::Null)?;
    let mut methods: Vec<&str> = discovery["methods"]
        .as_array()
        .context("methods array")?
        .iter()
        .filter_map(|m| m["name"].as_str())
        .collect();
    methods.sort_unstable();
    println!("== rpc.discover: {} methods", methods.len());
    for chunk in methods.chunks(3) {
        println!("   {}", chunk.join(", "));
    }
    // ANCHOR_END: discover

    // ANCHOR: query
    let params = json!({
        "data": {
            "components": ["production_line::Station", "bevy_ecs::name::Name"]
        },
        "filter": { "with": ["production_line::Counters"] }
    });
    let stations = brp.call("world.query", params)?;
    println!("\n== world.query: stations");
    let mut welding = None;
    for row in stations.as_array().context("query rows")? {
        let name = row["components"]["bevy_ecs::name::Name"]
            .as_str()
            .unwrap_or("?");
        let station = &row["components"]["production_line::Station"];
        println!("   entity {:<12} {name:<9} {station}", row["entity"]);
        if name == "Welding" {
            welding = Some(row["entity"].clone());
        }
    }
    let welding = welding.context("no Welding station")?;
    // ANCHOR_END: query

    // ANCHOR: step
    println!("\n== line.step {{\"ticks\": 600}}");
    println!("   {}", brp.call("line.step", json!({ "ticks": 600 }))?);
    print_status(&brp)?;
    // ANCHOR_END: step

    // ANCHOR: mutate
    println!("\n== world.mutate_components: Welding cycle_ticks 6 -> 4");
    brp.call(
        "world.mutate_components",
        json!({
            "entity": welding,
            "component": "production_line::Station",
            "path": "cycle_ticks",
            "value": 4
        }),
    )?;
    // ANCHOR_END: mutate

    // ANCHOR: watch
    println!("\n== world.get_components+watch on Welding's Counters");
    let mut stream = brp.watch(
        "world.get_components+watch",
        json!({ "entity": welding, "components": ["production_line::Counters"] }),
    )?;
    for _ in 0..3 {
        brp.call("line.step", json!({ "ticks": 400 }))?;
        let update = stream.next_event()?;
        println!(
            "   update: {}",
            update["components"]["production_line::Counters"]
        );
    }
    drop(stream); // Closing the connection ends the watch on the server.
    // ANCHOR_END: watch

    print_status(&brp)?;

    println!("\n== world.get_resources production_line::LineKpis");
    let kpis = brp.call(
        "world.get_resources",
        json!({ "resource": "production_line::LineKpis" }),
    )?;
    println!("   {kpis}");

    // ANCHOR: errors
    println!("\n== an invalid request: line.step without params");
    match brp.call("line.step", Value::Null) {
        Ok(result) => println!("   unexpected success: {result}"),
        Err(error) => println!("   {error}"),
    }
    // ANCHOR_END: errors

    // ANCHOR: exit
    println!("\n== world.write_message bevy_app::app::AppExit");
    brp.call(
        "world.write_message",
        json!({ "message": "bevy_app::app::AppExit", "value": "Success" }),
    )?;
    let exit = server_thread.join().expect("server thread panicked");
    println!("   server app returned {exit:?}");
    // ANCHOR_END: exit
    Ok(())
}

fn print_status(brp: &BrpClient) -> Result<()> {
    let status = brp.call("line.status", Value::Null)?;
    println!("\n== line.status");
    println!(
        "   tick {}, {} parts finished, {} parts/100 ticks, bottleneck: {}",
        status["tick"],
        status["finished_parts"],
        status["parts_per_100_ticks"],
        status["bottleneck"].as_str().unwrap_or("?")
    );
    for s in status["stations"].as_array().context("stations")? {
        println!(
            // `Value` ignores width and precision, so convert to numbers first.
            "   {:<9} cycle {} ticks  utilization {:.2}  {:>4} parts  {}",
            s["name"].as_str().unwrap_or("?"),
            s["cycle_ticks"].as_u64().unwrap_or(0),
            s["utilization"].as_f64().unwrap_or(0.0),
            s["parts_done"].as_u64().unwrap_or(0),
            s["state"].as_str().unwrap_or("?"),
        );
    }
    Ok(())
}

// ANCHOR: client
/// A minimal JSON-RPC 2.0 client for BRP: one HTTP POST per request.
struct BrpClient {
    url: String,
    agent: ureq::Agent,
}

impl BrpClient {
    fn new(url: String) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .build();
        Self {
            url,
            agent: config.into(),
        }
    }

    fn request(method: &str, params: Value) -> Value {
        let mut request = json!({ "jsonrpc": "2.0", "id": 1, "method": method });
        if !params.is_null() {
            request["params"] = params;
        }
        request
    }

    /// Sends a request and returns its `result`, or turns its `error` into an Err.
    fn call(&self, method: &str, params: Value) -> Result<Value> {
        let response: Value = self
            .agent
            .post(&self.url)
            .send_json(Self::request(method, params))?
            .body_mut()
            .read_json()?;
        if let Some(error) = response.get("error") {
            bail!("{method} failed: {error}");
        }
        Ok(response["result"].clone())
    }
}
// ANCHOR_END: client

impl BrpClient {
    fn wait_until_ready(&self) -> Result<()> {
        for _ in 0..100 {
            if self.call("rpc.discover", Value::Null).is_ok() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        bail!("the BRP server did not come up")
    }
}

// ANCHOR: watch_client
impl BrpClient {
    /// Starts a watching request. The HTTP response stays open and delivers
    /// server-sent events: one `data: {...}` line per update.
    fn watch(&self, method: &str, params: Value) -> Result<EventStream> {
        let response = self
            .agent
            .post(&self.url)
            .send_json(Self::request(method, params))?;
        let reader = BufReader::new(response.into_body().into_reader());
        Ok(EventStream {
            lines: Box::new(reader.lines()),
        })
    }
}

struct EventStream {
    lines: Box<dyn Iterator<Item = std::io::Result<String>>>,
}

impl EventStream {
    fn next_event(&mut self) -> Result<Value> {
        for line in self.lines.by_ref() {
            if let Some(data) = line?.strip_prefix("data: ") {
                let response: Value = serde_json::from_str(data)?;
                return Ok(response["result"].clone());
            }
        }
        bail!("event stream closed")
    }
}
// ANCHOR_END: watch_client

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn stream(text: &str) -> EventStream {
        EventStream {
            lines: Box::new(Cursor::new(text.to_string()).lines()),
        }
    }

    #[test]
    fn request_omits_null_params() {
        let request = BrpClient::request("rpc.discover", Value::Null);
        assert_eq!(
            request,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "rpc.discover" })
        );
        let request = BrpClient::request("line.step", json!({ "ticks": 5 }));
        assert_eq!(request["params"], json!({ "ticks": 5 }));
    }

    #[test]
    fn event_stream_returns_the_result_of_each_data_line() {
        let mut events = stream(
            ": a comment\n\
             data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"n\":1}}\n\
             \n\
             data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"n\":2}}\n",
        );
        assert_eq!(events.next_event().unwrap(), json!({ "n": 1 }));
        assert_eq!(events.next_event().unwrap(), json!({ "n": 2 }));
        let closed = events.next_event().unwrap_err();
        assert_eq!(closed.to_string(), "event stream closed");
    }

    #[test]
    fn event_stream_reports_malformed_json() {
        assert!(stream("data: {not json}\n").next_event().is_err());
    }
}
