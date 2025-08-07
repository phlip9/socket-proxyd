//! High-performance socket proxy implementation with zero-copy forwarding on Linux.

use crate::cli::{Args, Destination};
use crate::poll::connect::Connect;
use crate::poll::connection::{self, Connection, ForwardingState};
use crate::poll::listener::Listener;
use crate::poll::stream::{Readiness, Stream};
use crate::slab::{self, Slab};
use log::trace;

use log::error;
use mio::event::Source as _;
use mio::{Interest, Token};
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, ToSocketAddrs};
#[cfg(target_os = "linux")]
use std::os::linux::net::SocketAddrExt;
use std::os::unix;
use std::slice;
use std::task::Poll;
use std::time::Duration;

const EVENTS_CAPACITY: usize = 1024;
const MAX_LISTENERS: usize = 16;
const MAX_PENDING_CONNECTIONS: usize = slab::MAX_SIZE;
const MAX_CONNECTIONS: usize = slab::MAX_SIZE;

const MAX_TOKENS: usize =
    MAX_LISTENERS + MAX_PENDING_CONNECTIONS + MAX_CONNECTIONS * 2;

pub type ProxyServer = ProxyServerImpl<connection::State>;
pub type ProxyServerGeneric = ProxyServerImpl<connection::generic::State>;
#[cfg(target_os = "linux")]
pub type ProxyServerSplice = ProxyServerImpl<connection::splice::State>;

/// Main proxy server that handles socket activation and connection management.
pub struct ProxyServerImpl<S> {
    poll: mio::Poll,
    events: Option<mio::Events>,
    config: ProxyConfig,
    /// Buffer for tracking and coalescing ready `Connection` events
    ready_connections: Vec<ConnectionIdx>,
    /// Listener sockets awaiting client connections to accept.
    listeners: Box<[Listener]>,
    /// Newly accepted client connections that are waiting for a server
    /// connection.
    pending_connections: Slab<ServerConnect>,
    /// Connected client<->server proxy connections
    connections: Slab<Connection<S>>,
}

// const _: [(); 1304] = [(); std::mem::size_of::<ProxyServer<connection::splice::State>>()];

struct ProxyConfig {
    destination: ResolvedDestination,
    connections_max: u32,
    // TODO(phlip9): implement
    _exit_idle_time: Option<Duration>,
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

/// An index into one of the resource slabs.
#[derive(Copy, Clone)]
#[cfg_attr(test, derive(Debug, Eq, PartialEq))]
enum Idx {
    Listener(ListenerIdx),
    PendingConnection(PendingConnectionIdx),
    ClientConnection(ConnectionIdx),
    ServerConnection(ConnectionIdx),
}

/// An index into the listeners list.
#[derive(Copy, Clone)]
#[cfg_attr(test, derive(Debug, Eq, PartialEq))]
#[repr(transparent)]
struct ListenerIdx(u16);

/// An index into the pending connections slab.
#[derive(Copy, Clone)]
#[cfg_attr(test, derive(Debug, Eq, PartialEq))]
#[repr(transparent)]
struct PendingConnectionIdx(u16);

/// An index into the connections slab.
#[derive(Copy, Clone)]
#[cfg_attr(test, derive(Debug, Eq, PartialEq))]
#[repr(transparent)]
struct ConnectionIdx(u16);

// --- impl ProxyServer --- //

impl<S: ForwardingState> ProxyServerImpl<S> {
    pub fn new(
        args: Args,
        listeners: impl Iterator<Item = io::Result<Listener>>,
    ) -> io::Result<Self> {
        if args.connections_max > MAX_CONNECTIONS as u32 {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!("Maximum connections cannot exceed {MAX_CONNECTIONS}"),
            ));
        }

        let poll = mio::Poll::new()?;
        let events = mio::Events::with_capacity(EVENTS_CAPACITY);

