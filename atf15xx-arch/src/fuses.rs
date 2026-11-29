//! The fuse array of one device (spec C1.1).

use crate::Family;

/// A fuse array; `bits[a]` is the value of JEDEC fuse `a` (`true` = 1, unprogrammed / not
/// connected), plus the JEDEC security field.
#[derive(Clone, PartialEq, Eq)]
pub struct Fuses {
    pub family: Family,
    pub bits: Vec<bool>,
    /// JEDEC `G1` (security fuse) requested. Not part of the fuse array.
    pub security: bool,
}

impl std::fmt::Debug for Fuses {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Fuses({}, {} bits)", self.family, self.bits.len())
    }
}

impl Fuses {
    /// All-zero array (the JEDEC `F0` default the vendor uses).
    pub fn new(family: Family) -> Fuses {
        Fuses { family, bits: vec![false; family.fuse_count()], security: false }
    }
    pub fn get(&self, a: usize) -> bool {
        self.bits[a]
    }
    pub fn set(&mut self, a: usize, v: bool) {
        self.bits[a] = v;
    }
    pub fn fill(&mut self, a: usize, n: usize, v: bool) {
        self.bits[a..a + n].iter_mut().for_each(|b| *b = v);
    }
    /// `n` fuses from `a` as `0`/`1` characters, fuse `a` first.
    pub fn range_str(&self, a: usize, n: usize) -> String {
        self.bits[a..a + n].iter().map(|&b| if b { '1' } else { '0' }).collect()
    }
    /// `n` (≤ 64) fuses from `a` as an integer, fuse `a` = bit 0.
    pub fn range_u64(&self, a: usize, n: usize) -> u64 {
        (0..n).filter(|&i| self.bits[a + i]).fold(0, |v, i| v | 1 << i)
    }
    /// Store the low `n` bits of `v` at `a`, bit 0 at fuse `a`.
    pub fn set_u64(&mut self, a: usize, n: usize, v: u64) {
        for i in 0..n {
            self.bits[a + i] = v >> i & 1 == 1;
        }
    }
    /// JEDEC fuse checksum (sum of 8-fuse bytes, fuse 0 = LSB).
    pub fn checksum(&self) -> u16 {
        let mut sum: u32 = 0;
        for chunk in self.bits.chunks(8) {
            let mut byte = 0u32;
            for (i, &b) in chunk.iter().enumerate() {
                if b {
                    byte |= 1 << i;
                }
            }
            sum += byte;
        }
        (sum & 0xffff) as u16
    }
}
