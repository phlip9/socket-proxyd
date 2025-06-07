/// A dense 2-level bitset that can track up to 4096 bits.
///
/// ```
/// Layer 1: 0--- ---- .. ----  1--- ---- .. ----
/// Layer 0: 1110 1010 .. 0001  1111 1111 .. 1111
/// ```
pub(crate) struct BitSet {
    /// Total number of bits allocated in the bitset.
    len: usize,
    /// Layer 1: 64 bits, each bit represents a chunk of 64 bits in Layer 0.
    /// If a bit is set, it means the corresponding chunk in Layer 0 is full
    /// (i.e., all bits are set).
    l1: u64,
    /// Layer 0: representing the actual bits.
    l0: [u64; 64],
}

impl BitSet {
    pub const SIZE: u32 = 4096; // 64 chunks * 64 bits per chunk

    pub const fn new() -> Self {
        BitSet {
            len: 0,
            l1: 0,
            l0: [0; 64],
        }
    }

    #[cfg(test)]
    const fn full() -> Self {
        BitSet {
            len: Self::SIZE as usize,
            l1: u64::MAX,
            l0: [u64::MAX; 64],
        }
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub const fn is_full(&self) -> bool {
        self.len == Self::SIZE as usize
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    #[cfg(test)]
    fn assert_invariants(&self) {
        let l0_count = self.l0.iter().map(|&chunk| chunk.count_ones()).sum::<u32>();
        debug_assert_eq!(l0_count as usize, self.len);

        if self.is_empty() {
            debug_assert_eq!(self.l1, 0);
            debug_assert_eq!(self.l0, [0; 64]);
        } else if self.is_full() {
            debug_assert_eq!(self.l1, u64::MAX);
            debug_assert_eq!(self.l0, [u64::MAX; 64]);
        } else {
            debug_assert_ne!(self.l1, u64::MAX);
        }
    }

    /// Returns `true` if the bit at `idx` is allocated, `false` otherwise.
    pub const fn is_alloced(&self, idx: u32) -> bool {
        debug_assert!(idx < Self::SIZE, "Index out of bounds");

        let chunk_idx = (idx >> 6) & 0b0011_1111;
        let bit_idx = idx & 0b0011_1111;

        (self.l0[chunk_idx as usize] & (1 << bit_idx)) != 0
    }

    /// "Allocates" a free bit in the bitset.
    pub fn alloc(&mut self) -> Option<u32> {
        // Find the first chunk with a free bit
        let free_chunk_idx = self.l1.trailing_ones();
        if free_chunk_idx >= 64 {
            // No free chunk available
            return None;
        }
        let chunk = &mut self.l0[free_chunk_idx as usize];
        debug_assert_ne!(*chunk, u64::MAX, "Chunk should not be full");

        // Find and set the first free bit in the chunk
        let free_bit_idx = chunk.trailing_ones();
        *chunk |= 1 << free_bit_idx;
        if *chunk == u64::MAX {
            // If the chunk is now full, set the corresponding bit in Layer 1
            self.l1 |= 1 << free_chunk_idx;
        }
        self.len += 1;

        // Calculate the global index of the inserted bit
        let global_index = (free_chunk_idx << 6) + free_bit_idx;
        Some(global_index)
    }

    /// Try to free a previously allocated bit in the bitset, returning `true`
    /// if successful, or `false` if the bit was not allocated.
    pub fn free(&mut self, idx: u32) -> bool {
        debug_assert!(idx < Self::SIZE, "Index out of bounds");

        let chunk_idx = (idx >> 6) & 0b0011_1111;
        let bit_idx = idx & 0b0011_1111;

        let chunk = &mut self.l0[chunk_idx as usize];
        if (*chunk & (1 << bit_idx)) == 0 {
            false
        } else {
            *chunk &= !(1 << bit_idx);
            self.l1 &= !(1 << chunk_idx);
            self.len -= 1;
            true
        }
    }

    pub fn drain(&mut self, mut cb: impl FnMut(u32)) {
        for chunk_idx in 0_u32..64 {
            let chunk = &mut self.l0[chunk_idx as usize];
            while *chunk != 0 {
                let bit = chunk.stable_isolate_least_significant_one();
                let bit_idx = bit.trailing_zeros();
                let idx = (chunk_idx << 6) + bit_idx;
                cb(idx);
                *chunk ^= bit;
            }
        }
        self.l1 = 0;
        self.len = 0;
    }
}

trait U64Ext {
    /// Isolate the least significant one bit on stable Rust
    fn stable_isolate_least_significant_one(&self) -> u64;
}

impl U64Ext for u64 {
    fn stable_isolate_least_significant_one(&self) -> u64 {
        *self & self.wrapping_neg()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    use std::collections::BTreeSet;

    use rand::{Rng, SeedableRng, rngs::SmallRng};

    struct Model(BTreeSet<u32>);

    impl Model {
        fn new() -> Self {
            Model(BTreeSet::new())
        }

        fn full() -> Self {
            Model((0..4096).collect())
        }

        fn alloc(&mut self) -> Option<u32> {
            for idx in 0..4096 {
                if !self.0.contains(&idx) {
                    self.0.insert(idx);
                    return Some(idx);
                }
            }
            None
        }

        fn free(&mut self, idx: u32) -> bool {
            assert!(idx < 4096);
            self.0.remove(&idx)
        }

        fn is_empty(&self) -> bool {
            self.0.is_empty()
        }

        fn is_full(&self) -> bool {
            self.0.len() == 4096
        }

        fn len(&self) -> usize {
            self.0.len()
        }
    }

    enum Op {
        Alloc,
        FreeRand(u32),
        FreeAlloced,
    }

    impl Op {
        fn random(rng: &mut impl Rng) -> Self {
            match rng.random_range(0..=2) {
                0 => Op::Alloc,
                1 => Op::FreeRand(rng.random_range(0..4096)),
                _ => Op::FreeAlloced,
            }
        }
    }

    #[test]
    fn fuzz_empty() {
        let mut rng = SmallRng::seed_from_u64(202506061315);
        do_fuzz(&mut rng, &mut BitSet::new(), &mut Model::new());
    }

    #[test]
    fn fuzz_full() {
        let mut rng = SmallRng::seed_from_u64(202506061316);
        do_fuzz(&mut rng, &mut BitSet::full(), &mut Model::full());
    }

    #[test]
    fn fuzz_half_full() {
        let mut rng = SmallRng::seed_from_u64(202506061317);
        let mut bitset = BitSet::new();
        let mut model = Model::new();
        for _ in 0..2048 {
            let idx1 = bitset.alloc().unwrap();
            let idx2 = model.alloc().unwrap();
            assert_eq!(idx1, idx2, "Allocated indices do not match");
        }
        do_fuzz(&mut rng, &mut bitset, &mut model);
    }

    #[test]
    fn fuzz_sparse_p50() {
        let mut rng = SmallRng::seed_from_u64(202506061318);
        let mut bitset = BitSet::full();
        let mut model = Model::full();
        for idx in 0..4096 {
            if rng.random_bool(0.5) {
                bitset.free(idx);
                model.free(idx);
            }
        }
        do_fuzz(&mut rng, &mut bitset, &mut model);
    }

    fn do_fuzz(rng: &mut impl Rng, bitset: &mut BitSet, model: &mut Model) {
        for idx in 0..5 {
            let op = Op::random(rng);
            match op {
                Op::Alloc => {
                    let idx1 = bitset.alloc();
                    let idx2 = model.alloc();
                    assert_eq!(idx1, idx2, "Allocated indices do not match");
                }
                Op::FreeRand(idx) => {
                    if !model.free(idx) {
                        continue;
                    }
                    bitset.free(idx);
                }
                Op::FreeAlloced => {
                    if !model.is_empty() {
                        let n = rng.random_range(0..model.len());
                        let idx = *model.0.iter().nth(n).unwrap();
                        debug_assert!(model.free(idx));
                        bitset.free(idx);
                    }
                }
            }
            bitset.assert_invariants();
        }
    }
}
