use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::net::{SocketAddr, TcpStream as StdTcpStream};
use std::ops;
use std::os::fd::{AsFd, BorrowedFd, FromRawFd};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream as StdUnixStream;
use std::task::Poll;

use mio::event::{self, Source as _};
use mio::net::{TcpStream, UnixStream};
use mio::{Interest, Registry, Token};
use socket2::{SockRef, Socket};

#[cfg(target_os = "linux")]
use mio::unix::pipe;

/// A non-blocking [`mio`] [`TcpStream`] or [`UnixStream`].
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Stream {
    Tcp(TcpStream),
    Unix(UnixStream),
}

// const _: [(); 32] = [(); std::mem::size_of::<PollStream>()];

/// The readiness state (readable | writable) of a [`Stream`].
pub(crate) struct Readiness(usize);

// --- impl Stream --- //

impl Stream {
    /// Shuts down the read, write, or both halves of this connection.
    pub fn shutdown(&mut self, how: std::net::Shutdown) -> io::Result<()> {
        match self {
            Stream::Tcp(stream) => stream.shutdown(how),
            Stream::Unix(stream) => stream.shutdown(how),
        }
    }

    /// Polls the stream to check if it is connected.
    pub fn poll_connected(&mut self) -> Poll<io::Result<()>> {
        if let Ok(Some(err)) = self.take_error() {
            // If we have an error, the stream is not connected
            return Poll::Ready(Err(err));
        }

        let peer_addr_res = match self {
            Stream::Tcp(stream) => stream.peer_addr().map(|_| ()),
            Stream::Unix(stream) => stream.peer_addr().map(|_| ()),
        };

        match peer_addr_res {
            Ok(_) => Poll::Ready(Ok(())),
            // `NotConnected` (`ENOTCONN`) or `EINPROGRESS` means the socket is
            // not yet connected, but still working on it.
            Err(err)
                if err.kind() == io::ErrorKind::NotConnected
                    || err.raw_os_error() == Some(libc::EINPROGRESS) =>
            {
                Poll::Pending
            }
            Err(err) => Poll::Ready(Err(err)),
        }
    }

    fn take_error(&mut self) -> io::Result<Option<io::Error>> {
        match self {
            Stream::Tcp(stream) => stream.take_error(),
            Stream::Unix(stream) => stream.take_error(),
        }
    }

    fn as_sockref(&self) -> SockRef {
        SockRef::from(self)
    }

    pub fn read_into_vec_capacity(&mut self, buf: &mut Vec<u8>) -> io::Result<usize> {
        let fd = self.as_raw_fd();
        let mut sock = self.as_sockref();
        let buf_len = buf.len();
        loop {
            match sock.recv(buf.spare_capacity_mut()) {
                Ok(read_len) => {
                    // SAFETY: `recv` guarantees that `read_len` bytes were read into `buf`.
                    unsafe {
                        buf.set_len(buf_len + read_len);
                    }
                    return Ok(read_len);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
                Err(e) => return Err(e),
            }
        }
    }
}

// Zero-copy splice operations are only available on Linux.
#[cfg(target_os = "linux")]
impl Stream {
    /// Reads data from the stream into the provided `pipe` using zero-copy
    /// `splice`.
    ///
    /// Visually: `self -> (splice) -> pipe.tx`
    pub fn read_into_pipe(&mut self, tx: &mut pipe::Sender, len: usize) -> io::Result<usize> {
        Self::splice(self.as_fd(), tx.as_fd(), len)
    }

    /// Writes data from the provided `pipe` into the stream using zero-copy
    /// `splice`.
    ///
    /// Visually: `pipe.rx -> (splice) -> self`
    pub fn write_from_pipe(&mut self, rx: &mut pipe::Receiver, len: usize) -> io::Result<usize> {
        Self::splice(rx.as_fd(), self.as_fd(), len)
    }

    fn splice(src: BorrowedFd, dst: BorrowedFd, len: usize) -> io::Result<usize> {
        let res = unsafe {
            libc::splice(
                src.as_raw_fd(),
                std::ptr::null_mut(),
                dst.as_raw_fd(),
                std::ptr::null_mut(),
                len,
                libc::SPLICE_F_MOVE | libc::SPLICE_F_NONBLOCK,
            )
        };
        if res < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(res as usize)
        }
    }
}

impl From<TcpStream> for Stream {
    fn from(stream: TcpStream) -> Self {
        Stream::Tcp(stream)
    }
}

impl From<UnixStream> for Stream {
    fn from(stream: UnixStream) -> Self {
        Stream::Unix(stream)
    }
}

impl AsFd for Stream {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match self {
            Stream::Tcp(stream) => stream.as_fd(),
            Stream::Unix(stream) => stream.as_fd(),
        }
    }
}

impl AsRawFd for Stream {
    fn as_raw_fd(&self) -> RawFd {
        match self {
            Stream::Tcp(stream) => stream.as_raw_fd(),
            Stream::Unix(stream) => stream.as_raw_fd(),
        }
    }
}

impl event::Source for Stream {
    fn register(
        &mut self,
        registry: &Registry,
        token: Token,
        interests: Interest,
    ) -> io::Result<()> {
        match self {
            Stream::Tcp(stream) => stream.register(registry, token, interests),
            Stream::Unix(stream) => stream.register(registry, token, interests),
        }
    }

    fn reregister(
        &mut self,
        registry: &Registry,
        token: Token,
        interests: Interest,
    ) -> io::Result<()> {
        match self {
            Stream::Tcp(stream) => stream.reregister(registry, token, interests),
            Stream::Unix(stream) => stream.reregister(registry, token, interests),
        }
    }

