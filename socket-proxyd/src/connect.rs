use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream as StdTcpStream};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream as StdUnixStream;
use std::task::Poll;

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
    pub(crate) fn connect(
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
