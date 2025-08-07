//! Track `io_uring` operations

#![allow(dead_code)]

#[cfg(test)]
use std::fmt;
use std::mem::{align_of, size_of};

/// `io_uring` lets us associate 8 bytes of user data with each submission.
#[repr(C, align(8))]
#[derive(Copy, Clone)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct UserData {
    /// connection ID
    pub cid: u16,
    /// The io_uring syscall opcode
    pub opcode: u8,
    // Padding to ensure the size is 8 bytes
    _padding: [u8; 1],
    /// file descriptor
    pub fd: i32,
}

const _: [(); size_of::<UserData>()] = [(); size_of::<u64>()];
const _: [(); align_of::<UserData>()] = [(); align_of::<u64>()];

impl UserData {
    #[inline]
    pub fn new(cid: u16, opcode: u8, fd: i32) -> Self {
        UserData {
            cid,
            opcode,
            _padding: [0; 1],
            fd,
        }
    }

    #[inline]
    pub fn from_u64(x: u64) -> Self {
        // SAFETY: size and alignment match u64. No uninit fields. All fields
        // are valid with any bit pattern.
        unsafe { std::mem::transmute(x) }
    }

    #[inline]
    pub fn to_u64(self) -> u64 {
        // SAFETY: size and alignment match u64. No uninit fields. All fields
        // are valid with any bit pattern.
        unsafe { std::mem::transmute(self) }
    }
}

#[cfg(test)]
impl fmt::Debug for UserData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UserData")
            .field("cid", &self.cid)
            .field("opcode", &self.opcode)
            .field("fd", &self.fd)
            .finish()
    }
}

// #[unsafe(no_mangle)]
// pub fn user_data_fd(x: UserData) -> u16 {
//     x.fd
// }
//
// #[unsafe(no_mangle)]
// pub fn user_data_fd2(x: u64) -> u16 {
//     UserData::from_u64(x).fd
// }
//
// #[unsafe(no_mangle)]
// pub fn user_data_opcode(x: UserData) -> u8 {
//     x.opcode
// }

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_user_data_u64_cast_roundtrip() {
        let user_data = UserData::new(1, 2, 3);
        let raw = user_data.to_u64();
        let back = UserData::from_u64(raw);
        assert_eq!(user_data, back);
    }
}
