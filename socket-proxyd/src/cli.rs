//! Command line argument parsing for systemd-socket-proxyd

mod parse;
mod time_span;

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Args {
    /// The destination to proxy sockets to.
    pub destination: Destination,
    /// The maximum number of connections to allow.
    pub connections_max: u32,
    /// The time after which the process should exit if all
    /// connections are idle.
    pub exit_idle_time: Option<Duration>,
}

/// The destination to proxy connected sockets to.
#[cfg_attr(test, derive(Clone, Debug, Eq, PartialEq))]
pub enum Destination {
    /// Ex: /run/nginx/socket
    UnixSocketPath(Box<Path>),
    /// Ex: @nginx.socket
    UnixSocketAbstract(Box<[u8]>),
    /// Ex: 10.0.0.1:8080
    /// Ex: [::1]:4040
    SocketAddr(SocketAddr),
    /// Ex: example.com:443
    HostnamePort { hostname: Box<str>, port: u16 },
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
