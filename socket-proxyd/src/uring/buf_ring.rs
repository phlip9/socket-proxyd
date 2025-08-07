use std::{io, mem, ptr, sync::atomic::AtomicU16};

use io_uring::types::BufRingEntry;

pub struct IouBufRing {
    /// The allocated memory for the buf_ring, containing 16B entries which
    /// point to individual buffers in the buffer group.
    buf_ring: Mmap,
    buf_ring_capacity: u16,
    buf_grp_id: u16,
}

impl IouBufRing {
    /// Create a new empty buffer ring.
    ///
    /// ### Panics
    ///
    /// This will panic if `buf_ring_capacity` is zero or not a power-of-two.
    pub fn new(
        io_ring: &mut io_uring::Submitter<'_>,
        buf_ring_capacity: u16,
        buf_grp_id: u16,
    ) -> io::Result<Self> {
        assert!(buf_ring_capacity > 0, "buf_ring_capacity must be non-zero");
        assert!(
            buf_ring_capacity <= 1 << 15,
            "buf_ring_capacity must be <= 2^15 (32768)"
        );
        assert!(
            buf_ring_capacity.is_power_of_two(),
            "buf_ring_capacity must be a power of two"
        );

        let ring_len =
            mem::size_of::<BufRingEntry>() * (buf_ring_capacity as usize);
        let ring = Mmap::new(ring_len)?;

        unsafe {
            io_ring.register_buf_ring(
                ring.addr.addr() as u64,
                buf_ring_capacity,
                buf_grp_id,
            )?
        };

        Ok(Self {
            buf_ring: ring,
            buf_ring_capacity,
            buf_grp_id,
        })
    }

    #[inline(always)]
    pub fn bgid(&self) -> u16 {
        self.buf_grp_id
    }

    #[inline(always)]
    fn ring_mask(&self) -> u16 {
        self.buf_ring_capacity - 1
    }

    /// The ring tail shared with the kernel.
    #[inline(always)]
    fn shared_tail(&self) -> *const AtomicU16 {
        let tail = unsafe {
            BufRingEntry::tail(self.buf_ring.addr as *const BufRingEntry)
        };
        tail as *const AtomicU16
    }
}

struct Mmap {
    addr: *mut libc::c_void,
    len: usize,
}

impl Mmap {
    fn new(len: usize) -> io::Result<Self> {
        unsafe {
            match libc::mmap(
                ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_ANONYMOUS | libc::MAP_PRIVATE,
                -1,
                0,
            ) {
                libc::MAP_FAILED => Err(io::Error::last_os_error()),
                addr => {
                    // here, `mmap` will never return null
                    Ok(Mmap { addr, len })
                }
            }
        }
    }
}

impl Drop for Mmap {
    fn drop(&mut self) {
        let rv = unsafe { libc::munmap(self.addr, self.len) };
        if rv == -1 {
            panic!("Failed to munmap: {}", io::Error::last_os_error());
        }
    }
}

#[cfg(test)]
mod test {
    use io_uring::{IoUring, cqueue, squeue};

    use super::*;

    #[test]
    fn test_buf_ring_setup() {
        let mut ring: IoUring<squeue::Entry, cqueue::Entry> =
            IoUring::builder()
                .setup_defer_taskrun()
                .setup_single_issuer()
                .build(8)
                .unwrap();
        let (submitter, mut sq, mut cq) = ring.split();

        // submitter.register_buf_ring(ring_addr, ring_entries, bgid)
    }
}
