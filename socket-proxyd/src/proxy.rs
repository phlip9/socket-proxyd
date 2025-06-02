//! High-performance socket proxy implementation with zero-copy forwarding on Linux.

use crate::cli::{Args, Destination};
use crate::connect::Connect;
use crate::connection::Connection;
use crate::stream::Stream;

use listen_fds::{ListenFd, ListenFds};
use log::{debug, error, info, warn};
use mio::event::Event;
use mio::net::{TcpListener, TcpStream, UnixListener, UnixStream};
use mio::{Events, Interest, Poll, Registry, Token};
use slab::Slab;
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, ToSocketAddrs};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
#[cfg(any(target_os = "android", target_os = "linux"))]
use std::os::linux::net::SocketAddrExt;
use std::os::unix;
use std::path::Path;
use std::path::PathBuf;
use std::slice;
use std::time::{Duration, Instant};

const MAX_LISTENERS: usize = 64;
const MAX_PENDING_CONNECTIONS: usize = 256;

/// Main proxy server that handles socket activation and connection management.
pub struct ProxyServer<S> {
    poll: Poll,
    events: Events,
    /// Listener sockets awaiting client connections to accept.
    listeners: Vec<Listener>,
    /// Newly accepted client connections that are waiting for a server
    /// connection.
    pending_connections: Slab<ServerConnect>,
    /// Connected client<->server proxy connections
    connections: Slab<Connection<S>>,
    /// Connected client socket `Token`s -> `connections`
    client_socket: Slab<usize>,
    /// Connected server socket `Token`s -> `connections`
    server_socket: Slab<usize>,
    config: ProxyConfig,
    idle_timer: Option<Instant>,
    next_token: usize,
}

struct ProxyConfig {
    destination: ResolvedDestination,
    connections_max: u32,
    exit_idle_time: Option<Duration>,
}

pub(crate) enum Listener {
    Tcp(TcpListener),
    Unix(UnixListener),
}

/// A client connection with a server connection being established.
pub(crate) struct ServerConnect {
    client: Stream,
    server_connect: Connect,
}

/// A socket proxy [`Destination`] but with fully resolved [`SocketAddr`]s.
pub(crate) enum ResolvedDestination {
    UnixSocketAddr(unix::net::SocketAddr),
    SocketAddrs(Box<[SocketAddr]>),
}

// --- impl ResolvedDestination --- //

impl ResolvedDestination {
    fn resolve_from(destination: Destination) -> io::Result<Self> {
        match destination {
            Destination::UnixSocketPath(path) => {
                let addr = unix::net::SocketAddr::from_pathname(&path)?;
                Ok(Self::UnixSocketAddr(addr))
            }
            Destination::UnixSocketAbstract(name) => {
                #[cfg(any(target_os = "android", target_os = "linux"))]
                {
                    let addr = unix::net::SocketAddr::from_abstract_name(&name)?;
                    Ok(Self::UnixSocketAddr(addr))
                }
                #[cfg(not(any(target_os = "android", target_os = "linux")))]
                {
                    Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "Abstract Unix sockets are only supported on Android and Linux",
                    ))
                }
            }
            Destination::SocketAddr(addr) => Ok(Self::SocketAddrs(slice::from_ref(&addr).into())),
            Destination::HostnamePort { hostname, port } => {
                let host_port = (hostname.as_ref(), port);
                let addrs = host_port.to_socket_addrs()?.collect();
                Ok(Self::SocketAddrs(addrs))
            }
        }
    }
}
