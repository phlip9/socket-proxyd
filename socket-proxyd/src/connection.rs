use std::io::{self, Read, Write};
use std::os::unix::io::{AsRawFd, RawFd};

use mio::event::Source;
use mio::net::{TcpStream, UnixStream};
use mio::{Interest, Registry, Token};

#[cfg(target_os = "linux")]
use splice::BidiSpliceState;

use generic::BidiBufferState;

const BUFFER_SIZE: usize = 256 << 10; // 256 KiB

/// An accepted client connection and a pending server connection waiting to be
/// established. Once the server connection is established, this becomes a
/// connected [`Connection`].
pub(crate) struct Connect {
    client: Stream,
    server: Stream,
}

/// A _connected_ bidirectional proxy connection between client and server.
pub(crate) struct Connection {
    client: Stream,
    server: Stream,
    status: ConnectionStatus,
    state: State,
}

/// The status of the connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ConnectionStatus {
    Connected,
    ClientClosed,
    ServerClosed,
    Closing,
}

/// A non-blocking [`mio`] [`TcpStream`] or [`UnixStream`].
pub(crate) enum Stream {
    Tcp(TcpStream),
    Unix(UnixStream),
}

pub(crate) enum State {
    #[cfg(target_os = "linux")]
    Splice(BidiSpliceState),
    Buffer(BidiBufferState),
}

// --- impl Connect --- //

// --- impl Stream --- //

impl Stream {
    /// Shuts down the read, write, or both halves of this connection.
    pub fn shutdown(&self, how: std::net::Shutdown) -> io::Result<()> {
        match self {
            Stream::Tcp(stream) => stream.shutdown(how),
            Stream::Unix(stream) => stream.shutdown(how),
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

impl Source for Stream {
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

/// Linux-only proxying implementation using `splice`.
#[cfg(target_os = "linux")]
pub(crate) mod splice {
    use mio::unix::pipe;

    pub struct BidiSpliceState {
        c2s: SpliceState,
        s2c: SpliceState,
    }

    pub struct SpliceState {
        input: pipe::Receiver,
        output: pipe::Sender,
        buffer_max_size: usize,
        buffer_size: usize,
    }
}

/// Generic socket proxying implementation using `read`/`write`.
pub(crate) mod generic {
    pub struct BidiBufferState {
        c2s: BufferState,
        s2c: BufferState,
    }

    pub struct BufferState {
        buf: Vec<u8>,
        pos: usize,
    }
}
