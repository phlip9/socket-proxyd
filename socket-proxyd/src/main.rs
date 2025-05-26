mod cli;

use crate::cli::Args;

fn main() {
    let args = Args::from_env();

    match &args.destination {
        cli::Destination::UnixSocketPath(path) => {
            println!("Destination: Unix socket at {}", path.display());
        }
        cli::Destination::SocketAddr(addr) => {
            println!("Destination: Socket address {}", addr);
        }
        cli::Destination::HostnamePort { hostname, port } => {
            println!("Destination: {}:{}", hostname, port);
        }
    }
    println!("Max connections: {}", args.connections_max);
    println!("Exit idle time: {:?}", args.exit_idle_time);

    // TODO: impl
}
