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

#[cfg(target_os = "macos")]
mod launchd;
mod non_negative;

use crate::non_negative::NonNegativeCInt;

const LISTEN_FDS_START: NonNegativeCInt = NonNegativeCInt::new_const(3);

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

/// The collected environment variables used by [`ListenFds`].
struct Envs {
    /// `$LISTEN_FDS`
    fd_count: Option<NonNegativeCInt>,
    /// `$LISTEN_FDS_FIRST_FD`
    fd_offset: Option<NonNegativeCInt>,
    /// `$LISTEN_FDNAMES`
    fd_names: Option<Box<[u8]>>,
    /// `$LISTEN_PID`
    listen_pid: Option<u32>,
    /// The backend used to retrieve the file descriptors
    protocol: ActivationProtocol,
}

/// The "protocol" used to activate a socket.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
enum ActivationProtocol {
    /// Sockets are passed via `systemd`-ish environment variables like
    /// `$LISTEN_FDS` or `$LISTEN_FDNAMES`, which tell us explicitly how many
    /// sockets there are and which file descriptors they're at.
    Systemdish,
    /// `launchd` on macOS requires us to call `launch_activate_socket` _by name_
    /// to get the actual file descriptors.
    #[cfg(target_os = "macos")]
    Launchd,
}

// --- impl ListenFds --- //

impl ListenFds {
    pub fn from_env() -> io::Result<Self> {
        Self::with_envs(Envs::from_env())
    }

    fn with_envs(envs: Envs) -> io::Result<Self> {
        // Check if these PIDs are actually for us
        if let Some(listen_pid) = envs.listen_pid {
            if listen_pid != std::process::id() {
                return Ok(Self::empty());
            }
        }

        let fd_offset = envs.fd_offset;
        let protocol = envs.protocol;
        match (envs.fd_count, envs.fd_names) {
            // If only LISTEN_FDS is set, we can use it directly
            (Some(fd_count), None) => Ok(Self {
                fd_count,
                fd_offset,
                fd_names: None,
                protocol,
            }),
            // If only LISTEN_FDNAMES is set, we need to count the file descriptors
            (None, Some(fd_names)) => Ok(Self {
                fd_count: count_fd_names(&fd_names)?,
                fd_offset,
                fd_names: Some(fd_names),
                protocol,
            }),
            // If both LISTEN_FDS and LISTEN_FDNAMES are set, check that they agree
            (Some(fd_count), Some(fd_names)) => {
                let num_fd_names = count_fd_names(&fd_names)?;
                if num_fd_names != fd_count {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "LISTEN_FDS and LISTEN_FDNAMES do not match",
                    ));
                }
                Ok(Self {
                    fd_count,
                    fd_offset,
                    fd_names: Some(fd_names),
                    protocol,
                })
            }
            // Do nothing if LISTEN_FDS or LISTEN_FDNAMES are not set
            (None, None) => Ok(Self::empty()),
        }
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

    fn systemd_raw_fd_iter(&self) -> SystemdishRawFdIter<'_> {
        let fd_offset = self.fd_offset.unwrap_or(LISTEN_FDS_START);
        let fd_names = self.fd_names.as_deref();
        SystemdishRawFdIter {
            fd_idx: NonNegativeCInt::ZERO,
            fd_count: self.fd_count,
            fd_offset,
            fd_names,
        }
    }

    #[cfg(target_os = "macos")]
    fn launchd_raw_fd_iter(&self) -> vec::IntoIter<io::Result<ListenRawFd<'_>>> {
        use crate::launchd;
        let mut fds = Vec::with_capacity(self.fd_count.to_usize());
        let fd_names = self.fd_names.as_deref().unwrap_or(&[]);
        for fd_name in fd_names.split(|&b| b == b':') {
            match launchd::activate_socket(fd_name) {
                Ok(launchd_fds) => {
                    for &fd in launchd_fds.as_slice() {
                        result.push(Ok(ListenRawFd {
                            fd,
                            name: Some(fd_name),
                        }));
                    }
                }
                Err(err) => result.push(Err(err)),
            }
        }
        fds.into_iter()
    }

    fn empty() -> Self {
        Self {
            fd_count: NonNegativeCInt::ZERO,
            fd_offset: None,
            fd_names: None,
            protocol: ActivationProtocol::Systemdish,
        }
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.fd_count == NonNegativeCInt::ZERO && self.fd_names.is_none()
    }
}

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

/// An iterator over [`io::Result<ListenRawFd>`]s.
pub struct RawFdIter<'a>(RawFdIterInner<'a>);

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

enum RawFdIterInner<'a> {
    Systemdish(SystemdishRawFdIter<'a>),
    #[cfg(target_os = "macos")]
    Launchd(vec::IntoIter<io::Result<ListenRawFd<'a>>>),
}

struct SystemdishRawFdIter<'a> {
    fd_idx: NonNegativeCInt,
    fd_count: NonNegativeCInt,
    fd_offset: NonNegativeCInt,
    fd_names: Option<&'a [u8]>,
}

impl<'a> Iterator for SystemdishRawFdIter<'a> {
    type Item = ListenRawFd<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.fd_idx >= self.fd_count {
            return None;
        }

        let fd_offset = self.fd_offset.to_c_int();
        let fd_idx = self.fd_idx.to_c_int();
        let fd: RawFd = fd_offset + fd_idx;

        let name: Option<&[u8]> = if let Some(fd_names) = &mut self.fd_names {
            let idx = fd_names
                .iter()
                .position(|&b| b == b':')
                .unwrap_or(fd_names.len());
            let (name, rest) = fd_names.split_at(idx);
            *fd_names = if !rest.is_empty() {
                &rest[1..] // Skip the colon
            } else {
                &[]
            };
            Some(name)
        } else {
            None
        };

