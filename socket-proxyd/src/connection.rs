use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream as StdTcpStream};
use std::ops;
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

    const fn is_empty(&self) -> bool {
        self.0 == Self::EMPTY.0
    }

    const fn is_readable(&self) -> bool {
        self.0 & Self::READABLE.0 != 0
    }

    const fn is_writable(&self) -> bool {
        self.0 & Self::WRITABLE.0 != 0
    }

    const fn unset_readable(&mut self) {
        self.0 &= !Self::READABLE.0;
    }

    const fn unset_writable(&mut self) {
        self.0 &= !Self::WRITABLE.0;
    }

    fn from_event(event: &event::Event) -> Self {
        let mut readiness = Self::EMPTY.0;
        if event.is_readable() || event.is_error() || event.is_read_closed() {
            readiness |= Self::READABLE.0;
        }
        if event.is_writable() || event.is_error() || event.is_write_closed() {
            readiness |= Self::WRITABLE.0;
        }
        Readiness(readiness)
    }

    const fn or(mut self, other: Readiness) -> Self {
        self.0 |= other.0;
        self
    }
}

impl ops::BitOr for Readiness {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl ops::BitOrAssign for Readiness {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

impl std::fmt::Debug for Readiness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // ex: `Readable | Writable`
        if self.is_empty() {
            f.write_str("Empty")
        } else {
            if self.is_readable() {
                f.write_str("Readable")?;
            }
            if self.is_writable() {
                if self.is_readable() {
                    f.write_str(" | ")?;
                }
                f.write_str("Writable")?;
            }
            Ok(())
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
        client_rdy: Readiness,
        server_rdy: Readiness,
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
                client_rdy: Readiness::EMPTY,
                server_rdy: Readiness::EMPTY,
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
            client_rdy: Readiness,
            server_rdy: Readiness,
        ) -> Poll<io::Result<()>> {
            self.client_rdy |= client_rdy;
            self.server_rdy |= server_rdy;

            loop {
                let mut maybe_have_work = false;

                #[cfg(test)]
                trace!(
                    "poll: client_rdy: {:?}, server_rdy: {:?}",
                    self.client_rdy, self.server_rdy
                );

                // client -> server
                trace!("client -> server");
                match Self::poll_direction(
                    &mut self.client,
                    &mut self.server,
                    &mut self.c2s,
                    &mut self.client_rdy,
                    &mut self.server_rdy,
                ) {
                    Ok(have_work) => maybe_have_work = have_work,
                    Err(e) => return Poll::Ready(Err(e)),
                }

                // server -> client
                trace!("server -> client");
                match Self::poll_direction(
                    &mut self.server,
                    &mut self.client,
                    &mut self.s2c,
                    &mut self.server_rdy,
                    &mut self.client_rdy,
                ) {
                    Ok(have_work) => maybe_have_work = have_work,
                    Err(e) => return Poll::Ready(Err(e)),
                }

                if self.c2s.write_closed && self.s2c.write_closed {
                    trace!("closed");
                    return Poll::Ready(Ok(()));
                }

                // No more work to do
                if !maybe_have_work {
                    return Poll::Pending;
                }
            }
        }

        /// Poll forwarding data in one direction.
        ///
        /// Returns `Ok(true)` if there was work done and we potentially have
        /// more work to do. Returns `Ok(false)` if both directions are blocked
        /// or closed.
        fn poll_direction(
            src: &mut Stream,
            dst: &mut Stream,
            state: &mut State,
            src_rdy: &mut Readiness,
            dst_rdy: &mut Readiness,
        ) -> io::Result<bool> {
            if state.write_closed {
                trace!("poll_direction: write already closed");
                src_rdy.unset_readable();
                dst_rdy.unset_writable();
                return Ok(false);
            }

            if state.read_closed {
                trace!("poll_direction: read already closed");
                src_rdy.unset_readable();
            }

            let mut maybe_have_work = false;

            if src_rdy.is_readable() && !state.read_closed {
                match state.poll_read(src, src_rdy) {
                    Poll::Ready(Ok(n)) => maybe_have_work = n > 0,
                    Poll::Ready(Err(e)) => return Err(e),
                    Poll::Pending => (),
                }
            }

            if dst_rdy.is_writable() && !state.write_closed {
                match state.poll_write(dst, dst_rdy) {
                    Poll::Ready(Ok(n)) => {
                        // Write closed
                        if n == 0 {
                            src_rdy.unset_readable();
                            return Ok(false);
                        } else {
                            maybe_have_work = true;
                        }
                    }
                    Poll::Ready(Err(e)) => return Err(e),
                    Poll::Pending => (),
                }
            }

            Ok(maybe_have_work)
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

        fn poll_read(
            &mut self,
            stream: &mut Stream,
            rdy: &mut Readiness,
        ) -> Poll<io::Result<usize>> {
            debug_assert!(!self.read_closed);
            debug_assert!(rdy.is_readable());

            trace!(
                "read: rdy: {rdy:?}, buf pos/size/cap = {}/{}/{}",
                self.pos,
                self.buf.len(),
                self.buf.capacity(),
            );

            if !self.has_space() {
                trace!("read: buffer full, waiting for write");
                return Poll::Pending;
            }

            match stream.read_into_vec_capacity(&mut self.buf) {
                Ok(0) => {
                    trace!("read: EOF");
                    self.read_closed = true;
                    rdy.unset_readable();
                    Poll::Ready(Ok(0))
                }
                Ok(n) => {
                    trace!("read: {n} B");
                    Poll::Ready(Ok(n))
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    trace!("read: WouldBlock");
                    rdy.unset_readable();
                    Poll::Pending
                }
                Err(e) => Poll::Ready(Err(e)),
            }
        }

        fn poll_write(
            &mut self,
            stream: &mut Stream,
            rdy: &mut Readiness,
        ) -> Poll<io::Result<usize>> {
            debug_assert!(!self.write_closed);
            debug_assert!(rdy.is_writable());

            trace!(
                "write: rdy: {rdy:?}, buf pos/size/cap = {}/{}/{}",
                self.pos,
                self.buf.len(),
                self.buf.capacity(),
            );

            if self.is_empty() {
                // The read side closed and we've finished flushing the buffer;
                // time to shut down the write side.
                if self.read_closed {
                    trace!("write: buffer empty and read closed => write half-close");
                    stream.shutdown(Shutdown::Write)?;
                    self.write_closed = true;
                    rdy.unset_writable();
                    return Poll::Ready(Ok(0));
                } else {
                    trace!("write: buffer empty, waiting for read");
                    return Poll::Pending;
                }
            }

            match stream.write(&self.buf[self.pos..]) {
                Ok(0) => {
                    trace!("write: EOF");
                    self.write_closed = true;
                    rdy.unset_writable();
                    Poll::Ready(Ok(0)) // EOF
                }
                Ok(n) => {
                    trace!("write: {n} B");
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
                    rdy.unset_writable();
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
            trace!("client: write half-close");

            thread::sleep(Duration::from_millis(20));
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
                    // Finished
                    Poll::Ready(res) => {
                        drop(connection);
                        break;
                    }
                    Poll::Ready(Err(e)) => panic!("Connection error: {}", e),
                    Poll::Pending => (), // Still waiting for data
                }
            }
        }

        server_thread.join().unwrap();
        client_thread.join().unwrap();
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
