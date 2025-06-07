use std::mem::{self, MaybeUninit};

use crate::bitset::BitSet;

pub(crate) const MAX_SIZE: usize = BitSet::SIZE as usize;

/// A fixed size, uniform slab allocator.
///
/// It can hold up to 4096 elements.
pub(crate) struct Slab<T> {
    alloced: BitSet,
    data: Box<[MaybeUninit<T>; MAX_SIZE]>,
}

// const _: [(); 536] = [(); mem::size_of::<Slab<Connection<State>>>()];

impl<T> Slab<T> {
    pub fn new() -> Self {
        Slab {
            alloced: BitSet::new(),
            data: Box::new([const { MaybeUninit::uninit() }; MAX_SIZE]),
        }
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.alloced.is_empty()
    }

    #[inline]
    pub const fn is_full(&self) -> bool {
        self.alloced.is_full()
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.alloced.len()
    }

    pub fn clear(&mut self) {
        if mem::needs_drop::<T>() {
            self.alloced.drain(|idx| {
                // SAFETY: the `drain` callback is called only for indices that are
                // allocated and initialized.
                unsafe {
                    self.data.get_unchecked_mut(idx as usize).assume_init_drop();
                }
            });
        } else {
            self.alloced.clear();
        }
    }

    pub fn get(&self, idx: u32) -> Option<&T> {
        if self.alloced.is_alloced(idx) {
            // SAFETY: is_alloced => idx is inbounds, allocated, and initialized.
            Some(unsafe { self.get_unchecked(idx) })
        } else {
            None
        }
    }

    unsafe fn get_unchecked(&self, idx: u32) -> &T {
        unsafe { self.data.get_unchecked(idx as usize).assume_init_ref() }
    }

    pub fn get_mut(&mut self, idx: u32) -> Option<&mut T> {
        if self.alloced.is_alloced(idx) {
            // SAFETY: is_alloced => idx is inbounds, allocated, and initialized.
            Some(unsafe { self.get_unchecked_mut(idx) })
        } else {
            None
        }
    }

    unsafe fn get_unchecked_mut(&mut self, idx: u32) -> &mut T {
        unsafe { self.data.get_unchecked_mut(idx as usize).assume_init_mut() }
    }

    pub fn insert(&mut self, value: T) -> Option<(u32, &mut T)> {
        match self.alloced.alloc() {
            Some(idx) => {
                // SAFETY: alloc => idx is inbounds.
                let value = unsafe { self.data.get_unchecked_mut(idx as usize).write(value) };
                Some((idx, value))
            }
            None => None,
        }
    }

    pub fn remove(&mut self, idx: u32) -> Option<T> {
        if self.alloced.free(idx) {
            // SAFETY: successful free => idx is inbounds, allocated, and
            // initialized.
            unsafe { Some(self.data.get_unchecked(idx as usize).assume_init_read()) }
        } else {
            None
        }
    }
}

impl<T> Drop for Slab<T> {
    fn drop(&mut self) {
        if mem::needs_drop::<T>() {
            self.alloced.drain(|idx| {
                // SAFETY: the `drain` callback is called only for indices that are
                // allocated and initialized.
                unsafe {
                    self.data[idx as usize].assume_init_drop();
                }
            });
        }
    }
}

// #[unsafe(no_mangle)]
// pub fn slab_new() -> Slab<u32> {
//     Slab::new()
// }
//
// #[unsafe(no_mangle)]
// pub fn slab_clear_copy(slab: &mut Slab<u32>) {
//     slab.clear();
// }
//
// #[unsafe(no_mangle)]
// pub fn slab_clear_boxed(slab: &mut Slab<Box<u32>>) {
//     slab.clear();
// }
//
// #[unsafe(no_mangle)]
// pub fn slab_is_full(slab: &Slab<u32>) -> bool {
//     slab.is_full()
// }
//
// #[unsafe(no_mangle)]
// pub fn slab_insert(slab: &mut Slab<u32>, value: u32) -> Option<(u32, &mut u32)> {
//     slab.insert(value)
// }
//
// #[unsafe(no_mangle)]
// pub fn slab_remove(slab: &mut Slab<u32>, idx: u32) -> Option<u32> {
//     slab.remove(idx)
// }
//
// #[unsafe(no_mangle)]
// pub fn slab_get_mut(slab: &mut Slab<u32>, idx: u32) -> Option<&mut u32> {
//     slab.get_mut(idx)
// }
//
// #[unsafe(no_mangle)]
// pub fn slab_drop(_slab: Slab<u32>) {}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn slab_alloc_free() {
        let mut slab = Slab::<u32>::new();
        assert!(slab.is_empty());
        assert!(!slab.is_full());

        let idx1 = slab.insert(42).unwrap().0;
        assert_eq!(slab.get(idx1), Some(&42));
        assert!(!slab.is_empty());
        assert!(!slab.is_full());

        let idx2 = slab.insert(84).unwrap().0;
        assert_eq!(slab.get(idx2), Some(&84));

        assert_eq!(slab.remove(idx1), Some(42));
        assert_eq!(slab.get(idx1), None);
        assert_eq!(slab.len(), 1);

        assert_eq!(slab.remove(idx2), Some(84));
        assert_eq!(slab.get(idx2), None);
        assert!(slab.is_empty());
    }

    #[test]
    fn slab_alloc() {
        let mut slab = Slab::<u32>::new();
        assert!(slab.is_empty());
        assert!(!slab.is_full());
        assert_eq!(slab.len(), 0);
        for idx in 0..MAX_SIZE as u32 {
            let value = idx * 100;
            let inserted_idx = slab.insert(value).unwrap().0;
            assert_eq!(inserted_idx, idx);
            assert_eq!(slab.get(inserted_idx), Some(&value));
            assert_eq!(slab.len(), (idx + 1) as usize);
        }

        for idx in 0..(MAX_SIZE / 2) as u32 {
            let idx = idx * 2;
            assert_eq!(slab.remove(idx), Some(idx * 100));
            assert_eq!(slab.get(idx), None);
        }

        assert_eq!(slab.len(), MAX_SIZE / 2);
        assert!(!slab.is_empty());
        assert!(!slab.is_full());
    }
}
