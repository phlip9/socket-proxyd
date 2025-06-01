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

const BUFFER_SIZE: usize = 256 << 10; // 256 KiB

/// A _connected_ bidirectional proxy connection between client and server.
pub(crate) enum Connection {
    /// Proxy connection using zero-copy splice.
    #[cfg(target_os = "linux")]
    Splice(splice::Connection),
    /// Proxy connection using buffered read/write.
    Generic(generic::Connection),
}

/// The method used for proxying data between client and server sockets.
pub(crate) enum ProxyMethod {
    /// Use zero-copy splice for proxying.
    #[cfg(target_os = "linux")]
    Splice,
    /// Use generic buffered read/write for proxying.
    Generic,
}

/// The status of the connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ConnectionStatus {
    Connected,
    ClientClosed,
    ServerClosed,
    Closed,
}

// --- impl Connection --- //

impl Connection {
    /// Create a new connected proxy connection.
    ///
    /// Both client and server streams must be connected and ready for I/O.
    pub(crate) fn new(method: ProxyMethod, client: Stream, server: Stream) -> io::Result<Self> {
        match method {
            #[cfg(target_os = "linux")]
            ProxyMethod::Splice => splice::Connection::new(client, server).map(Self::Splice),
            ProxyMethod::Generic => Ok(Self::Generic(generic::Connection::new(client, server))),
        }
    }

    /// Poll forwarding data on this `Connection`
    ///
    /// ### Returns
    ///
    /// * `Poll::Ready(Ok(()))` if the connection is fully closed.
    /// * `Poll::Ready(Err(e))` if an error occurred.
    /// * `Poll::Pending` if the connection is still active and data is being forwarded.
    pub(crate) fn poll(&mut self, client_ready: bool, server_ready: bool) -> Poll<io::Result<()>> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Splice(conn) => conn.poll(client_ready, server_ready),
            Self::Generic(conn) => conn.poll(client_ready, server_ready),
        }
    }
}

// --- impl ProxyMethod --- //

impl ProxyMethod {
    pub(crate) fn platform_preferred() -> Self {
        #[cfg(target_os = "linux")]
        {
            ProxyMethod::Splice
        }
        #[cfg(not(target_os = "linux"))]
        {
            ProxyMethod::Generic
        }
    }
}

// --- splice proxying --- //

/// Linux-only proxying implementation using `splice`.
#[cfg(target_os = "linux")]
pub(crate) mod splice {
    use super::*;

    use mio::unix::pipe;
    use std::os::unix::io::AsRawFd;

    pub struct Connection {
        client: Stream,
        server: Stream,
        status: ConnectionStatus,
        c2s: State,
        s2c: State,
    }

    struct State {
        tx: pipe::Sender,
        rx: pipe::Receiver,
        buffer_max_size: usize,
        buffer_size: usize,
    }

    // --- impl splice::Connection --- //

    impl Connection {
        pub fn new(client: Stream, server: Stream) -> io::Result<Self> {
            Ok(Self {
                client,
                server,
                status: ConnectionStatus::Connected,
                c2s: State::new()?,
                s2c: State::new()?,
            })
        }

        /// Poll forwarding data between client and server.
        pub fn poll(&mut self, client_ready: bool, server_ready: bool) -> Poll<io::Result<()>> {
            todo!()
        }

        fn is_idle(&self) -> bool {
            self.c2s.buffer_size == 0 && self.s2c.buffer_size == 0
        }
    }

    // --- impl splice::State --- //

    impl State {
        fn new() -> io::Result<Self> {
            let (tx, rx) = pipe::new()?;
            let buffer_size = set_and_get_pipe_buffer_size(&rx, super::BUFFER_SIZE)?;

            Ok(Self {
                tx,
                rx,
                buffer_max_size: buffer_size,
                buffer_size: 0,
            })
        }

        fn is_idle(&self) -> bool {
            self.buffer_size == 0
        }
    }

    /// Set the pipe buffer size and return the actual buffer size.
    fn set_and_get_pipe_buffer_size(pipe_rx: &pipe::Receiver, size: usize) -> io::Result<usize> {
        let fd = pipe_rx.as_raw_fd();

        // Set the pipe buffer size
        let set_result = unsafe { libc::fcntl(fd, libc::F_SETPIPE_SZ, size as libc::c_int) };
        if set_result == -1 {
            return Err(io::Error::last_os_error());
        }

        // Get the actual pipe buffer size
        let actual_size = unsafe { libc::fcntl(fd, libc::F_GETPIPE_SZ) };
        if actual_size == -1 {
            return Err(io::Error::last_os_error());
        }

        Ok(actual_size as usize)
    }
}

// --- generic proxying --- //

/// Generic socket proxying implementation using `read`/`write`.
pub(crate) mod generic {
    use super::*;

    pub struct Connection {
        client: Stream,
        server: Stream,
        status: ConnectionStatus,
        c2s: State,
        s2c: State,
    }

    struct State {
        buf: Vec<u8>,
        pos: usize,
    }

    // --- impl generic::Connection --- //

    impl Connection {
        pub fn new(client: Stream, server: Stream) -> Self {
            Self {
                client,
                server,
                status: ConnectionStatus::Connected,
                c2s: State::new(),
                s2c: State::new(),
            }
        }

        /// Poll forwarding data between client and server.
        pub fn poll(&mut self, client_ready: bool, server_ready: bool) -> Poll<io::Result<()>> {
            todo!()
        }

        /// Check if the connection is idle (no buffered data).
        fn is_idle(&self) -> bool {
            self.c2s.is_empty() && self.s2c.is_empty()
        }
    }

    // --- impl generic::State --- //

    impl State {
        fn new() -> Self {
            Self {
                buf: Vec::with_capacity(BUFFER_SIZE),
                pos: 0,
            }
        }

        fn is_empty(&self) -> bool {
            self.pos >= self.buf.len()
        }
    }
}