        // Register the listeners with the poll instance.
        let listeners = listeners
            .enumerate()
            .map(|(idx, res)| {
                res.and_then(|mut listener| {
                    let idx = ListenerIdx(idx as u16);
                    listener.register(
                        poll.registry(),
                        idx.token(),
                        Interest::READABLE,
                    )?;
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

        // Resolve the proxy destination up front.
        // TODO(phlip9): periodically re-resolve the destination if it's a
        // hostname?
        let destination = ResolvedDestination::resolve_from(args.destination)?;

        Ok(Self {
            poll,
            events: Some(events),
            config: ProxyConfig {
                destination,
                connections_max: args.connections_max,
                _exit_idle_time: args.exit_idle_time,
            },
            ready_connections: Vec::with_capacity(EVENTS_CAPACITY),
            listeners,
            pending_connections: Slab::new(),
            connections: Slab::new(),
        })
    }

    fn is_idle(&self) -> bool {
        // Check if there are no active connections or pending connections
        self.connections.is_empty() && self.pending_connections.is_empty()
    }

    /// Run the proxy server, processing events until it is stopped.
    pub fn run(&mut self) -> io::Result<()> {
        // TODO(phlip9): graceful shutdown

        // Main event loop
        loop {
            self.turn(None)?;
        }
    }

    pub fn run_until_idle(&mut self) -> io::Result<()> {
        loop {
            self.turn(None)?;
            if self.is_idle() {
                return Ok(());
            }
        }
    }

    /// Run a single turn of the event loop, processing all ready events.
    fn turn(&mut self, max_wait: Option<Duration>) -> io::Result<()> {
        trace!(
            "turn: start: pending: {}, connections: {}",
            self.pending_connections.len(),
            self.connections.len()
        );

        let mut events = self.events.take().unwrap();
        self.ready_connections.clear();

        // Wait for new readiness events, waiting up to `max_wait` duration.
        match self.poll.poll(&mut events, max_wait) {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::Interrupted => (),
            Err(e) => return Err(e),
        }

        // Process all events
        for event in events.iter() {
            let rdy = Readiness::from_event(event);
            let idx = Idx::from_token(event.token());

            let res = match idx {
                Idx::Listener(idx) => {
                    self.handle_listener_event(idx, rdy);
                    Ok(())
                }
                Idx::PendingConnection(idx) => {
                    self.handle_pending_connection_event(idx, rdy)
                }
                Idx::ClientConnection(idx) => {
                    if let Some(conn) = self.connections.get_mut(idx.0 as u32) {
                        conn.add_client_rdy(rdy);
                        self.ready_connections.push(idx);
                    }
                    Ok(())
                }
                Idx::ServerConnection(idx) => {
                    if let Some(conn) = self.connections.get_mut(idx.0 as u32) {
                        conn.add_server_rdy(rdy);
                        self.ready_connections.push(idx);
                    }
                    Ok(())
                }
            };
            if let Err(err) = res {
                error!("{err}");
            }
        }

        // Process all ready connections
        for idx in &self.ready_connections {
            if let Some(conn) = self.connections.get_mut(idx.0 as u32) {
                if let Poll::Ready(res) = conn.poll() {
                    if let Err(err) = res {
                        error!("Connection error: {err}");
                    }
                    self.connections.remove(idx.0 as u32);
                }
            }
        }

        self.events = Some(events);
        Ok(())
    }

    /// Handle a readiness event for a listener socket.
    fn handle_listener_event(&mut self, idx: ListenerIdx, rdy: Readiness) {
        if !rdy.is_readable() {
            return;
        }

        while let Poll::Ready(res) =
            self.listeners[idx.0 as usize].poll_accept()
        {
            if let Err(err) = res.and_then(|client| self.handle_accept(client))
            {
                error!("Failed to accept client connection: {err}");
            }
        }
    }

    /// Handle a newly accepted client connection.
    fn handle_accept(&mut self, client: Stream) -> io::Result<()> {
        if self.pending_connections.len() + self.connections.len()
            >= self.config.connections_max as usize
        {
            return Err(io::Error::new(
                ErrorKind::QuotaExceeded,
                "Too many active connections: shedding load",
            ));
        }

        let connect =
            Connect::new(&self.config.destination).map(|server_connect| {
                ServerConnect {
                    client,
                    server_connect,
                }
            })?;

        let (idx, connect) = self.pending_connections.insert(connect).unwrap();
        let idx = PendingConnectionIdx(idx as u16);
        connect
            .server_connect
            .register(self.poll.registry(), idx.token())?;
        Ok(())
    }

    /// Handle a readiness event for a pending (server) connection.
    fn handle_pending_connection_event(
        &mut self,
        idx: PendingConnectionIdx,
        rdy: Readiness,
    ) -> io::Result<()> {
        if !rdy.is_readable() && !rdy.is_writable() {
            return Ok(());
        }

        let connect = match self.pending_connections.get_mut(idx.0 as u32) {
            Some(connect) => connect,
            None => return Ok(()),
        };

        match connect.server_connect.poll() {
            Poll::Ready(Ok(server)) => {
                let connect =
                    self.pending_connections.remove(idx.0 as u32).unwrap();
                let connection = Connection::new(connect.client, server)?;
                let (idx, connection) =
                    match self.connections.insert(connection) {
                        Some((idx, connection)) => (idx, connection),
                        None => {
                            return Err(io::Error::new(
                                ErrorKind::QuotaExceeded,
                                "Too many active connections: shedding load",
                            ));
                        }
                    };
                let idx = ConnectionIdx(idx as u16);
                if let Err(err) = Self::handle_server_connected(
                    &self.poll,
                    &mut self.ready_connections,
                    idx,
                    connection,
                    rdy,
                ) {
                    self.connections.remove(idx.0 as u32);
                    return Err(err);
                }
            }
            Poll::Ready(Err(err)) => {
                self.pending_connections.remove(idx.0 as u32);
                return Err(err);
            }
            Poll::Pending => (),
        }
        Ok(())
    }

    /// Handle a newly connected connection that's ready for proxying.
    fn handle_server_connected(
        poll: &mio::Poll,
        ready_connections: &mut Vec<ConnectionIdx>,
        idx: ConnectionIdx,
        connection: &mut Connection<S>,
        server_rdy: Readiness,
    ) -> io::Result<()> {
        let registry = poll.registry();

        // Re-register the server stream with the new token
        registry.reregister(
            &mut connection.server.stream,
            idx.server_token(),
            Interest::READABLE | Interest::WRITABLE,
        )?;

        // Register the client stream for readiness events
        poll.registry().register(
            &mut connection.client.stream,
            idx.client_token(),
            Interest::READABLE | Interest::WRITABLE,
        )?;

        // Poll this connection later in this turn
        connection.add_server_rdy(server_rdy);
        ready_connections.push(idx);

        Ok(())
    }
}

// --- impl *Idx --- //

impl Idx {
    fn from_token(token: Token) -> Self {
        let token = token.0;
        if token < MAX_LISTENERS {
            Idx::Listener(ListenerIdx(token as u16))
        } else if token < MAX_LISTENERS + MAX_PENDING_CONNECTIONS {
            Idx::PendingConnection(PendingConnectionIdx(
                (token - MAX_LISTENERS) as u16,
            ))
        } else if token
            < MAX_LISTENERS + MAX_PENDING_CONNECTIONS + MAX_CONNECTIONS
        {
            Idx::ClientConnection(ConnectionIdx(
                (token - (MAX_LISTENERS + MAX_PENDING_CONNECTIONS)) as u16,
            ))
        } else if token < MAX_TOKENS {
            Idx::ServerConnection(ConnectionIdx(
                (token
                    - (MAX_LISTENERS
                        + MAX_PENDING_CONNECTIONS
                        + MAX_CONNECTIONS)) as u16,
            ))
        } else {
            panic!("Invalid token");
        }
    }
}

// #[unsafe(no_mangle)]
// pub fn idx_from_token(token: Token) -> Idx {
//     Idx::from_token(token)
// }

impl ListenerIdx {
    const fn token(self) -> Token {
        Token(self.0 as usize)
    }
}

impl PendingConnectionIdx {
    const fn token(self) -> Token {
        Token(MAX_LISTENERS + self.0 as usize)
    }
}

impl ConnectionIdx {
    const fn client_token(self) -> Token {
        Token(MAX_LISTENERS + MAX_PENDING_CONNECTIONS + self.0 as usize)
    }

    const fn server_token(self) -> Token {
        Token(
            MAX_LISTENERS
                + MAX_PENDING_CONNECTIONS
                + MAX_CONNECTIONS
                + self.0 as usize,
        )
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
                    let addr =
                        unix::net::SocketAddr::from_abstract_name(&name)?;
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
            Destination::SocketAddr(addr) => {
                Ok(Self::SocketAddrs(slice::from_ref(&addr).into()))
            }
            Destination::HostnamePort { hostname, port } => {
                let host_port = (hostname.as_ref(), port);
                let addrs = host_port.to_socket_addrs()?.collect();
                Ok(Self::SocketAddrs(addrs))
            }
        }
    }
}

// --- Tests --- //

#[cfg(test)]
mod test {
    use super::*;

    use mio::net::TcpListener;
    use std::io::{Read, Write};
    use std::iter;
    use std::net::{
        Ipv6Addr, SocketAddr, TcpListener as StdTcpListener,
        TcpStream as StdTcpStream,
    };
    use std::thread;

    use crate::{logger, poll::connection};

    #[test]
    fn test_proxy_server_e2e_flow_generic() {
        do_test_proxy_server_e2e_flow::<connection::generic::State>();
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn test_proxy_server_e2e_flow_splice() {
        do_test_proxy_server_e2e_flow::<connection::splice::State>();
    }

    fn do_test_proxy_server_e2e_flow<S: connection::ForwardingState>() {
        logger::init_for_test();

        // Setup: Create a test echo server
        let echo_server_listener =
            StdTcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))
                .unwrap();
        let echo_server_addr = echo_server_listener.local_addr().unwrap();
        let echo_server_thread = thread::spawn(move || {
            let (mut stream, _) = echo_server_listener.accept().unwrap();
            let mut buf = [0; 1024];
            loop {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                stream.write_all(&buf[..n]).unwrap();
            }
        });

        // Setup proxy server
        let proxy_listener =
            TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))
                .unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let args = Args {
            destination: Destination::SocketAddr(echo_server_addr),
            connections_max: 10,
            exit_idle_time: None,
        };
        let listeners = iter::once(Ok(Listener::Tcp(proxy_listener)));
        let mut proxy = ProxyServerImpl::<S>::new(args, listeners).unwrap();

