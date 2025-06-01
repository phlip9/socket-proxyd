#![allow(dead_code, unused)] // TODO(phlip9): remove

mod cli;

#[cfg(unix)]
mod connect;
#[cfg(unix)]
mod connection;
#[cfg(unix)]
mod proxy;
#[cfg(unix)]
mod stream;

use crate::cli::Args;
use crate::proxy::ProxyServer;
use listen_fds::ListenFds;
use log::info;
use std::io;

fn main() -> io::Result<()> {
    // Parse CLI arguments.
    let args = Args::from_env();

    // Build the stderr logger.
    env_logger::Builder::new()
        .parse_default_env()
        .format_file(false)
        .format_target(false)
        .format_timestamp(None)
        .init();

    // Get the listener file descriptors from the env.
    let _listen_fds = ListenFds::from_env()?;
    // SAFETY: we unset the envs before spawning any threads, so this is safe.
    unsafe { ListenFds::unset_envs() };

    match &args.destination {
        cli::Destination::UnixSocketAbstract(name) => {
            let name = String::from_utf8_lossy(name);
            info!("Destination: Abstract Unix socket {name}");
        }
        cli::Destination::UnixSocketPath(path) => {
            info!("Destination: Unix socket at {}", path.display());
        }
        cli::Destination::SocketAddr(addr) => {
            info!("Destination: Socket address {addr}");
        }
        cli::Destination::HostnamePort { hostname, port } => {
            info!("Destination: {hostname}:{port}");
        }
    }
    info!("Max connections: {}", args.connections_max);
    info!("Exit idle time: {:?}", args.exit_idle_time);

    // TODO(phlip9): impl
    // // Create and run the proxy server
    // let mut server = ProxyServer::new(args)?;
    // server.init_listeners(listen_fds)?;
    // server.run()

    Ok(())
}
