//! Benchmark [`ProxyServer`] performance using iperf3 as load generator.

use socket_proxyd::cli::{Args, Destination};
use socket_proxyd::poll::listener::Listener;
use socket_proxyd::poll::proxy::ProxyServerImpl;
use socket_proxyd::{logger, poll::connection};

use mio::net::TcpListener;
use std::io;
use std::iter;
use std::net::{Ipv6Addr, SocketAddr};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

#[derive(Debug)]
struct BenchArgs {
    proxy_connections_max: u32,
    proxy_exit_idle_time: Option<Duration>,
    client_num: u16,
    client_test_time: Duration,
    client_max_bitrate_mbps: Option<u32>,
    client_bidir: bool,
    client_zerocopy: bool,
}

impl Default for BenchArgs {
    fn default() -> Self {
        Self {
            proxy_connections_max: 1024,
            proxy_exit_idle_time: None,
            client_num: 32,
            client_test_time: Duration::from_secs(10),
            client_max_bitrate_mbps: None,
            client_bidir: true,
            client_zerocopy: true,
        }
    }
}

fn main() -> io::Result<()> {
    logger::init();

    let bench_args = BenchArgs::default();
    eprintln!("Running benchmarks with args: {bench_args:#?}");

    ensure_iperf3_available()?;

    // Start the iperf3 server
    let mut iperf3_server = start_iperf3_server()?;

    // Run the benchmark without proxy
    run_bench_no_proxy(&bench_args)?;

    // Run the benchmark with proxy (generic)
    run_bench_with_proxy::<connection::generic::State>(&bench_args, "generic")?;

    // Run the benchmark with proxy (splice)
    #[cfg(target_os = "linux")]
    run_bench_with_proxy::<connection::splice::State>(&bench_args, "splice")?;

    // Stop the iperf3 server
    iperf3_server.kill()?;

    Ok(())
}

fn ensure_iperf3_available() -> io::Result<()> {
    let res = Command::new("iperf3")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match res {
        Ok(status) => {
            if !status.success() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("Failed to run `iperf3`: {status}"),
                ));
            }
        }
        Err(err) => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Failed to run `iperf3`: {err}"),
            ));
        }
    }
    Ok(())
}

fn start_iperf3_server() -> io::Result<Child> {
    Command::new("iperf3")
        .arg("--server")
        .arg("--port")
        .arg("5201")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn start_iperf3_client(
    proxy_addr: SocketAddr,
    args: &BenchArgs,
) -> io::Result<Child> {
    let mut cmd = Command::new("iperf3");
    cmd.stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .arg("--client")
        .arg(proxy_addr.ip().to_string())
        .arg("--port")
        .arg(proxy_addr.port().to_string())
        .arg("--time")
        .arg(args.client_test_time.as_secs().to_string())
        .arg("--parallel")
        .arg(args.client_num.to_string());
    if let Some(mbps) = args.client_max_bitrate_mbps {
        cmd.arg("--bitrate").arg(format!("{}M", mbps));
    }
    if args.client_bidir {
        cmd.arg("--bidir");
    }
    if args.client_zerocopy {
        cmd.arg("--zerocopy");
    }
    cmd.spawn()
}

fn run_bench_no_proxy(bench_args: &BenchArgs) -> io::Result<()> {
    eprintln!("\n### Benchmark: iperf3 client -> iperf3 server (no proxy)");

    // Start the iperf3 client directly
    let mut iperf3_client = start_iperf3_client(
        SocketAddr::new(Ipv6Addr::LOCALHOST.into(), 5201),
        bench_args,
    )?;

    // Wait for the iperf3 client to finish
    assert!(iperf3_client.wait()?.success());

    Ok(())
}

fn run_bench_with_proxy<S: connection::ForwardingState>(
    bench_args: &BenchArgs,
    kind: &str,
) -> io::Result<()> {
    eprintln!(
        "\n### Benchmark: iperf3 client -> socket-proxyd ({kind}) -> iperf3 server"
    );

    // Setup proxy server
    let proxy_dest = Destination::SocketAddr(SocketAddr::new(
        Ipv6Addr::LOCALHOST.into(),
        5201,
    ));
    let proxy_listener =
        TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))?;
    let proxy_addr = proxy_listener.local_addr()?;
    let args = Args {
        destination: proxy_dest,
        connections_max: bench_args.proxy_connections_max,
        exit_idle_time: bench_args.proxy_exit_idle_time,
    };
    let mut proxy_server = ProxyServerImpl::<S>::new(
        args,
        iter::once(Ok(Listener::Tcp(proxy_listener))),
    )?;

    // Start the iperf3 client
    let mut iperf3_client = start_iperf3_client(proxy_addr, bench_args)?;

    // Run proxy server until idle
    proxy_server.run_until_idle()?;

    // Wait for the iperf3 client to finish
    assert!(iperf3_client.wait()?.success());

    Ok(())
}
