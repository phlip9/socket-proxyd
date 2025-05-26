//! Command line argument parsing for systemd-socket-proxyd

mod parse;
mod time_span;

use std::time::Duration;

pub struct Args {
    /// The destination to proxy sockets to.
    /// Either `HOST:PORT` or `UNIX-DOMAIN-SOCKET-PATH`.
    pub destination: String,
    /// The maximum number of connections to allow.
    pub connections_max: u32,
    /// The time after which the process should exit if all
    /// connections are idle.
    pub exit_idle_time: Option<Duration>,
}

impl Args {
    pub fn from_env() -> Self {
        match Self::try_from_env() {
            Ok(config) => config,
            Err(err) => {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
    }
}
