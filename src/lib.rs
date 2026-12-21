//! stream-tools: test internet radio streams end to end.
//!
//!   stream-tools probe <URL> …   live diagnostics for a stream (also installed as `streamprobe`)
//!   stream-tools send <URL> …    stream a generated test signal to a server as a source
//!
//! The two binaries (`stream-tools` and `streamprobe`) are thin wrappers
//! around this library.

#![allow(clippy::regex_creation_in_loops)] // regex!() compiles once (OnceLock)

/// Lazily-compiled static regex.
macro_rules! regex {
    ($re:literal) => {{
        static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        R.get_or_init(|| regex::Regex::new($re).expect("valid regex"))
    }};
}

mod analysis;
mod decoder;
mod expect;
mod findings;
mod frames;
mod live;
mod net;
mod probe;
mod report;
mod send;
mod signal;
mod state;
mod targets;
mod timeline;
mod ui;

use clap::{Parser, Subcommand};

/// Release builds get the four-part tag (e.g. 0.1.0.0) from CI via
/// STREAMPROBE_VERSION; local builds report the Cargo version.
pub const VERSION: &str = match option_env!("STREAMPROBE_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

#[derive(Parser)]
#[command(
    name = "stream-tools",
    version = VERSION,
    about = "Test internet radio streams end to end.",
    after_help = "`streamprobe <URL> …` is the same as `stream-tools probe <URL> …`.\n\
                  Requires ffmpeg on PATH (macOS: brew install ffmpeg)."
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Live diagnostics for a stream: connection, format, audio and delivery (same as `streamprobe`)
    Probe(probe::ProbeArgs),
    /// Stream a generated test signal (tone, GLITS, sweep, noise) to a server as a source client
    Send(send::SendArgs),
}

/// `stream-tools <command> …`
pub fn stream_tools_main() -> ! {
    match Cli::parse().cmd {
        Cmd::Probe(a) => probe::run(a),
        Cmd::Send(a) => send::run(a),
    }
}

/// `streamprobe <URL> …`: the probe on its own, exactly as it has always been.
pub fn streamprobe_main() -> ! {
    probe::run(probe::ProbeArgs::parse())
}
