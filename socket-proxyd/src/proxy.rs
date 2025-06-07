//! High-performance socket proxy implementation with zero-copy forwarding on Linux.

use crate::cli::{Args, Destination};
use crate::connect::Connect;
use crate::connection::{Connection, ForwardingState};
use crate::listener::Listener;
use crate::slab::Slab;
use crate::stream::{Readiness, Stream};

use listen_fds::{ListenFd, ListenFds};
use log::{debug, error, info, warn};
use mio::event::{Event, Source as _};
use mio::net::{TcpListener, TcpStream, UnixListener, UnixStream};
use mio::{Interest, Registry, Token};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, ToSocketAddrs};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
#[cfg(target_os = "linux")]
use std::os::linux::net::SocketAddrExt;
use std::os::unix;
use std::path::Path;
use std::path::PathBuf;
use std::slice;
use std::time::{Duration, Instant};

const EVENTS_CAPACITY: usize = 1024;
const MAX_LISTENERS: usize = 16;
const MAX_PENDING_CONNECTIONS: usize = 256;
const MAX_CONNECTIONS: usize = 1024;
const MAX_TOKENS: usize = MAX_LISTENERS + MAX_PENDING_CONNECTIONS + MAX_CONNECTIONS * 2;

/// Main proxy server that handles socket activation and connection management.
pub struct ProxyServer<S> {
    poll: mio::Poll,
    events: mio::Events,
    config: ProxyConfig,
    /// Buffer for coalescing events
    events_buf: Vec<Readiness>,
    /// Listener sockets awaiting client connections to accept.
    listeners: Box<[Listener]>,
    /// Newly accepted client connections that are waiting for a server
    /// connection.
    pending_connections: Slab<ServerConnect>,
    /// Connected client<->server proxy connections
    connections: Slab<Connection<S>>,
}

struct ProxyConfig {
    destination: ResolvedDestination,
    connections_max: u32,
    exit_idle_time: Option<Duration>,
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

// --- impl ProxyServer --- //

impl<S: ForwardingState> ProxyServer<S> {
    pub fn new(
        args: Args,
        listeners: impl Iterator<Item = io::Result<Listener>>,
    ) -> io::Result<Self> {
        let mut poll = mio::Poll::new()?;
        let mut events = mio::Events::with_capacity(EVENTS_CAPACITY);

        let listeners = listeners
            .enumerate()
            .map(|(idx, res)| {
                res.and_then(|mut listener| {
                    let token = Self::listener_idx_to_token(idx);
                    listener.register(poll.registry(), token, Interest::READABLE)?;
                    Ok(listener)
                })
            })
            .collect::<io::Result<Box<[_]>>>()?;

        if listeners.is_empty() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "No valid listeners provided",
            ));
        }
        if listeners.len() > MAX_LISTENERS {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Too many listeners provided",
            ));
        }

        let destination = ResolvedDestination::resolve_from(args.destination)?;

        Ok(Self {
            poll,
            events,
            events_buf: Vec::with_capacity(EVENTS_CAPACITY),
            listeners,
            pending_connections: Slab::new(),
            connections: Slab::new(),
            config: ProxyConfig {
                destination,
                connections_max: args.connections_max,
                exit_idle_time: args.exit_idle_time,
            },
        })
    }

    pub(crate) fn run(&mut self) -> io::Result<()> {
        Ok(())
    }

    /// Run a single turn of the event loop, processing all ready events.
    fn turn(&mut self, max_wait: Option<Duration>) -> io::Result<()> {
        let events = &mut self.events;
        match self.poll.poll(events, max_wait) {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::Interrupted => (),
            Err(e) => return Err(e),
        }

        for event in events.iter() {}

        Ok(())
    }

    fn listener_idx_to_token(idx: usize) -> Token {
        Token(idx)
    }

    fn pending_connection_idx_to_token(idx: usize) -> Token {
        Token(MAX_LISTENERS + idx)
    }

    fn client_connection_idx_to_token(idx: usize) -> Token {
        Token(MAX_LISTENERS + MAX_PENDING_CONNECTIONS + idx)
    }

    fn server_connection_idx_to_token(idx: usize) -> Token {
        Token(MAX_LISTENERS + MAX_PENDING_CONNECTIONS + MAX_CONNECTIONS + idx)
    }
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
                #[cfg(target_os = "linux")]
                {
                    let addr = unix::net::SocketAddr::from_abstract_name(&name)?;
                    Ok(Self::UnixSocketAddr(addr))
                }
                #[cfg(not(target_os = "linux"))]
                {
                    Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "Abstract Unix sockets are only supported on Linux",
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
