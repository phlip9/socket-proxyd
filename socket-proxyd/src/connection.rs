use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream as StdTcpStream};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream as StdUnixStream;
use std::task::Poll;

use log::trace;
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

    pub(crate) fn streams_mut(&mut self) -> (&mut Stream, &mut Stream) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Splice(conn) => conn.streams_mut(),
            Self::Generic(conn) => conn.streams_mut(),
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
    const EMPTY: Self = Self(0b00);
    const READABLE: Self = Self(0b01);
    const WRITABLE: Self = Self(0b10);

    fn is_empty(&self) -> bool {
        self.0 == Self::EMPTY.0
    }

    fn is_readable(&self) -> bool {
        self.0 & Self::READABLE.0 != 0
    }

    fn is_writable(&self) -> bool {
        self.0 & Self::WRITABLE.0 != 0
    }

    fn unset_readable(&mut self) {
        self.0 &= !Self::READABLE.0;
    }

    fn unset_writable(&mut self) {
        self.0 &= !Self::WRITABLE.0;
    }

    fn from_event(event: &event::Event) -> Self {
        let mut readiness = Self::EMPTY.0;
        if event.is_readable() {
            readiness |= Self::READABLE.0;
        }
        if event.is_writable() {
            readiness |= Self::WRITABLE.0;
        }
        Readiness(readiness)
    }

    fn or(mut self, other: Readiness) -> Self {
        self.0 |= other.0;
        self
    }
}

