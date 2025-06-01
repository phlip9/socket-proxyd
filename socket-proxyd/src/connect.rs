use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream as StdTcpStream};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream as StdUnixStream;
use std::task::Poll;
use std::time::Duration;

use mio::event::{self, Source as _};
use mio::net::{TcpStream, UnixStream};
use mio::{Interest, Registry, Token};

use crate::proxy::ResolvedDestination;
use crate::stream::Stream;

/// A pending connection to a socket that is being established.
struct Connect {
    socket: Option<Stream>,
}

/// A client connection with a server connection being established.
pub(crate) struct ServerConnect {
    client: Stream,
    server_connect: Connect,
}

// --- impl Connect --- //

impl Connect {
    pub(crate) fn new(
        registry: &Registry,
        token: Token,
        destination: &ResolvedDestination,
    ) -> io::Result<Self> {
        match destination {
            ResolvedDestination::SocketAddrs(addrs) => {
                // TODO(phlip9): TCP connect will need its own state machine
                // to handle retrying other addresses
                let addr = addrs.first().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "No addresses to connect to")
                })?;

                let socket = Self::connect_tcp_nonblocking(registry, token, *addr)?;
                Ok(Self {
                    socket: Some(Stream::Tcp(socket)),
                })
            }
            ResolvedDestination::UnixSocketAddr(addr) => {
                let socket = Self::connect_unix_nonblocking(registry, token, addr)?;
                Ok(Self {
                    socket: Some(Stream::Unix(socket)),
                })
            }
        }
    }

    /// Initiate a non-blocking TCP connection.
    fn connect_tcp_nonblocking(
        registry: &Registry,
        token: Token,
        addr: SocketAddr,
    ) -> io::Result<TcpStream> {
        let mut socket = TcpStream::connect(addr)?;
        socket.register(registry, token, Interest::READABLE | Interest::WRITABLE)?;
        Ok(socket)
    }

    /// Initiate a non-blocking Unix socket connection.
    fn connect_unix_nonblocking(
        registry: &Registry,
        token: Token,
        addr: &std::os::unix::net::SocketAddr,
    ) -> io::Result<UnixStream> {
        let mut socket = UnixStream::connect_addr(addr)?;
        socket.register(registry, token, Interest::READABLE | Interest::WRITABLE)?;
        Ok(socket)
    }

    /// Poll the pending connect to completion.
    fn poll(&mut self) -> Poll<io::Result<Stream>> {
        let mut socket = match self.socket.take() {
            Some(socket) => socket,
            None => panic!("polled `Connect` that has already completed"),
        };

        match socket.poll_connected() {
            Poll::Ready(Ok(())) => Poll::Ready(Ok(socket)),
            Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
            Poll::Pending => {
                // Still connecting, put the socket back and return Pending
                self.socket = Some(socket);
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mio::Token;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener as StdTcpListener};
    use std::os::unix::net::SocketAddr as UnixSocketAddr;
    use std::path::PathBuf;
    use std::thread;
    use std::time::Duration;
    use tempfile::tempdir;

    #[test]
    fn test_connect_tcp() {
        let mut poll = mio::Poll::new().unwrap();
        let registry = poll.registry();
        let token = Token(0);

        // Start listening
        let addr = SocketAddr::from((Ipv6Addr::LOCALHOST, 0));
        let listener = StdTcpListener::bind(addr).unwrap();
        let addr = listener.local_addr().unwrap();
        let destination = ResolvedDestination::SocketAddrs(vec![addr].into_boxed_slice());
        let acceptor = thread::spawn(move || {
            // Accept a connection
            let (mut stream, _) = listener.accept().unwrap();
        });

        // Test that Connect::new creates a TCP connection
        let mut connect = Connect::new(registry, token, &destination).unwrap();

        // Poll the connect to completion
        let mut events = mio::Events::with_capacity(1);
        let mut connected = false;

        for _ in 0..100 {
            match connect.poll() {
                Poll::Ready(Ok(_stream)) => {
                    connected = true;
                    break;
                }
                Poll::Ready(Err(e)) => panic!("Connection failed: {}", e),
                Poll::Pending => {
                    // Wait for the socket to become ready
                    poll.poll(&mut events, Some(Duration::from_millis(100)))
                        .unwrap();
                }
            }
        }

        assert!(connected, "Connection should have completed");
        acceptor.join().unwrap();
    }

    #[test]
    fn test_connect_unix() {
        use std::os::unix::net::UnixListener as StdUnixListener;

        let mut poll = mio::Poll::new().unwrap();
        let registry = poll.registry();
        let token = Token(0);

        // Create a temporary Unix socket path
        let temp_dir = tempdir().unwrap();
        let socket_path = temp_dir.path().join("test.sock");
        let unix_addr = UnixSocketAddr::from_pathname(&socket_path).unwrap();
        let destination = ResolvedDestination::UnixSocketAddr(unix_addr.clone());

        // Start listening on the Unix socket
        let listener = StdUnixListener::bind(&socket_path).unwrap();
        let acceptor = thread::spawn(move || {
            // Accept a connection
            let (stream, _) = listener.accept().unwrap();
        });

        // Test that Connect::new creates a Unix socket connection
        let mut connect = Connect::new(registry, token, &destination).unwrap();

        // Poll the connect to completion
        let mut events = mio::Events::with_capacity(1);
        let mut connected = false;

        for _ in 0..100 {
            match connect.poll() {
                Poll::Ready(Ok(_stream)) => {
                    connected = true;
                    break;
                }
                Poll::Ready(Err(e)) => panic!("Connection failed: {}", e),
                Poll::Pending => {
                    // Wait for the socket to become ready
                    poll.poll(&mut events, Some(Duration::from_millis(100)))
                        .unwrap();
                }
            }
        }

        assert!(connected, "Unix socket connection should have completed");
        acceptor.join().unwrap();
    }
}
