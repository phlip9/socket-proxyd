#![allow(unused)]

use std::{
    io, mem, ptr, slice,
    sync::atomic::{AtomicU16, AtomicUsize, Ordering},
};

use io_uring::types::BufRingEntry;

use crate::bitset::BitSet;

pub struct IouBufRing {
    /// The allocated memory for the buf_ring, containing entries which point to
    /// individual buffers in the buffer group.
    addr: *mut libc::c_void,
    /// Block of memory backing all buffers in the buf_ring.
    bufs_mem: *mut u8,
    /// The buf_ring capacity in number of buffers.
    nentries: u16,
    /// `nentries - 1`
    ring_mask: u16,
    /// The buffer group id.
    bgid: u16,
    /// Local view of `shared_tail`.
    local_tail: u16,
    /// The capacity of each buffer, in bytes.
    buf_capacity: u32,
    // /// Tracks which buffers are currently owned by kernel space.
    // kbufs_set: BitSet,
    /// Whether the buf_ring is currently registered with an io ring.
    is_registered: bool,
}

impl IouBufRing {
    /// Create a new empty buffer ring.
    ///
    /// ### Panics
    ///
    /// This will panic if `nentries` is zero or not a power-of-two.
    pub fn new(
        nentries: u16,
        bgid: u16,
        buf_capacity: u32,
    ) -> io::Result<Self> {
        assert!(nentries > 0, "nentries must be non-zero");
        assert!(nentries < 1 << 15, "nentries must be < 2^15 (32768)");
        assert!(
            nentries.is_power_of_two(),
            "nentries must be a power-of-two"
        );
        let ring_mask = nentries - 1;

        let pagesize = pagesize();
        assert!(
            (buf_capacity as usize).is_multiple_of(pagesize),
            "buf_capacity must be a multiple of the page size ({pagesize})"
        );

        // mmap space for the buf_ring entries list
        let addr = mmap_anonymous(
            mem::size_of::<BufRingEntry>() * (nentries as usize),
        )?;

        // mmap space for all the buffers
        let bufs_mem_len = (buf_capacity as usize) * (nentries as usize);
        let bufs_mem = match mmap_anonymous(bufs_mem_len) {
            Ok(bufs_mem) => bufs_mem as *mut u8,
            Err(err) => {
                buf_ring_munmap(addr, nentries)?;
                return Err(err);
            }
        };
        // let kbufs_set = BitSet::new();

        Ok(Self {
            addr,
            nentries,
            ring_mask,
            bgid,
            local_tail: 0,
            bufs_mem,
            buf_capacity,
            // kbufs_set,
            is_registered: false,
        })
    }

    pub fn register(
        &mut self,
        submitter: &mut io_uring::Submitter<'_>,
    ) -> io::Result<()> {
        assert!(!self.is_registered);

        // fill the buf_ring with all the buffers
        for bid in 0..self.nentries {
            unsafe {
                self.push_unchecked(bid);
            }
        }
        self.sync();

        // register the buf_ring with this io ring
        let () = unsafe {
            submitter.register_buf_ring(
                self.addr.addr() as u64,
                self.nentries,
                self.bgid,
            )?
        };
        self.is_registered = true;
        Ok(())
    }

    pub fn unregister(
        &mut self,
        submitter: &mut io_uring::Submitter<'_>,
    ) -> io::Result<()> {
        assert!(self.is_registered);
        let () = submitter.unregister_buf_ring(self.bgid)?;
        self.is_registered = false;
        Ok(())
    }

    unsafe fn push_unchecked(&mut self, bid: u16) {
        let old_tail = self.local_tail;
        self.local_tail = self.local_tail.wrapping_add(1);
        let ring_idx = old_tail & self.ring_mask;

        let entry =
            unsafe { &mut *(self.entries_ptr_mut().add(ring_idx as usize)) };
        let buf_ptr = unsafe { self.buf_ptr_mut(bid) };
        entry.set_addr(buf_ptr.addr() as u64);
        entry.set_len(self.buf_capacity);
        entry.set_bid(bid);
    }

