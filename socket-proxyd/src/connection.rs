use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream as StdTcpStream};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream as StdUnixStream;
use std::task::Poll;

use mio::event::{self, Source as _};
use mio::net::{TcpStream, UnixStream};
use mio::{Interest, Registry, Token};

#[cfg(target_os = "linux")]
use splice::BidiSpliceState;

use crate::proxy::ResolvedDestination;
use crate::stream::Stream;
use generic::BidiBufferState;

const BUFFER_SIZE: usize = 256 << 10; // 256 KiB

/// A _connected_ bidirectional proxy connection between client and server.
pub(crate) struct Connection {
    pub client: Stream,
    pub server: Stream,
    pub status: ConnectionStatus,
    pub state: State,
}

/// The method used for proxying data between client and server sockets.
pub(crate) enum ProxyMethod {
    /// Use zero-copy splice for proxying.
    #[cfg(target_os = "linux")]
    Splice,
    /// Use buffered read/write for proxying.
    Buffer,
}

/// The status of the connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ConnectionStatus {
    Connected,
    ClientClosed,
    ServerClosed,
    Closing,
}

pub(crate) enum State {
    #[cfg(target_os = "linux")]
    Splice(BidiSpliceState),
    Buffer(BidiBufferState),
}

// --- impl Connection --- //

impl Connection {
    /// Create a new connected proxy connection.
    ///
    /// Both client and server streams must be connected and ready for I/O.
    pub(crate) fn new(method: ProxyMethod, client: Stream, server: Stream) -> Self {
        let state = match method {
            #[cfg(target_os = "linux")]
            ProxyMethod::Splice => {
                match splice::BidiSpliceState::new() {
                    Ok(splice_state) => State::Splice(splice_state),
                    // TODO(phlip9): cache platform unsupported splice
                    Err(_) => State::Buffer(generic::BidiBufferState::new()),
                }
            }
            ProxyMethod::Buffer => State::Buffer(generic::BidiBufferState::new()),
        };

        Self {
            client,
            server,
            status: ConnectionStatus::Connected,
            state,
        }
    }
}

// --- impl ProxyMethod --- //

impl ProxyMethod {
    fn platform_preferred() -> Self {
        #[cfg(target_os = "linux")]
        {
            ProxyMethod::Splice
        }
        #[cfg(not(target_os = "linux"))]
        {
            ProxyMethod::Buffer
        }
    }
}

/// Linux-only proxying implementation using `splice`.
#[cfg(target_os = "linux")]
pub(crate) mod splice {
    use mio::unix::pipe;
    use std::io;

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

    impl BidiSpliceState {
        pub fn new() -> io::Result<Self> {
            let (c2s_tx, c2s_rx) = pipe::new()?;
            let (s2c_tx, s2c_rx) = pipe::new()?;

            // TODO(phlip9): attempt to set pipe buffer sizes and get actual
            // buffer sizes

            Ok(Self {
                c2s: SpliceState {
                    input: c2s_rx,
                    output: c2s_tx,
                    buffer_max_size: super::BUFFER_SIZE,
                    buffer_size: 0,
                },
                s2c: SpliceState {
                    input: s2c_rx,
                    output: s2c_tx,
                    buffer_max_size: super::BUFFER_SIZE,
                    buffer_size: 0,
                },
            })
        }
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

    impl BidiBufferState {
        pub fn new() -> Self {
            Self {
                c2s: BufferState {
                    buf: Vec::with_capacity(super::BUFFER_SIZE),
                    pos: 0,
                },
                s2c: BufferState {
                    buf: Vec::with_capacity(super::BUFFER_SIZE),
                    pos: 0,
                },
            }
        }
    }
}