    fn deregister(&mut self, registry: &Registry) -> io::Result<()> {
        match self {
            Stream::Tcp(stream) => stream.deregister(registry),
            Stream::Unix(stream) => stream.deregister(registry),
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Stream::Tcp(stream) => stream.read(buf),
            Stream::Unix(stream) => stream.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Stream::Tcp(stream) => stream.write(buf),
            Stream::Unix(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Stream::Tcp(stream) => stream.flush(),
            Stream::Unix(stream) => stream.flush(),
        }
    }
}

// --- impl Readiness --- //

impl Readiness {
    pub const EMPTY: Self = Self(0b00);
    pub const READABLE: Self = Self(0b01);
    pub const WRITABLE: Self = Self(0b10);
    pub const READABLE_WRITABLE: Self = Self::READABLE.or(Self::WRITABLE);

    pub const fn is_empty(&self) -> bool {
        self.0 == Self::EMPTY.0
    }

    pub const fn is_readable(&self) -> bool {
        self.0 & Self::READABLE.0 != 0
    }

    pub const fn is_writable(&self) -> bool {
        self.0 & Self::WRITABLE.0 != 0
    }

    pub const fn unset_readable(&mut self) {
        self.0 &= !Self::READABLE.0;
    }

    pub const fn unset_writable(&mut self) {
        self.0 &= !Self::WRITABLE.0;
    }

    pub fn from_event(event: &event::Event) -> Self {
        let mut readiness = Self::EMPTY.0;
        if event.is_readable() || event.is_error() || event.is_read_closed() {
            readiness |= Self::READABLE.0;
        }
        if event.is_writable() || event.is_error() || event.is_write_closed() {
            readiness |= Self::WRITABLE.0;
        }
        Readiness(readiness)
    }

    pub const fn or(self, other: Readiness) -> Self {
        Self(self.0 | other.0)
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

#[cfg(test)]
mod tests {
    use std::cmp::min;
    use std::net::{Ipv6Addr, Shutdown};
    use std::net::{TcpListener as StdTcpListener, TcpStream as StdTcpStream};
    use std::thread;
    use std::time::Duration;

    use log::trace;
    use mio::unix::pipe;
    use rand::rngs::SmallRng;
    use rand::seq::IndexedRandom;
    use rand::{Rng, RngCore, SeedableRng};

    use super::*;
    use crate::logger;

    fn poll_fn<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        for _ in 0..100 {
            match f() {
                Ok(res) => return Ok(res),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
                Err(e) => return Err(e),
            }
        }
        panic!("poll_fn: operation did not complete in time");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_stream_slice() {
        logger::init_for_test();

        // Create a TCP listener and connect to it
        let mut listener = StdTcpListener::bind((Ipv6Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();

        // Client task
        let client_handle = thread::spawn(move || {
            let mut stream = StdTcpStream::connect(addr).unwrap();

            let mut rng = SmallRng::seed_from_u64(202506011309);
            let mut buf = vec![0u8; 1 << 20];
            rng.fill_bytes(&mut buf);

            thread::scope(|s| {
                const WRITE_SIZES: &[usize] = &[1, 256, 1 << 10];

                let writer = s.spawn(|| {
                    // Write some test data
                    let mut pos = 0;
                    let mut write_stream = stream.try_clone().unwrap();
                    let mut rng = rng.clone();
                    loop {
                        if pos >= buf.len() {
                            break;
                        }
                        let size = WRITE_SIZES.choose(&mut rng).unwrap();
                        let to_write = &buf[pos..min(pos + *size, buf.len())];
                        trace!(
                            "client: write_all: {pos}/{}, to_write: {}",
                            buf.len(),
                            to_write.len(),
                        );
                        write_stream.write_all(to_write).unwrap();
                        pos += to_write.len();

                        if rng.random_bool(0.1) {
                            thread::yield_now();
                        }
                    }
                    write_stream.shutdown(Shutdown::Write).unwrap();
                    drop(write_stream);

                    trace!("client: write: done");
                });

                // Read back the echoed data
                let mut read_buf = Vec::with_capacity(1 << 20);
                let mut read_stream = stream.try_clone().unwrap();
                read_stream.read_to_end(&mut read_buf).unwrap();
                assert_eq!(buf, read_buf);
                drop(read_stream);

                trace!("client: read: done");

                writer.join().unwrap();
            });

            drop(stream);

            buf.len()
        });

        // Accept connection from client
        let (mut server, _) = listener.accept().unwrap();
        server.set_nonblocking(true).unwrap();
        let mut server = Stream::Tcp(TcpStream::from_std(server));

        // Create a pipe
        let (mut tx, mut rx) = pipe::new().unwrap();

        // Echo data back to client via intermediate pipe
        let mut maybe_tx = Some(tx);
        let mut total_read_len = 0;
        let mut total_write_len = 0;

        let mut rng = SmallRng::seed_from_u64(202506011309);
        loop {
            if let Some(tx) = &mut maybe_tx {
                let read_len = poll_fn(|| server.read_into_pipe(tx, 4 << 10)).unwrap();
                trace!("server: read_into_pipe: {read_len}");
                total_read_len += read_len;
                if read_len == 0 {
                    maybe_tx = None;
                }
            }

            if rng.random_bool(0.1) {
                thread::yield_now();
            }

            let write_len = poll_fn(|| server.write_from_pipe(&mut rx, 4 << 10)).unwrap();
            trace!("server: write_into_pipe: {write_len}");
            total_write_len += write_len;
            if write_len == 0 {
                drop(rx);
                drop(server);
                break;
            }
        }

        let client_len = client_handle.join().unwrap();

        assert_eq!(client_len, total_read_len);
        assert_eq!(client_len, total_write_len);
    }
}
