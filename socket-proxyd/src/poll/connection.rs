use std::io::{self, Write};
use std::task::Poll;

use log::trace;

use crate::poll::stream::{Readiness, Stream};

const BUFFER_SIZE: usize = 256 << 10; // 256 KiB

/// The platform preferred state machine for forwarding data.
#[cfg(target_os = "linux")]
pub(crate) type State = splice::State;
#[cfg(not(target_os = "linux"))]
pub(crate) type State = generic::State;

/// A _connected_ bidirectional proxy connection between client and server.
pub(crate) struct Connection<S> {
    pub client: PollStream,
    pub server: PollStream,
    c2s: S,
    s2c: S,
}

// #[cfg(target_os = "linux")]
// const _: [(); 176] = [(); std::mem::size_of::<Connection<splice::State>>()];
// const _: [(); 144] = [(); std::mem::size_of::<Connection<generic::State>>()];

/// A wrapper around a [`Stream`] that also tracks readiness state.
pub struct PollStream {
    pub stream: Stream,
    pub rdy: Readiness,
}

/// Trait abstracting the state machine for forwarding data in one direction
/// (client->server or server->client) via an internal, backend-specific
/// buffering strategy.
///
/// See: [`splice::State`] and [`generic::State`].
pub trait ForwardingState: Sized {
    fn new() -> io::Result<Self>;

    /// Poll reading data from the source stream into internal buffers.
    fn poll_read(&mut self, stream: &mut PollStream)
    -> Poll<io::Result<usize>>;

    /// Poll writing data from internal buffers to the destination stream.
    fn poll_write(
        &mut self,
        stream: &mut PollStream,
    ) -> Poll<io::Result<usize>>;

    /// Returns true if the write side of this direction is closed.
    fn is_write_closed(&self) -> bool;

    /// Returns true if the read side of this direction is closed.
    fn is_read_closed(&self) -> bool;
}

// --- impl Connection --- //

impl<S: ForwardingState> Connection<S> {
    /// Create a new connected proxy connection.
    ///
    /// Both client and server streams must be connected and ready for I/O.
    pub(crate) fn new(client: Stream, server: Stream) -> io::Result<Self> {
        Ok(Self {
            client: PollStream {
                stream: client,
                rdy: Readiness::READABLE_WRITABLE,
            },
            server: PollStream {
                stream: server,
                rdy: Readiness::READABLE_WRITABLE,
            },
            c2s: S::new()?,
            s2c: S::new()?,
        })
    }

    #[inline]
    pub(crate) fn add_client_rdy(&mut self, rdy: Readiness) {
        self.client.rdy |= rdy;
    }
    #[inline]
    pub(crate) fn add_server_rdy(&mut self, rdy: Readiness) {
        self.server.rdy |= rdy;
    }

    #[cfg(test)]
    fn poll_with_rdy(
        &mut self,
        client_rdy: Readiness,
        server_rdy: Readiness,
    ) -> Poll<io::Result<()>> {
        self.client.rdy |= client_rdy;
        self.server.rdy |= server_rdy;

        self.poll()
    }