        // Client thread that will connect through the proxy
        let mut client = StdTcpStream::connect(proxy_addr).unwrap();
        let client_thread = thread::spawn(move || {
            // Send test data
            let test_data = b"Hello, proxy world!";
            client.write_all(test_data).unwrap();
            client.shutdown(std::net::Shutdown::Write).unwrap();

            // Read echoed response
            let mut response = Vec::new();
            client.read_to_end(&mut response).unwrap();

            assert_eq!(response, test_data);
        });

        // Run the proxy server event loop
        proxy.run_until_idle().unwrap();

        // Wait for all threads to complete
        client_thread.join().unwrap();
        echo_server_thread.join().unwrap();
    }

    #[test]
    fn test_connection_limits_generic() {
        do_test_connection_limits::<connection::generic::State>();
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn test_connection_limits_splice() {
        do_test_connection_limits::<connection::splice::State>();
    }

    fn do_test_connection_limits<S: connection::ForwardingState>() {
        logger::init_for_test();

        // Echo server that accepts multiple connections
        let echo_server_listener =
            StdTcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))
                .unwrap();
        let echo_server_addr = echo_server_listener.local_addr().unwrap();
        let _echo_server_thread = thread::spawn(move || {
            // TODO(phlip9): ensure echo server cleans up
            loop {
                if let Ok((mut stream, _)) = echo_server_listener.accept() {
                    thread::spawn(move || {
                        let mut buf = [0; 1024];
                        while let Ok(n) = stream.read(&mut buf) {
                            if n == 0 {
                                break;
                            }
                            let _ = stream.write_all(&buf[..n]);
                        }
                    });
                }
            }
        });

        // Setup proxy with very low connection limit
        let proxy_listener =
            TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))
                .unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let args = Args {
            destination: Destination::SocketAddr(echo_server_addr),
            connections_max: 2,
            exit_idle_time: None,
        };
        let listeners = iter::once(Ok(Listener::Tcp(proxy_listener)));
        let mut proxy = ProxyServerImpl::<S>::new(args, listeners).unwrap();

        // Try to create more connections than the limit
        let client_threads: Vec<_> = (0..4)
            .map(|i| {
                let mut client = StdTcpStream::connect(proxy_addr).unwrap();
                thread::spawn(move || {
                    let test_data = format!("Client {}", i);
                    if client.write_all(test_data.as_bytes()).is_ok() {
                        let _ = client.shutdown(std::net::Shutdown::Write);
                        let mut response = Vec::new();
                        match client.read_to_end(&mut response) {
                            Ok(_) => response == test_data.as_bytes(),
                            Err(_) => false,
                        }
                    } else {
                        false
                    }
                })
            })
            .collect();

        // Run the proxy server event loop
        proxy.run_until_idle().unwrap();

        // Collect results from client threads
        let success_count = client_threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|&r| r)
            .count();
        assert!(
            success_count <= 2,
            "Too many successful connections: {success_count}"
        );
        assert!(
            success_count > 0,
            "Must be at least one successful connection: {success_count}"
        );
    }

    #[test]
    fn test_token_mapping() {
        // Test idx<->token mappings round-trip
        for i in 0..MAX_LISTENERS {
            let idx = ListenerIdx(i as u16);
            assert_eq!(Idx::Listener(idx), Idx::from_token(idx.token()));
        }
        for i in 0..MAX_PENDING_CONNECTIONS {
            let idx = PendingConnectionIdx(i as u16);
            assert_eq!(
                Idx::PendingConnection(idx),
                Idx::from_token(idx.token())
            );
        }
        for i in 0..MAX_CONNECTIONS {
            let idx = ConnectionIdx(i as u16);
            assert_eq!(
                Idx::ClientConnection(idx),
                Idx::from_token(idx.client_token())
            );
        }
        for i in 0..MAX_CONNECTIONS {
            let idx = ConnectionIdx(i as u16);
            assert_eq!(
                Idx::ServerConnection(idx),
                Idx::from_token(idx.server_token())
            );
        }
    }
}
