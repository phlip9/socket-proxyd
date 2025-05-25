//! `listen-fds` is a library for retrieving externally passed sockets and file
//! descriptors.
//!
//! It is designed to work with various socket activation protocols, such as
//! those used by:
//! 1. service managers like [`systemd`] on Linux or [`launchd`] on macOS
//! 2. socket passing utilities like [`systemfd`] on Linux or macOS
//!
//! ### Supported platforms:
//!
//! - Linux
//! - macOS
//!
//! ### Environment variables:
//!
//! | Name                  | [`systemd`] | [`systemfd`] | [`launchd`] | Description |
//! |-----------------------|-------------|--------------|-------------|-------------|
//! | `LISTEN_FDS`          | ✅ | ✅ | ❌ | Number of file descriptors passed to the process |
//! | `LISTEN_FDS_FIRST_FD` | ✅ | ✅ | ❌ | The first file descriptor passed to the process (default: 3) |
//! | `LISTEN_FDNAMES`      | ✅ | ✅ | ✅ | Colon-separated file descriptor names passed to the process |
//! | `LISTEN_PID`          | ✅ | ✅ | ✅ | The PID of the process intended to receive the file descriptors |
//! | `LAUNCHED_BY_LAUNCHD` | ❌ | ❌ | ✅ | Set by [`launchd`] for the services it manages |
//!
//! ### Caveats:
//!
//! [`launchd`] on macOS doesn't tell us which file descriptors were passed to
//! the process, so you will need to manually define the `LISTEN_FDNAMES`
//! environment variable yourself in your service's `.plist` configuration.
//!
//! All file descriptors returned by this library will also be set to
//! close-on-exec to prevent them from being inherited by child processes.
//!
//! [`systemd`]: https://systemd.io/
//! [`systemfd`]: https://github.com/mitsuhiko/systemfd
//! [`launchd`]: https://developer.apple.com/documentation/xpc

use std::env;
use std::io;
use std::os::fd::RawFd;

mod internal;
#[cfg(target_os = "macos")]
mod launchd;
mod non_negative;

use crate::internal::{ActivationProtocol, Envs, RawFdExt, RawFdIterInner};
use crate::non_negative::NonNegativeCInt;

/// A collection of file descriptors passed to the process.
#[cfg_attr(test, derive(Debug))]
pub struct ListenFds {
    fd_count: NonNegativeCInt,
    fd_offset: Option<NonNegativeCInt>,
    fd_names: Option<Box<[u8]>>,
    protocol: ActivationProtocol,
}

/// A raw file descriptor passed to the process.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub struct ListenRawFd<'a> {
    fd: RawFd,
    name: Option<&'a [u8]>,
}

/// An iterator over [`io::Result<ListenRawFd>`]s.
pub struct RawFdIter<'a>(RawFdIterInner<'a>);

// --- impl ListenFds --- //

impl ListenFds {
    /// Build a [`ListenFds`] from the current environment variables.
    pub fn from_env() -> io::Result<Self> {
        Self::with_envs(Envs::from_env())
    }

    /// Unset the `LISTEN_FD*` environment variables.
    ///
    /// ### SAFETY
    ///
    /// This function has the same safety implications as [`env::remove_var`].
    ///
    /// To keep it simple, this is unsafe to call if there are any other threads
    /// running in the same process. You should call this function early in
    /// `main` before spawning any threads.
    pub unsafe fn unset_envs() {
        unsafe {
            env::remove_var("LISTEN_FDS");
            env::remove_var("LISTEN_FDS_FIRST_FD");
            env::remove_var("LISTEN_FDNAMES");
        }
    }

    /// Returns an iterator over any [`ListenRawFd`]s passed to this process.
    ///
    /// All file descriptors will also be set to close-on-exec.
    pub fn raw_fd_iter(&self) -> RawFdIter<'_> {
        match self.protocol {
            ActivationProtocol::Systemdish => {
                RawFdIter(RawFdIterInner::Systemdish(self.systemd_raw_fd_iter()))
            }
            #[cfg(target_os = "macos")]
            ActivationProtocol::Launchd => {
                RawFdIter(RawFdIterInner::Launchd(self.launchd_raw_fd_iter()))
            }
        }
    }
}

// --- impl ListenRawFd --- //

impl ListenRawFd<'_> {
    /// Returns the file descriptor.
    #[inline]
    pub fn fd(&self) -> RawFd {
        self.fd
    }

    /// Returns the name of the file descriptor, if available.
    #[inline]
    pub fn name(&self) -> Option<&[u8]> {
        self.name
    }
}

// --- impl RawFdIter --- //

impl<'a> Iterator for RawFdIter<'a> {
    type Item = io::Result<ListenRawFd<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        let next = match &mut self.0 {
            RawFdIterInner::Systemdish(iter) => iter.next().map(Ok),
            #[cfg(target_os = "macos")]
            RawFdIterInner::Launchd(iter) => iter.next(),
        };

        // Set file descriptors to close-on-exec
        if let Some(Ok(listen_fd)) = next {
            match listen_fd.fd.set_cloexec() {
                Ok(()) => Some(Ok(listen_fd)),
                Err(err) => Some(Err(err)),
            }
        } else {
            next
        }
    }
}