    /// Poll forwarding data on this `Connection`
    ///
    /// ### Returns
    ///
    /// * `Poll::Ready(Ok(()))` if the connection is fully closed.
    /// * `Poll::Ready(Err(e))` if an error occurred.
    /// * `Poll::Pending` if the connection is still active and data is being forwarded.
    pub(crate) fn poll(&mut self) -> Poll<io::Result<()>> {
        loop {
            let mut maybe_have_work;

            trace!(
                "poll: client.rdy: {:?}, server.rdy: {:?}",
                self.client.rdy, self.server.rdy
            );

            // client -> server
            trace!("client -> server");
            match Self::poll_direction(
                &mut self.client,
                &mut self.server,
                &mut self.c2s,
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
            ) {
                Ok(have_work) => maybe_have_work |= have_work,
                Err(e) => return Poll::Ready(Err(e)),
            }

            if self.c2s.is_write_closed() && self.s2c.is_write_closed() {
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
        src: &mut PollStream,
        dst: &mut PollStream,
        state: &mut S,
    ) -> io::Result<bool> {
        if state.is_write_closed() {
            trace!("poll_direction: write already closed");
            src.rdy.unset_readable();
            dst.rdy.unset_writable();
            return Ok(false);
        }

        if state.is_read_closed() {
            trace!("poll_direction: read already closed");
            src.rdy.unset_readable();
        }

        let mut maybe_have_work = false;

        if src.rdy.is_readable() && !state.is_read_closed() {
            match state.poll_read(src) {
                Poll::Ready(Ok(n)) => maybe_have_work = n > 0,
                Poll::Ready(Err(e)) => return Err(e),
                Poll::Pending => (),
            }
        }

        if dst.rdy.is_writable() && !state.is_write_closed() {
            match state.poll_write(dst) {
                Poll::Ready(Ok(n)) => {
                    // Write closed
                    if n == 0 {
                        src.rdy.unset_readable();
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

// --- splice proxying --- //

/// Linux-only proxying implementation using `splice`.
#[cfg(target_os = "linux")]
pub mod splice {
    use super::*;

    use mio::unix::pipe;
    use std::net::Shutdown;
    use std::os::unix::io::AsRawFd;

    pub struct State {
        tx: pipe::Sender,
        rx: pipe::Receiver,
        buffer_max_size: usize,
        buffer_size: usize,
        is_read_closed: bool,
        is_write_closed: bool,
    }

    // --- impl splice::State --- //

    impl State {
        fn is_empty(&self) -> bool {
            self.buffer_size == 0
        }

        fn has_space(&self) -> bool {
            self.buffer_size < self.buffer_max_size
        }
    }

    impl ForwardingState for State {
        fn new() -> io::Result<Self> {
            let (tx, rx) = pipe::new()?;
            let buffer_max_size =
                set_and_get_pipe_buffer_size(&rx, super::BUFFER_SIZE)?;

            Ok(Self {
                tx,
                rx,
                buffer_max_size,
                buffer_size: 0,
                is_write_closed: false,
                is_read_closed: false,
            })
        }

        fn poll_read(
            &mut self,
            poll_stream: &mut PollStream,
        ) -> Poll<io::Result<usize>> {
            let stream = &mut poll_stream.stream;
            let rdy = &mut poll_stream.rdy;
            debug_assert!(!self.is_read_closed);
            debug_assert!(rdy.is_readable());

            trace!(
                "read: rdy: {rdy:?}, buffer_size: {}/{}",
                self.buffer_size, self.buffer_max_size,
            );

            if !self.has_space() {
                trace!("read: buffer full, waiting for write");
                return Poll::Pending;
            }

            let available_space = self.buffer_max_size - self.buffer_size;
            match stream.read_into_pipe(&mut self.tx, available_space) {
                Ok(0) => {
                    trace!("read: EOF");
                    self.is_read_closed = true;
                    rdy.unset_readable();
                    Poll::Ready(Ok(0))
                }
                Ok(n) => {
                    trace!("read: {n} B");
                    self.buffer_size += n;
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
            poll_stream: &mut PollStream,
        ) -> Poll<io::Result<usize>> {
            let stream = &mut poll_stream.stream;
            let rdy = &mut poll_stream.rdy;
            debug_assert!(!self.is_write_closed);
            debug_assert!(rdy.is_writable());

            trace!(
                "write: rdy: {rdy:?}, buffer_size: {}/{}",
                self.buffer_size, self.buffer_max_size,
            );

            if self.is_empty() {
                // The read side closed and we've finished flushing the buffer;
                // time to shut down the write side.
                if self.is_read_closed {
                    trace!(
                        "write: buffer empty and read closed => write half-close"
                    );
                    stream.shutdown(Shutdown::Write)?;
                    self.is_write_closed = true;
                    rdy.unset_writable();
                    return Poll::Ready(Ok(0));
                } else {
                    trace!("write: buffer empty, waiting for read");
                    return Poll::Pending;
                }
            }

            match stream.write_from_pipe(&mut self.rx, self.buffer_size) {
                Ok(0) => {
                    trace!("write: EOF");
                    self.is_write_closed = true;
                    rdy.unset_writable();
                    Poll::Ready(Ok(0)) // EOF
                }
                Ok(n) => {
                    trace!("write: {n} B");
                    self.buffer_size -= n;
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

        fn is_write_closed(&self) -> bool {
            self.is_write_closed
        }

        fn is_read_closed(&self) -> bool {
            self.is_read_closed
        }
    }

    /// Set the pipe buffer size and return the actual buffer size.
    fn set_and_get_pipe_buffer_size(
        pipe_rx: &pipe::Receiver,
        size: usize,
    ) -> io::Result<usize> {
        let fd = pipe_rx.as_raw_fd();

        // Set the pipe buffer size
        let set_result =
            unsafe { libc::fcntl(fd, libc::F_SETPIPE_SZ, size as libc::c_int) };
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
pub mod generic {
    use std::net::Shutdown;

    use super::*;

    pub struct State {
        buf: Vec<u8>,
        pos: usize,
        read_closed: bool,
        write_closed: bool,
    }

    // --- impl generic::State --- //

    impl State {
        fn is_empty(&self) -> bool {
            self.pos >= self.buf.len()
        }

        fn has_space(&self) -> bool {
            self.buf.len() < self.buf.capacity()
        }
    }

    impl ForwardingState for State {
        fn new() -> io::Result<Self> {
            Ok(Self {
                buf: Vec::with_capacity(BUFFER_SIZE),
                pos: 0,
                read_closed: false,
                write_closed: false,
            })
        }

        fn poll_read(
            &mut self,
            poll_stream: &mut PollStream,
        ) -> Poll<io::Result<usize>> {
            let stream = &mut poll_stream.stream;
            let rdy = &mut poll_stream.rdy;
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
            poll_stream: &mut PollStream,
        ) -> Poll<io::Result<usize>> {
            let stream = &mut poll_stream.stream;
            let rdy = &mut poll_stream.rdy;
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
                    trace!(
                        "write: buffer empty and read closed => write half-close"
                    );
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

        fn is_write_closed(&self) -> bool {
            self.write_closed
        }

        fn is_read_closed(&self) -> bool {
            self.read_closed
        }
    }
}

#[cfg(test)]
mod test {
    use mio::Interest;
    use mio::Token;
    use mio::net::TcpStream;

    use rand::RngCore;
    use rand::SeedableRng;
    use rand::rngs::SmallRng;
    use std::io::{Read, Write};
    use std::net::{
        Ipv6Addr, Shutdown, SocketAddr, TcpListener as StdTcpListener,
        TcpStream as StdTcpStream,
    };
    use std::thread;
    use std::time::Duration;

    use crate::logger;
    use crate::poll::connect::Connect;
    use crate::poll::proxy::ResolvedDestination;
    use crate::poll::stream::Stream;

    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn test_connection_echo_splice() {
        do_connection_echo_test::<splice::State>();
    }

    #[test]
    fn test_connection_echo_generic() {
        do_connection_echo_test::<generic::State>();
    }

    fn do_connection_echo_test<S: ForwardingState>() {
        logger::init_for_test();

        let mut poll = mio::Poll::new().unwrap();
        let connect_token = Token(0);
        let client_token = Token(1);
        let server_token = Token(2);

        // Setup listeners
        let proxy_listener =
            StdTcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))
                .unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();

        let server_listener =
            StdTcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, 0)))
                .unwrap();
        let server_addr = server_listener.local_addr().unwrap();

        // Echo server thread
        let server_thread = thread::spawn(move || {
            let (mut stream, _) = server_listener.accept().unwrap();

            let mut buf = [0; 8 << 10];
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
            let mut rng = SmallRng::seed_from_u64(202506011359);
            let mut write_buf = vec![0; 1 << 20];
            rng.fill_bytes(&mut write_buf);

            let mut stream = StdTcpStream::connect(proxy_addr).unwrap();
            stream.write_all(&write_buf).unwrap();
            trace!("client: write_all");
            stream.shutdown(Shutdown::Write).unwrap();
            trace!("client: write half-close");

            thread::sleep(Duration::from_millis(20));
            trace!("client: slept");

            let mut read_buf = Vec::new();
            stream.read_to_end(&mut read_buf).unwrap();
            trace!("client: read");
            assert_eq!(read_buf, write_buf);
        });

        // Setup connections
        let (client, _) = proxy_listener.accept().unwrap();
        client.set_nonblocking(true).unwrap();
        let client_sock = Stream::Tcp(TcpStream::from_std(client));

        let dst = ResolvedDestination::SocketAddrs(
            vec![server_addr].into_boxed_slice(),
        );
        let server_sock = connect(&mut poll, connect_token, &dst);

        let mut connection =
            Connection::<S>::new(client_sock, server_sock).unwrap();
        poll.registry()
            .register(
                &mut connection.client.stream,
                client_token,
                Interest::READABLE | Interest::WRITABLE,
            )
            .unwrap();
        poll.registry()
            .reregister(
                &mut connection.server.stream,
                server_token,
                Interest::READABLE | Interest::WRITABLE,
            )
            .unwrap();

        // Event loop
        let mut events = mio::Events::with_capacity(1);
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

            trace!(
                "event: client_rdy: {client_rdy:?}, server_rdy: {server_rdy:?}"
            );

            if !client_rdy.is_empty() || !server_rdy.is_empty() {
                match connection.poll_with_rdy(client_rdy, server_rdy) {
                    // Finished
                    Poll::Ready(Ok(())) => {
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

    fn connect(
        poll: &mut mio::Poll,
        token: Token,
        dst: &ResolvedDestination,
    ) -> Stream {
        let mut connect = Connect::new(dst).unwrap();
        connect.register(poll.registry(), token).unwrap();
        let mut events = mio::Events::with_capacity(1);
        for _ in 0..100 {
            poll.poll(&mut events, Some(Duration::from_millis(10)))
                .unwrap();

            for event in &events {
                if event.token() == token && event.is_writable() {
                    match connect.poll() {
                        Poll::Ready(Ok(stream)) => return stream,
                        Poll::Ready(Err(e)) => {
                            panic!("Connection failed: {}", e)
                        }
                        Poll::Pending => (),
                    }
                }
            }
        }
        panic!("Connection did not complete in time");
    }
}
