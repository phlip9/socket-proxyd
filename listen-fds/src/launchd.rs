//! A small interface over `launchd`'s [`launch_activate_socket`] API.
//!
//! [`launch_activate_socket`]: https://developer.apple.com/documentation/xpc/launch_activate_socket

#![allow(non_camel_case_types)]

use std::{
    ffi::{CString, c_char, c_int},
    io,
    os::fd::RawFd,
};

type size_t = usize;

unsafe extern "C" {
    fn launch_activate_socket(
        name: *const c_char,
        fds: *mut *mut c_int,
        cnt: *mut size_t,
    ) -> c_int;
}

pub fn activate_socket(name: &[u8]) -> io::Result<Fds> {
    let c_name = CString::new(name).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Socket name can't contain NUL bytes",
        )
    })?;
    let mut fds: *mut c_int = std::ptr::null_mut();
    let mut cnt: size_t = 0;

    let err =
        unsafe { launch_activate_socket(c_name.as_ptr(), &mut fds, &mut cnt) };
    if err != 0 {
        return Err(io::Error::from_raw_os_error(err));
    }

    Ok(Fds { fds, cnt })
}

pub struct Fds {
    fds: *mut c_int,
    cnt: size_t,
}

impl Fds {
    pub fn as_slice(&self) -> &[RawFd] {
        unsafe { std::slice::from_raw_parts(self.fds.cast_const(), self.cnt) }
    }
}

impl Drop for Fds {
    fn drop(&mut self) {
        if !self.fds.is_null() {
            unsafe { libc::free(self.fds as *mut libc::c_void) };
        }
    }
}
