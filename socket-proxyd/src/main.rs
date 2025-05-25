mod cli;

use crate::cli::Args;

fn main() {
    let args = Args::from_env();

    println!("Destination: {}", args.destination);
    println!("Max connections: {}", args.connections_max);
    println!("Exit idle time: {:?}", args.exit_idle_time);

    // TODO: impl
}
