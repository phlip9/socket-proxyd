#![allow(dead_code, unused)] // TODO(phlip9): remove

mod bitset;
mod cli;
mod logger;
mod slab;

#[cfg(unix)]
mod connect;
#[cfg(unix)]
mod connection;
#[cfg(unix)]
mod listener;
#[cfg(unix)]
mod proxy;
#[cfg(unix)]
mod stream;

use crate::cli::Args;
use crate::proxy::ProxyServer;
use listen_fds::ListenFds;
use listener::Listener;
use log::info;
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
    let mut server = ProxyServer::<connection::State>::new(args, listeners)?;
    server.run()?;

    Ok(())
}
