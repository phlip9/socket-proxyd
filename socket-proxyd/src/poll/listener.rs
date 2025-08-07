use std::os::fd::{AsRawFd, OwnedFd};
use std::task::Poll;
use std::{io, os::fd::AsFd};

use mio::event;
use mio::net::{TcpListener, UnixListener};
use socket2::{Domain, Socket, Type};

use crate::poll::stream::Stream;

/// A non-blocking [`mio`] [`TcpListener`] or [`UnixListener`]
#[cfg_attr(test, derive(Debug))]
pub enum Listener {
    Tcp(TcpListener),
    Unix(UnixListener),
}

impl Listener {
    pub fn try_from_fd(fd: OwnedFd) -> io::Result<Self> {
        let sock = Socket::from(fd);

        if sock.r#type()? != Type::STREAM {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected a stream listener socket",
            ));
        }

        // mio Sockets require non-blocking mode.
        sock.set_nonblocking(true)?;

        let addr = sock.local_addr()?;
        let dom = addr.domain();
        if dom == Domain::IPV4 || dom == Domain::IPV6 {
            Ok(Listener::Tcp(TcpListener::from_std(sock.into())))
        } else if dom == Domain::UNIX {
            Ok(Listener::Unix(UnixListener::from_std(sock.into())))
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unsupported listener socket kind",
            ))
        }
    }

    pub(crate) fn poll_accept(&mut self) -> Poll<io::Result<Stream>> {
        loop {
            let res = match self {
                Listener::Tcp(l) => l.accept().map(|(s, _)| Stream::Tcp(s)),
                Listener::Unix(l) => l.accept().map(|(s, _)| Stream::Unix(s)),
            };
            match res {
                Ok(stream) => return Poll::Ready(Ok(stream)),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    return Poll::Pending;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Poll::Ready(Err(e)),
            }
        }
    }
}

impl From<TcpListener> for Listener {
    fn from(listener: TcpListener) -> Self {
        Listener::Tcp(listener)
    }
}

impl From<UnixListener> for Listener {
    fn from(listener: UnixListener) -> Self {
        Listener::Unix(listener)
    }
}

impl AsFd for Listener {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        match self {
            Listener::Tcp(listener) => listener.as_fd(),
            Listener::Unix(listener) => listener.as_fd(),
        }
    }
}

impl AsRawFd for Listener {
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        match self {
            Listener::Tcp(listener) => listener.as_raw_fd(),
            Listener::Unix(listener) => listener.as_raw_fd(),
        }
    }
}

impl event::Source for Listener {
    fn register(
        &mut self,
        registry: &mio::Registry,
        token: mio::Token,
        interests: mio::Interest,
    ) -> io::Result<()> {
        match self {
            Listener::Tcp(listener) => {
                listener.register(registry, token, interests)
            }
            Listener::Unix(listener) => {
                listener.register(registry, token, interests)
            }
        }
    }

    fn reregister(
        &mut self,
        registry: &mio::Registry,
        token: mio::Token,
        interests: mio::Interest,
    ) -> io::Result<()> {
        match self {
            Listener::Tcp(listener) => {
                listener.reregister(registry, token, interests)
            }
            Listener::Unix(listener) => {
                listener.reregister(registry, token, interests)
            }
        }
    }

    fn deregister(&mut self, registry: &mio::Registry) -> io::Result<()> {
        match self {
            Listener::Tcp(listener) => listener.deregister(registry),
            Listener::Unix(listener) => listener.deregister(registry),
        }
    }
}
