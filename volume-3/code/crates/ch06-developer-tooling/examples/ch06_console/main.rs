// harness: window frame=600 args="--demo"
//! The production cell with a console: typed commands, parsed with clap,
//! that share Chapter 5's command layer with the keys and with BRP.
//!
//! The backquote key (left of 1 on a US keyboard) opens the console. Try
//! `help`, `speed 4`, `fail oven --for 30`, `kpi`, `seed 42`, `pause`. Space
//! pauses and resumes, `[` and `]` halve and double the speed. The same
//! commands are BRP methods on port 15702: `cell.command` takes a console
//! line, `cell.status` reports the cell.
//!
//! Options: `--demo` types a few commands into the console and copies the
//! console's lines to standard output; `--read-only` serves BRP read-only.
//! Without the `dev-tools` feature (`--no-default-features`), the program
//! is the operator build: the cell and its keys, no console, no BRP.
//!
//! Run with: `cargo run -p ch06-developer-tooling --example ch06_console`

use ch06_developer_tooling::cell_app;

#[cfg(feature = "dev-tools")]
mod demo;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().any(|a| a == name);

    let mut app = cell_app(option("--read-only"));
    #[cfg(feature = "dev-tools")]
    if option("--demo") {
        app.add_plugins(demo::DemoPlugin);
    }
    app.run();
}
