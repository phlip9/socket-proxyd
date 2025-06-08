use listen_fds::ListenFds;
use socket_proxyd::cli::Args;
use socket_proxyd::logger;
use socket_proxyd::poll::listener::Listener;
use socket_proxyd::poll::proxy::ProxyServer;
use std::io;

fn main() -> io::Result<()> {
    // Parse CLI arguments.
    let args = Args::from_env();
    logger::init();

    // Get the listener file descriptors from the env.
    let listen_fds = ListenFds::from_env()?;
    // SAFETY: we unset the envs before spawning any threads, so this is safe.
    unsafe { ListenFds::unset_envs() };
    let listeners = listen_fds
        .fd_iter()
        .map(|res| res.and_then(|lfd| Listener::try_from_fd(lfd.fd)));

    // Create and run the proxy server
    let mut server = ProxyServer::new(args, listeners)?;
    server.run()?;

    Ok(())
}
