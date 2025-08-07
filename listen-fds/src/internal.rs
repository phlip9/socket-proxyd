//! Internal implementation for `ListenFds`

use crate::non_negative::NonNegativeCInt;
use crate::{ListenFd, ListenFds};
use std::env;
use std::io;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::str::FromStr;

const LISTEN_FDS_START: NonNegativeCInt = NonNegativeCInt::new_const(3);

/// The collected environment variables used by [`ListenFds`].
pub(crate) struct Envs {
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
pub(crate) enum ActivationProtocol {
    /// Sockets are passed via `systemd`-ish environment variables like
    /// `$LISTEN_FDS` or `$LISTEN_FDNAMES`, which tell us explicitly how many
    /// sockets there are and which file descriptors they're at.
    Systemdish,
    /// `launchd` on macOS requires us to call `launch_activate_socket` _by name_
    /// to get the actual file descriptors.
    #[cfg(target_os = "macos")]
    Launchd,
}

/// A raw file descriptor with name, before validation and conversion to OwnedFd.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(crate) struct ListenRawFd<'a> {
    pub(crate) fd: RawFd,
    pub(crate) name: Option<&'a [u8]>,
}

pub(crate) enum RawFdIterInner<'a> {
    Systemdish(SystemdishRawFdIter<'a>),
    #[cfg(target_os = "macos")]
    Launchd(vec::IntoIter<io::Result<ListenRawFd<'a>>>),
}

pub(crate) struct SystemdishRawFdIter<'a> {
    fd_idx: NonNegativeCInt,
    fd_count: NonNegativeCInt,
    fd_offset: NonNegativeCInt,
    fd_names: Option<&'a [u8]>,
}

// --- impl ListenFds --- //

impl ListenFds {
    pub(crate) fn with_envs(envs: Envs) -> io::Result<Self> {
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

    pub(crate) fn systemd_raw_fd_iter(&self) -> SystemdishRawFdIter<'_> {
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
    pub(crate) fn launchd_raw_fd_iter(
        &self,
    ) -> vec::IntoIter<io::Result<ListenRawFd<'_>>> {
        use crate::launchd;
        let mut fds = Vec::with_capacity(self.fd_count.to_usize());
        let fd_names = self.fd_names.as_deref().unwrap_or(&[]);
        for fd_name in fd_names.split(|&b| b == b':') {
            match launchd::activate_socket(fd_name) {
                Ok(launchd_fds) => {
                    for &fd in launchd_fds.as_slice() {
                        fds.push(Ok(ListenRawFd {
                            fd,
                            name: Some(fd_name),
                        }));
                    }
                }
                Err(err) => fds.push(Err(err)),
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

// --- impl SystemdishRawFdIter --- //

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
    pub(crate) fn from_env() -> io::Result<Self> {
        let fd_count = env::var("LISTEN_FDS")
            .ok()
            .as_deref()
            .map(|s| {
                NonNegativeCInt::parse(s).ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "LISTEN_FDS must be a positive integer",
                    )
                })
            })
            .transpose()?;
        let fd_names = env::var_os("LISTEN_FDNAMES")
            .map(|s| s.into_encoded_bytes().into_boxed_slice());

        if fd_count.is_none() && fd_names.is_none() {
            return Ok(Envs::empty());
        }

        let fd_offset = env::var("LISTEN_FDS_FIRST_FD")
            .ok()
            .as_deref()
            .map(|s| {
                NonNegativeCInt::parse(s).ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "LISTEN_FDS_FIRST_FD must be a positive integer",
                    )
                })
            })
            .transpose()?;
        let listen_pid = env::var("LISTEN_PID")
            .ok()
            .as_deref()
            .map(|s| {
                u32::from_str(s).map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "LISTEN_PID must be a valid PID",
                    )
                })
            })
            .transpose()?;

        let protocol = ActivationProtocol::from_env();

        Ok(Self {
            fd_count,
            fd_offset,
            fd_names,
            listen_pid,
            protocol,
        })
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

// --- impl ListenRawFd --- //

impl<'a> ListenRawFd<'a> {
    /// Validate that the file descriptor is open and convert it to an OwnedFd.
    /// Also sets close-on-exec if not already set.
    pub(crate) fn try_into_owned(self) -> io::Result<ListenFd<'a>> {
        // Check if the file descriptor is valid and get current flags
        let flags = unsafe { libc::fcntl(self.fd, libc::F_GETFD) };
        if flags == -1 {
            return Err(io::Error::last_os_error());
        }

        // Set close-on-exec if not already set
        if (flags & libc::FD_CLOEXEC) == 0 {
            let rv = unsafe {
                libc::fcntl(self.fd, libc::F_SETFD, flags | libc::FD_CLOEXEC)
            };
            if rv == -1 {
                return Err(io::Error::last_os_error());
            }
        }

        // SAFETY: We've validated that the file descriptor is open and valid
        let owned_fd = unsafe { OwnedFd::from_raw_fd(self.fd) };

        Ok(ListenFd {
            fd: owned_fd,
            name: self.name,
        })
    }
}

// --- misc --- //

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
