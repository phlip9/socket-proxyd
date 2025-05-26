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
use std::os::fd::OwnedFd;

mod internal;
#[cfg(target_os = "macos")]
mod launchd;
mod non_negative;

use crate::internal::{ActivationProtocol, Envs, RawFdIterInner};
use crate::non_negative::NonNegativeCInt;

/// A collection of file descriptors passed to the process.
#[cfg_attr(test, derive(Debug))]
pub struct ListenFds {
    fd_count: NonNegativeCInt,
    fd_offset: Option<NonNegativeCInt>,
    fd_names: Option<Box<[u8]>>,
    protocol: ActivationProtocol,
}

/// A file descriptor passed to the process.
#[cfg_attr(test, derive(Debug))]
pub struct ListenFd<'a> {
    pub fd: OwnedFd,
    pub name: Option<&'a [u8]>,
}

/// An iterator over [`io::Result<ListenFd>`]s.
pub struct FdIter<'a>(RawFdIterInner<'a>);

// --- impl ListenFds --- //

impl ListenFds {
    /// Build a [`ListenFds`] from the current environment variables.
    pub fn from_env() -> io::Result<Self> {
        Envs::from_env().and_then(Self::with_envs)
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

    /// Returns an iterator over any [`ListenFd`]s passed to this process.
    ///
    /// All returned file descriptors will be valid and set to close-on-exec.
    pub fn fd_iter(&self) -> FdIter<'_> {
        match self.protocol {
            ActivationProtocol::Systemdish => {
                FdIter(RawFdIterInner::Systemdish(self.systemd_raw_fd_iter()))
            }
            #[cfg(target_os = "macos")]
            ActivationProtocol::Launchd => {
                FdIter(RawFdIterInner::Launchd(self.launchd_raw_fd_iter()))
            }
        }
    }
}

// --- impl FdIter --- //

impl<'a> Iterator for FdIter<'a> {
    type Item = io::Result<ListenFd<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        let next = match &mut self.0 {
            RawFdIterInner::Systemdish(iter) => iter.next().map(Ok),
            #[cfg(target_os = "macos")]
            RawFdIterInner::Launchd(iter) => iter.next(),
        };

        // Validate and convert RawFd to OwnedFd (also sets close-on-exec)
        match next {
            Some(Ok(listen_raw_fd)) => match listen_raw_fd.try_into_owned() {
                Ok(listen_fd) => Some(Ok(listen_fd)),
                Err(err) => Some(Err(err)),
            },
            Some(Err(err)) => Some(Err(err)),
            None => None,
        }
    }
}