#[cfg(test)]
impl std::fmt::Debug for Readiness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // ex: `Readable | Writable`
        if self.is_empty() {
            f.write_str("Empty")
        } else {
            let mut parts = Vec::new();
            if self.is_readable() {
                parts.push("Readable");
            }
            if self.is_writable() {
                parts.push("Writable");
            }
            write!(f, "{}", parts.join(" | "))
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

        pub fn streams_mut(&mut self) -> (&mut Stream, &mut Stream) {
            (&mut self.client, &mut self.server)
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

        pub fn streams_mut(&mut self) -> (&mut Stream, &mut Stream) {
            (&mut self.client, &mut self.server)
        }

        /// Poll forwarding data between client and server.
        pub fn poll(
            &mut self,
            mut client_rdy: Readiness,
            mut server_rdy: Readiness,
        ) -> Poll<io::Result<()>> {
            loop {
                // client -> server
                trace!("client -> server");
                match Self::poll_direction(
                    &mut self.client,
                    &mut self.server,
                    &mut self.c2s,
                    &mut client_rdy,
                    &mut server_rdy,
                ) {
                    Poll::Ready(Ok(())) => {}
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => {}
                }

                // server -> client
                trace!("server -> client");
                match Self::poll_direction(
                    &mut self.server,
                    &mut self.client,
                    &mut self.s2c,
                    &mut server_rdy,
                    &mut client_rdy,
                ) {
                    Poll::Ready(Ok(())) => {}
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => {}
                }

                if self.s2c.write_closed && self.c2s.write_closed {
                    trace!("closed");
                    return Poll::Ready(Ok(()));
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
            if state.read_closed {
                src_rdy.unset_readable();
            }

            if state.write_closed {
                src_rdy.unset_readable();
                dst_rdy.unset_writable();
                return Poll::Ready(Ok(()));
            }

            if src_rdy.is_readable() {
                match state.poll_read(src) {
                    Poll::Ready(Ok(n)) => {
                        if n == 0 {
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
                Ok(0) => {
                    self.read_closed = true;
                    Poll::Ready(Ok(0))
                }
                Ok(n) => Poll::Ready(Ok(n)),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => Poll::Pending,
                Err(e) => Poll::Ready(Err(e)),
            }
        }

        fn poll_write(&mut self, stream: &mut Stream) -> Poll<io::Result<usize>> {
            if self.is_empty() {
                // The read side closed and we've finished flushing the buffer;
                // time to shut down the write side.
                if self.read_closed && !self.write_closed {
                    trace!("write: half-close");
                    // TODO(phlip9): remove
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    stream.shutdown(Shutdown::Write)?;
                }
                return Poll::Pending;
            }

            match stream.write(&self.buf[self.pos..]) {
                Ok(0) => {
                    trace!("write: EOF");
                    self.write_closed = true;
                    Poll::Ready(Ok(0)) // EOF
                }
                Ok(n) => {
                    trace!("write: {n} B, {:?}", &self.buf[self.pos..]);
                    self.pos += n;
                    // Reset buffer if we've written everything
                    if self.pos >= self.buf.len() {
                        trace!("write: buffer reset");
                        self.buf.clear();
                        self.pos = 0;
                    }
                    Poll::Ready(Ok(n))
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    trace!("write: WouldBlock");
                    Poll::Pending
                }
                Err(e) => Poll::Ready(Err(e)),
            }
        }
    }
}

#[cfg(test)]
mod test {
    use mio::net::TcpListener;
    use std::net::{Ipv6Addr, Shutdown, TcpListener as StdTcpListener, TcpStream as StdTcpStream};
    use std::thread;
    use std::time::Duration;

    use crate::connect::Connect;

    use super::*;

    #[test]
    fn test_connection_echo() {
        // Build the stderr logger.
        env_logger::Builder::new()
            .parse_default_env()
            .format_file(false)
            .format_target(false)
            .init();

        let method = ProxyMethod::Generic;
        let mut poll = mio::Poll::new().unwrap();
        let connect_token = Token(0);
        let client_token = Token(1);
        let server_token = Token(2);

        let proxy_listener =
            StdTcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0))).unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();

        let server_listener =
            StdTcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0))).unwrap();
        let server_addr = server_listener.local_addr().unwrap();

        // Echo server thread
        let server_thread = thread::spawn(move || {
            let (mut stream, _) = server_listener.accept().unwrap();

            let mut buf = [0; 1024];
            loop {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    trace!("server: EOF");
                    break; // EOF
                }
                trace!("server: read {n} bytes");
                stream.write_all(&buf[..n]).unwrap(); // Echo back
                trace!("server: write {n} bytes");
            }
        });

        // Client thread
        let client_thread = thread::spawn(move || {
            let mut stream = StdTcpStream::connect(proxy_addr).unwrap();
            stream.write_all(b"Hello, world!").unwrap();
            trace!("client: write_all");
            stream.shutdown(Shutdown::Write).unwrap();
            trace!("client: shutdown");

            thread::sleep(Duration::from_millis(100));
            trace!("client: slept");

            let mut buf = Vec::new();
            stream.read_to_end(&mut buf).unwrap();
            trace!("client: read");
            assert_eq!(buf, b"Hello, world!");
        });

        // Proxy event loop
        let (mut client, _) = proxy_listener.accept().unwrap();
        client.set_nonblocking(true).unwrap();
        let client_sock = Stream::Tcp(TcpStream::from_std(client));

        let dst = ResolvedDestination::SocketAddrs(vec![server_addr].into_boxed_slice());
        let server_sock = connect(&mut poll, connect_token, &dst);

        let mut events = mio::Events::with_capacity(1);
        let mut connection = Connection::new(method, client_sock, server_sock).unwrap();
        let (client_sock, server_sock) = connection.streams_mut();
        poll.registry()
            .register(
                client_sock,
                client_token,
                Interest::READABLE | Interest::WRITABLE,
            )
            .unwrap();
        poll.registry()
            .reregister(
                server_sock,
                server_token,
                Interest::READABLE | Interest::WRITABLE,
            )
            .unwrap();
        for _ in 0..100 {
            poll.poll(&mut events, Some(Duration::from_millis(10)))
                .unwrap();

            // dbg!(&events);

            let mut client_rdy = Readiness::EMPTY;
            let mut server_rdy = Readiness::EMPTY;

            for event in &events {
                if event.token() == client_token {
                    client_rdy = client_rdy.or(Readiness::from_event(event));
                } else if event.token() == server_token {
                    server_rdy = server_rdy.or(Readiness::from_event(event));
                } else {
                    panic!("Unexpected event token: {:?}", event.token());
                }
            }

            trace!("client_rdy: {client_rdy:?}, server_rdy: {server_rdy:?}");

            if !client_rdy.is_empty() || !server_rdy.is_empty() {
                match connection.poll(client_rdy, server_rdy) {
                    Poll::Ready(res) => break, // Finished
                    Poll::Ready(Err(e)) => panic!("Connection error: {}", e),
                    Poll::Pending => (), // Still waiting for data
                }
            }
        }

        server_thread.join().unwrap();
        client_thread.join().unwrap();

        drop(connection);
    }

    fn connect(poll: &mut mio::Poll, token: Token, dst: &ResolvedDestination) -> Stream {
        let mut connect = Connect::new(poll.registry(), token, dst).unwrap();
        let mut events = mio::Events::with_capacity(1);
        for _ in 0..100 {
            poll.poll(&mut events, Some(Duration::from_millis(10)))
                .unwrap();

            for event in &events {
                if event.token() == token && event.is_writable() {
                    match connect.poll() {
                        Poll::Ready(Ok(stream)) => return stream,
                        Poll::Ready(Err(e)) => panic!("Connection failed: {}", e),
                        Poll::Pending => (),
                    }
                }
            }
        }
        panic!("Connection did not complete in time");
    }
}