        self.fd_idx.inc();

        Some(ListenRawFd { fd, name })
    }
}

// --- impl Envs --- //

impl Envs {
    fn from_env() -> Self {
        let fd_count = env::var("LISTEN_FDS")
            .ok()
            .as_deref()
            .and_then(NonNegativeCInt::parse);
        let fd_names =
            env::var_os("LISTEN_FDNAMES").map(|s| s.into_encoded_bytes().into_boxed_slice());

        if fd_count.is_none() && fd_names.is_none() {
            return Envs::empty();
        }

        let fd_offset = env::var("LISTEN_FDS_FIRST_FD")
            .ok()
            .as_deref()
            .and_then(NonNegativeCInt::parse);
        let listen_pid = env::var("LISTEN_PID").ok().and_then(|s| s.parse().ok());

        let protocol = ActivationProtocol::from_env();

        Self {
            fd_count,
            fd_offset,
            fd_names,
            listen_pid,
            protocol,
        }
    }

    fn empty() -> Self {
        Envs {
            fd_count: None,
            fd_offset: None,
            fd_names: None,
            listen_pid: None,
            protocol: ActivationProtocol::Systemdish,
        }
    }
}

// --- impl ActivationProtocol --- //

impl ActivationProtocol {
    #[cfg(not(target_os = "macos"))]
    fn from_env() -> Self {
        Self::Systemdish
    }

    #[cfg(target_os = "macos")]
    fn from_env() -> Self {
        if env::var_os("LAUNCHED_BY_LAUNCHD").is_some() {
            Self::Launchd
        } else {
            Self::Systemdish
        }
    }
}

/// Count the number of file descriptors in `LISTEN_FDNAMES`.
#[inline(never)]
fn count_fd_names(fd_names: &[u8]) -> io::Result<NonNegativeCInt> {
    let count = fd_names.iter().filter(|&&b| b == b':').count() + 1;
    NonNegativeCInt::try_from_usize(count).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "LISTEN_FDNAMES contains too many file descriptors",
        )
    })
}

trait RawFdExt {
    /// Mark a file descriptor as close-on-exec.
    fn set_cloexec(self) -> io::Result<()>;
}

impl RawFdExt for RawFd {
    fn set_cloexec(self) -> io::Result<()> {
        let fd = self;
        let rv = unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        if rv >= 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_listen_fds_with_env() {
        // Handle empty env
        let fds = ListenFds::with_envs(Envs::empty()).unwrap();
        assert_eq!(fds.fd_count, NonNegativeCInt::ZERO);
        assert_eq!(fds.fd_offset, None);
        assert_eq!(fds.fd_names, None);

        // Handle all envs set
        let fds = ListenFds::with_envs(Envs {
            fd_count: Some(NonNegativeCInt::new_const(2)),
            fd_offset: Some(NonNegativeCInt::new_const(10)),
            fd_names: Some(b"fd1:fd2".as_slice().into()),
            listen_pid: Some(std::process::id()),
            protocol: ActivationProtocol::Systemdish,
        })
        .unwrap();
        assert_eq!(fds.fd_count, NonNegativeCInt::new_const(2));
        assert_eq!(fds.fd_offset, Some(NonNegativeCInt::new_const(10)));
        assert_eq!(fds.fd_names, Some(b"fd1:fd2".as_slice().into()));

        // Ignore if LISTEN_PID is not our PID
        assert!(
            ListenFds::with_envs(Envs {
                fd_count: Some(NonNegativeCInt::new_const(2)),
                fd_offset: None,
                fd_names: None,
                listen_pid: Some(0), // not our PID
                protocol: ActivationProtocol::Systemdish,
            })
            .unwrap()
            .is_empty()
        );

        // Handle LISTEN_FDS and LISTEN_FDNAMES mismatch
        ListenFds::with_envs(Envs {
            fd_count: Some(NonNegativeCInt::new_const(2)),
            fd_offset: None,
            fd_names: Some(b"fd1:fd2:fd3".as_slice().into()), // 3 names, but 2 fds
            listen_pid: None,
            protocol: ActivationProtocol::Systemdish,
        })
        .unwrap_err();
    }

    #[test]
    fn test_listen_fds_systemdish_raw_fd_iter() {
        #[track_caller]
        fn assert_fds(fds: ListenFds, expected: Vec<ListenRawFd>) {
            let actual_raw_fds = fds.systemd_raw_fd_iter().collect::<Vec<_>>();
            assert_eq!(actual_raw_fds, expected);
        }

        let fds = ListenFds::empty();
        assert_eq!(fds.protocol, ActivationProtocol::Systemdish);
        assert_fds(fds, vec![]);

        assert_fds(
            ListenFds {
                fd_count: NonNegativeCInt::new_const(2),
                fd_offset: None,
                fd_names: None,
                protocol: ActivationProtocol::Systemdish,
            },
            vec![
                ListenRawFd { fd: 3, name: None },
                ListenRawFd { fd: 4, name: None },
            ],
        );

        assert_fds(
            ListenFds {
                fd_count: NonNegativeCInt::new_const(2),
                fd_offset: Some(NonNegativeCInt::new_const(10)),
                fd_names: Some(b"fd1:fd2".as_slice().into()),
                protocol: ActivationProtocol::Systemdish,
            },
            vec![
                ListenRawFd {
                    fd: 10,
                    name: Some(b"fd1"),
                },
                ListenRawFd {
                    fd: 11,
                    name: Some(b"fd2"),
                },
            ],
        );
    }
}
