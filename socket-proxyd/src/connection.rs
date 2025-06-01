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

pub struct Readiness(usize);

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
    pub(crate) fn poll(
        &mut self,
        client_rdy: Readiness,
        server_rdy: Readiness,
    ) -> Poll<io::Result<()>> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Splice(conn) => conn.poll(client_rdy, server_rdy),
            Self::Generic(conn) => conn.poll(client_rdy, server_rdy),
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

// --- impl Readiness --- //

impl Readiness {
    const EMPTY: usize = 0b00;
    const READABLE: usize = 0b01;
    const WRITABLE: usize = 0b10;

    fn is_empty(&self) -> bool {
        self.0 == Self::EMPTY
    }

    fn is_readable(&self) -> bool {
        self.0 & Self::READABLE != 0
    }

    fn is_writable(&self) -> bool {
        self.0 & Self::WRITABLE != 0
    }

    fn unset_readable(&mut self) {
        self.0 &= !Self::READABLE;
    }

    fn unset_writable(&mut self) {
        self.0 &= !Self::WRITABLE;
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
        pub fn poll(
            &mut self,
            client_rdy: Readiness,
            server_rdy: Readiness,
        ) -> Poll<io::Result<()>> {
            // TODO: Implement splice-based forwarding
            // For now, this is a placeholder that will be implemented later
            Poll::Pending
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

        fn is_empty(&self) -> bool {
            self.buffer_size == 0
        }

        fn has_space(&self) -> bool {
            self.buffer_size < self.buffer_max_size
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
    use std::net::Shutdown;

    use super::*;

    pub struct Connection {
        client: Stream,
        server: Stream,
        c2s: State,
        s2c: State,
    }

    struct State {
        buf: Vec<u8>,
        pos: usize,
        read_closed: bool,
        write_closed: bool,
    }

    // --- impl generic::Connection --- //

    impl Connection {
        pub fn new(client: Stream, server: Stream) -> Self {
            Self {
                client,
                server,
                c2s: State::new(),
                s2c: State::new(),
            }
        }

        /// Poll forwarding data between client and server.
        pub fn poll(
            &mut self,
            mut client_rdy: Readiness,
            mut server_rdy: Readiness,
        ) -> Poll<io::Result<()>> {
            loop {
                // client -> server
                match Self::poll_direction(
                    &mut self.client,
                    &mut self.server,
                    &mut self.c2s,
                    &mut client_rdy,
                    &mut server_rdy,
                ) {
                    Poll::Ready(Ok(())) => return Poll::Ready(Ok(())),
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => {}
                }

                // server -> client
                match Self::poll_direction(
                    &mut self.server,
                    &mut self.client,
                    &mut self.s2c,
                    &mut server_rdy,
                    &mut client_rdy,
                ) {
                    Poll::Ready(Ok(())) => return Poll::Ready(Ok(())),
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => {}
                }

                // No more work to do
                if client_rdy.is_empty() && server_rdy.is_empty() {
                    return Poll::Pending;
                }
            }
        }

        /// Poll forwarding data in one direction.
        fn poll_direction(
            src: &mut Stream,
            dst: &mut Stream,
            state: &mut State,
            src_rdy: &mut Readiness,
            dst_rdy: &mut Readiness,
        ) -> Poll<io::Result<()>> {
            if state.write_closed {
                src_rdy.unset_readable();
                dst_rdy.unset_writable();
                return Poll::Ready(Ok(()));
            }

            if src_rdy.is_readable() {
                match state.poll_read(src) {
                    Poll::Ready(Ok(n)) => {
                        if n == 0 {
                            // EOF reached, mark as read closed
                            state.read_closed = true;
                            src_rdy.unset_readable();
                        }
                    }
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => src_rdy.unset_readable(),
                }
            }

            if dst_rdy.is_writable() {
                match state.poll_write(dst) {
                    Poll::Ready(Ok(n)) => {
                        if n == 0 {
                            // Write closed
                            state.write_closed = true;
                            src_rdy.unset_readable();
                            dst_rdy.unset_writable();
                            return Poll::Ready(Ok(()));
                        }
                    }
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => dst_rdy.unset_writable(),
                }
            }

            Poll::Pending
        }
    }

    // --- impl generic::State --- //

    impl State {
        fn new() -> Self {
            Self {
                buf: Vec::with_capacity(BUFFER_SIZE),
                pos: 0,
                read_closed: false,
                write_closed: false,
            }
        }

        fn is_empty(&self) -> bool {
            self.pos >= self.buf.len()
        }

        fn has_space(&self) -> bool {
            self.buf.len() < self.buf.capacity()
        }

        fn poll_read(&mut self, stream: &mut Stream) -> Poll<io::Result<usize>> {
            if !self.has_space() {
                return Poll::Pending;
            }
            if self.read_closed {
                return Poll::Ready(Ok(0));
            }

            match stream.read_into_vec_capacity(&mut self.buf) {
                Ok(0) => Poll::Ready(Ok(0)), // EOF
                Ok(n) => Poll::Ready(Ok(n)),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => Poll::Pending,
                Err(e) => Poll::Ready(Err(e)),
            }
        }

        fn poll_write(&mut self, stream: &mut Stream) -> Poll<io::Result<usize>> {
            if self.is_empty() {
                // The read side closed and we've finished flushing the buffer;
                // time to shut down the write side.
                if self.read_closed {
                    stream.shutdown(Shutdown::Write)?;
                }
                return Poll::Pending;
            }

            match stream.write(&self.buf[self.pos..]) {
                Ok(0) => Poll::Ready(Ok(0)), // EOF
                Ok(n) => {
                    self.pos += n;
                    // Reset buffer if we've written everything
                    if self.pos >= self.buf.len() {
                        self.buf.clear();
                        self.pos = 0;
                    }
                    Poll::Ready(Ok(n))
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => Poll::Pending,
                Err(e) => Poll::Ready(Err(e)),
            }
        }
    }
}
