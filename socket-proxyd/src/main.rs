mod cli;

use crate::cli::Args;

use log::info;

fn main() {
    let args = Args::from_env();

    // Build the stderr logger.
    env_logger::Builder::new()
        .parse_default_env()
        .format_file(false)
        .format_target(false)
        .format_timestamp(None)
        .init();

    match &args.destination {
        cli::Destination::UnixSocketPath(path) => {
            info!("Destination: Unix socket at {}", path.display());
        }
        cli::Destination::SocketAddr(addr) => {
            info!("Destination: Socket address {}", addr);
        }
        cli::Destination::HostnamePort { hostname, port } => {
            info!("Destination: {}:{}", hostname, port);
        }
    }
    info!("Max connections: {}", args.connections_max);
    info!("Exit idle time: {:?}", args.exit_idle_time);

    // TODO: impl
}
