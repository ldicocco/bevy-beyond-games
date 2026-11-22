//! The same session through `bevy_brp_mcp`: this program speaks the Model
//! Context Protocol to the server, as an AI assistant would, and the server
//! launches the cell and speaks BRP to it.
//!
//! MCP is JSON-RPC 2.0 too, here over the server's standard input and
//! output, one message per line. A client initializes the session, lists
//! the tools, and calls them by name with JSON arguments.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

// ANCHOR: mcp_client
/// A minimal MCP client over a child process's stdin and stdout.
struct Mcp {
    server: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next_id: u64,
}

impl Mcp {
    fn start(path: &Path, workspace: &Path) -> Result<Self, String> {
        let mut server = Command::new(path)
            .current_dir(workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", path.display()))?;
        let input = server.stdin.take().ok_or("no stdin")?;
        let output = BufReader::new(server.stdout.take().ok_or("no stdout")?);
        Ok(Self {
            server,
            input,
            output,
            next_id: 1,
        })
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.input, "{message}").map_err(|e| e.to_string())
    }

    /// Sends a request and reads lines until the response with its id.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        )?;
        loop {
            let mut line = String::new();
            if self
                .output
                .read_line(&mut line)
                .map_err(|e| e.to_string())?
                == 0
            {
                return Err("the server closed its output".into());
            }
            let message: Value =
                serde_json::from_str(&line).map_err(|e| e.to_string())?;
            if message["id"] != json!(id) {
                continue; // a notification, or not ours
            }
            if let Some(error) = message.get("error") {
                return Err(format!("{method}: {error}"));
            }
            return Ok(message["result"].clone());
        }
    }

    /// `tools/call`: a tool's result is content for the model to read, and
    /// with this server also structured content.
    fn call_tool(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let result = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )?;
        if result["isError"] == json!(true) {
            return Err(format!("{name}: {}", summary(&result)));
        }
        Ok(result)
    }
}
// ANCHOR_END: mcp_client

/// What a tool answered: this server puts a message and, for most tools,
/// a result into the structured content.
fn summary(result: &Value) -> String {
    let content = &result["structuredContent"];
    let mut text = content["message"].as_str().unwrap_or("").to_string();
    if !content["result"].is_null() {
        text = format!("{text} -> {}", content["result"]);
    }
    cut(&text)
}

/// Cut to fit a line of the book.
fn cut(text: &str) -> String {
    let text = text.replace(
        &std::env::temp_dir().to_string_lossy().to_string(),
        "$TMPDIR/",
    );
    if text.chars().count() > 64 {
        let cut: String = text.chars().take(61).collect();
        format!("{cut}...")
    } else {
        text
    }
}

// ANCHOR: session
pub fn session(server: &Path, port: u16) -> Result<(), String> {
    // The server finds Bevy applications in the workspace it runs in.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut mcp = Mcp::start(server, &workspace)?;

    let init = mcp.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "ch06_remote_driver", "version": "0.1.0" }
        }),
    )?;
    mcp.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
    println!(
        "initialize: {} {}, protocol {}",
        init["serverInfo"]["name"].as_str().unwrap_or("?"),
        init["serverInfo"]["version"].as_str().unwrap_or("?"),
        init["protocolVersion"].as_str().unwrap_or("?")
    );

    let tools = mcp.request("tools/list", json!({}))?;
    let tools = tools["tools"].as_array().cloned().unwrap_or_default();
    let read_only = tools
        .iter()
        .filter(|t| t["annotations"]["readOnlyHint"] == json!(true))
        .count();
    println!(
        "tools/list: {} tools, {read_only} marked read-only",
        tools.len()
    );

    let app = "ch06_remote_driver";
    let start = Instant::now();
    let launch = mcp.call_tool(
        "brp_launch",
        json!({
            "target_name": app,
            "package_name": "ch06-developer-tooling",
            "args": ["--app"],
            "port": port,
        }),
    )?;
    let seconds = start.elapsed().as_secs_f32();
    println!("brp_launch ({seconds:.0} s): {}", summary(&launch));
    wait_until_running(&mut mcp, app, port)?;

    let screenshot = std::env::temp_dir().join("ch06-mcp.png");
    let steps: [(&str, Value); 5] = [
        ("brp_list_agent_tools", json!({ "port": port })),
        (
            "brp_execute",
            json!({
                "method": "cell.command",
                "params": { "line": "fail oven --for 60" },
                "port": port
            }),
        ),
        (
            "brp_extras_send_keys",
            json!({ "keys": ["Space"], "port": port }),
        ),
        (
            "brp_execute",
            json!({ "method": "cell.status", "port": port }),
        ),
        (
            "brp_extras_screenshot",
            json!({ "path": screenshot.to_string_lossy(), "port": port }),
        ),
    ];
    for (tool, arguments) in steps {
        let result = mcp.call_tool(tool, arguments)?;
        println!("{tool}: {}", summary(&result));
        // The records the application published, by name.
        for record in result["structuredContent"]["result"]["tools"]
            .as_array()
            .into_iter()
            .flatten()
        {
            println!("  {} -> {}", record["name"], record["method"]);
        }
    }
    let bye =
        mcp.call_tool("brp_shutdown", json!({ "app_name": app, "port": port }))?;
    println!("brp_shutdown: {}", summary(&bye));

    // The application's log, which the server captured, filtered for audit lines.
    std::thread::sleep(Duration::from_secs(1));
    let log = launch["structuredContent"]["result"][0]["log_file"]
        .as_str()
        .and_then(|path| Path::new(path).file_name())
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let audit = mcp.call_tool(
        "brp_read_log",
        json!({ "filename": log, "keyword": "audit" }),
    )?;
    let message = audit["structuredContent"]["message"].as_str().unwrap_or("");
    println!("brp_read_log: {}", cut(message));
    let lines = audit["structuredContent"]["result"].as_str().unwrap_or("");
    for line in lines.lines().map(super::strip_ansi) {
        if let Some((_, audit)) = line.split_once("audit: ") {
            println!("  {audit}");
        }
    }

    drop(mcp.input);
    let _ = mcp.server.wait();
    Ok(())
}
// ANCHOR_END: session

fn wait_until_running(mcp: &mut Mcp, app: &str, port: u16) -> Result<(), String> {
    let start = Instant::now();
    loop {
        // Until the application answers BRP, `brp_status` reports an error.
        let status = mcp.request(
            "tools/call",
            json!({
                "name": "brp_status",
                "arguments": { "app_name": app, "port": port }
            }),
        )?;
        if status["structuredContent"]["status"] == json!("success") {
            let seconds = start.elapsed().as_secs_f32();
            println!("brp_status ({seconds:.1} s): {}", summary(&status));
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(120) {
            return Err(format!("brp_status: {}", summary(&status)));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