    #[inline(always)]
    unsafe fn buf_slice_mut(&mut self, bid: u16) -> &mut [u8] {
        unsafe {
            let ptr = self.buf_ptr_mut(bid);
            slice::from_raw_parts_mut(ptr, self.buf_capacity as usize)
        }
    }

    #[inline(always)]
    unsafe fn buf_ptr_mut(&self, bid: u16) -> *mut u8 {
        unsafe {
            self.bufs_mem
                .byte_add((self.buf_capacity as usize) * (bid as usize))
        }
    }

    /// Sync the `push`'d buffers so the kernel can see them
    #[inline(always)]
    pub fn sync(&mut self) {
        self.shared_tail().store(self.local_tail, Ordering::Release)
    }

    #[inline(always)]
    pub fn bgid(&self) -> u16 {
        self.bgid
    }

    #[inline(always)]
    fn entries_ptr_mut(&mut self) -> *mut BufRingEntry {
        self.addr as *mut BufRingEntry
    }

    /// The ring tail shared with the kernel.
    #[inline(always)]
    fn shared_tail(&self) -> &AtomicU16 {
        unsafe {
            let tail = BufRingEntry::tail(self.addr as *const BufRingEntry);
            &*(tail as *const AtomicU16)
        }
    }
}

impl Drop for IouBufRing {
    fn drop(&mut self) {
        assert!(
            !self.is_registered,
            "You must `unregister` the IouBufRing to before dropping it"
        );

        buf_ring_munmap(self.addr, self.nentries)
            .expect("Failed to munmap IouBufRing");

        let bufs_mem_len =
            (self.buf_capacity as usize) * (self.nentries as usize);
        munmap(self.bufs_mem as _, bufs_mem_len)
            .expect("Failed to munmap buffers");
    }
}

fn pagesize() -> usize {
    static PAGESIZE: AtomicUsize = AtomicUsize::new(0);

    match PAGESIZE.load(Ordering::Relaxed) {
        #[cold]
        0 => {
            let rv = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
            let pagesize = usize::try_from(rv)
                .map_err(|_| io::Error::last_os_error())
                .expect("Failed to query sysconf(_SC_PAGESIZE)");
            PAGESIZE.store(pagesize, Ordering::Relaxed);
            pagesize
        }
        pagesize => pagesize,
    }
}

fn mmap_anonymous(len: usize) -> io::Result<*mut libc::c_void> {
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
            addr => Ok(addr),
        }
    }
}

fn buf_ring_munmap(addr: *mut libc::c_void, nentries: u16) -> io::Result<()> {
    let len = mem::size_of::<BufRingEntry>() * (nentries as usize);
    munmap(addr, len)
}

fn munmap(addr: *mut libc::c_void, len: usize) -> io::Result<()> {
    let rv = unsafe { libc::munmap(addr, len) };
    if rv == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct Guard<F: Fn()> {
    cb: F,
}

impl<F: Fn()> Guard<F> {
    fn new(cb: F) -> Self {
        Self { cb }
    }
}

impl<F: Fn()> Drop for Guard<F> {
    fn drop(&mut self) {
        (self.cb)()
    }
}

#[cfg(test)]
mod test {
    use io_uring::{IoUring, cqueue, squeue};

    use super::*;

    #[test]
    fn test_buf_ring_setup_teardown() {
        let mut ring: IoUring<squeue::Entry, cqueue::Entry> =
            IoUring::builder()
                .setup_defer_taskrun()
                .setup_single_issuer()
                .build(8)
                .unwrap();
        let (mut submitter, mut sq, mut cq) = ring.split();

        let nentries = 8;
        let bgid = 0;
        let buf_capacity = u32::try_from(pagesize()).unwrap();
        let mut buf_ring =
            IouBufRing::new(nentries, bgid, buf_capacity).unwrap();
        buf_ring.register(&mut submitter).unwrap();
        buf_ring.unregister(&mut submitter).unwrap();
    }
}
