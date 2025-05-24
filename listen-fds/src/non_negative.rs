use std::os::raw::{c_int, c_uint};
use std::str::FromStr;

/// A non-negative [`c_int`] wrapper.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd)]
#[cfg_attr(test, derive(Debug))]
#[repr(transparent)]
pub struct NonNegativeCInt(c_int);

impl NonNegativeCInt {
    pub const ZERO: Self = Self::new_const(0);

    pub const fn new_const(value: c_int) -> Self {
        if value < 0 {
            panic!("NonNegativeCInt must not be negative");
        }
        Self(value)
    }

    pub fn to_c_int(self) -> c_int {
        self.0
    }

    pub fn try_from_usize(value: usize) -> Option<Self> {
        c_int::try_from(value).ok().map(Self)
    }

    pub fn try_from_c_uint(value: c_uint) -> Option<Self> {
        c_int::try_from(value).ok().map(Self)
    }

    pub fn parse(s: &str) -> Option<Self> {
        c_uint::from_str(s).ok().and_then(Self::try_from_c_uint)
    }

    pub fn inc(&mut self) {
        self.0 += 1;
    }
}
