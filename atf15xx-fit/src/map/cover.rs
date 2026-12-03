//! Covers as lists of cubes over a cut's leaves (spec F11.3): the form a PLA-style cell costs a
//! function in, and the one the mapper composes the functions of wide cuts in (a product term
//! may read every input of its block, so a cut can be far wider than a truth table).

/// A product of literals over at most 64 variables: variable `i` appears if bit `i` of `care`
/// is set, with the polarity of bit `i` of `val` (`val` is a subset of `care`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cube {
    pub care: u64,
    pub val: u64,
}

impl Cube {
    pub const ONE: Cube = Cube { care: 0, val: 0 };

    /// The product of two cubes, none if they contradict.
    pub fn and(self, o: Cube) -> Option<Cube> {
        ((self.val ^ o.val) & self.care & o.care == 0).then_some(Cube { care: self.care | o.care, val: self.val | o.val })
    }

    /// Every assignment of `self` is one of `o`.
    pub fn within(self, o: Cube) -> bool {
        o.care & !self.care == 0 && (self.val ^ o.val) & o.care == 0
    }

    pub fn literals(self) -> u32 {
        self.care.count_ones()
    }

    /// The cube with its variables renumbered: variable `i` becomes `map[i]`.
    pub fn remap(self, map: &[u8]) -> Cube {
        let mut out = Cube::ONE;
        let mut care = self.care;
        while care != 0 {
            let i = care.trailing_zeros() as usize;
            care &= care - 1;
            out.care |= 1 << map[i];
            out.val |= (self.val >> i & 1) << map[i];
        }
        out
    }
}

/// A sum of cubes. The empty cover is 0; a cover with [`Cube::ONE`] is 1.
pub type Cover = Vec<Cube>;

/// Drop cubes inside another cube, and merge pairs that differ in one variable's polarity only,
/// until neither applies. (Not a minimiser: what keeps a composed cover from growing by the
/// obvious.)
pub fn tidy(mut c: Cover) -> Cover {
    loop {
        c.sort();
        c.dedup();
        let mut merged = false;
        'pairs: for i in 0..c.len() {
            for j in i + 1..c.len() {
                let (a, b) = (c[i], c[j]);
                let d = a.val ^ b.val;
                if a.care == b.care && d.count_ones() == 1 {
                    c[i] = Cube { care: a.care & !d, val: a.val & !d };
                    c.swap_remove(j);
                    merged = true;
                    break 'pairs;
                }
            }
        }
        if merged {
            continue;
        }
        let keep: Vec<bool> = (0..c.len()).map(|i| !(0..c.len()).any(|j| j != i && c[i].within(c[j]))).collect();
        let mut k = 0;
        c.retain(|_| {
            k += 1;
            keep[k - 1]
        });
        return c;
    }
}

/// `a + b`.
pub fn or(a: &[Cube], b: &[Cube]) -> Cover {
    tidy(a.iter().chain(b).copied().collect())
}

/// `a · b`, or none once it has more than `cap` cubes.
pub fn and(a: &[Cube], b: &[Cube], cap: usize) -> Option<Cover> {
    let mut out: Cover = Vec::with_capacity(a.len() * b.len());
    for &x in a {
        for &y in b {
            if let Some(p) = x.and(y) {
                out.push(p);
            }
        }
        if out.len() > 8 * cap.max(8) {
            out = tidy(out);
            if out.len() > cap {
                return None;
            }
        }
    }
    let out = tidy(out);
    (out.len() <= cap).then_some(out)
}

/// The complement of a cover, or none once it has more than `cap` cubes (or the recursion has
/// spent `budget` steps): Shannon expansion by the variable most cubes read, with the cases of
/// no cube, a universal cube and one cube (De Morgan) as its ends.
pub fn complement(c: &[Cube], cap: usize) -> Option<Cover> {
    let mut budget = 4096usize;
    let out = complement_rec(c, cap, &mut budget)?;
    let out = tidy(out);
    (out.len() <= cap).then_some(out)
}

fn complement_rec(c: &[Cube], cap: usize, budget: &mut usize) -> Option<Cover> {
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    if c.is_empty() {
        return Some(vec![Cube::ONE]);
    }
    if c.iter().any(|x| x.care == 0) {
        return Some(vec![]);
    }
    if c.len() == 1 {
        let x = c[0];
        let mut out = vec![];
        let mut care = x.care;
        while care != 0 {
            let bit = care & care.wrapping_neg();
            care &= care - 1;
            out.push(Cube { care: bit, val: !x.val & bit });
        }
        return Some(out);
    }
    // the variable in the most cubes (the lowest of those: a fixed choice)
    let mut count = [0u32; 64];
    for x in c {
        let mut care = x.care;
        while care != 0 {
            count[care.trailing_zeros() as usize] += 1;
            care &= care - 1;
        }
    }
    let v = (0..64).max_by_key(|&i| (count[i], std::cmp::Reverse(i))).expect("64 variables");
    let bit = 1u64 << v;
    let cof = |val: u64| -> Cover {
        c.iter().filter(|x| x.care & bit == 0 || x.val & bit == val).map(|x| Cube { care: x.care & !bit, val: x.val & !bit }).collect()
    };
    let mut out = vec![];
    for val in [0, bit] {
        let part = complement_rec(&tidy(cof(val)), cap, budget)?;
        out.extend(part.into_iter().map(|x| Cube { care: x.care | bit, val: x.val | val }));
        if out.len() > 4 * cap.max(8) {
            out = tidy(out);
            if out.len() > cap {
                return None;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::tt;
    use super::*;
    use rand::{Rng, SeedableRng};

    fn random_cover(rng: &mut rand_chacha::ChaCha8Rng, n: usize, cubes: usize) -> Cover {
        (0..cubes)
            .map(|_| {
                let care = rng.random::<u64>() & rng.random::<u64>() & ((1 << n) - 1);
                Cube { care, val: rng.random::<u64>() & care }
            })
            .collect()
    }

    /// The cover operations against truth tables, on random covers of 8 variables.
    #[test]
    fn operations_agree_with_truth_tables() {
        let n = 8;
        let vars: Vec<tt::Tt> = (0..n).map(|i| tt::var(i, n)).collect();
        let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(1);
        for round in 0..300 {
            let a = random_cover(&mut rng, n, 1 + round % 7);
            let b = random_cover(&mut rng, n, 1 + round % 5);
            let (ta, tb) = (tt::of_cover(&a, &vars, n), tt::of_cover(&b, &vars, n));
            assert_eq!(tt::of_cover(&tidy(a.clone()), &vars, n), ta);
            assert_eq!(tt::of_cover(&or(&a, &b), &vars, n), tt::or(&ta, &tb));
            assert_eq!(tt::of_cover(&and(&a, &b, usize::MAX).unwrap(), &vars, n), tt::and(&ta, &tb));
            assert_eq!(tt::of_cover(&complement(&a, usize::MAX).unwrap(), &vars, n), tt::not(&ta, n));
        }
    }

    #[test]
    fn caps_and_renumbering() {
        // !(x0 x1 ... x9) has 10 cubes
        let wide = vec![Cube { care: 0x3ff, val: 0x3ff }];
        assert_eq!(complement(&wide, 10).map(|c| c.len()), Some(10));
        assert!(complement(&wide, 9).is_none());
        let c = Cube { care: 0b101, val: 0b100 };
        assert_eq!(c.remap(&[3, 0, 7]), Cube { care: 0b1000_1000, val: 0b1000_0000 });
        assert!(Cube { care: 0b11, val: 0b01 }.within(Cube { care: 0b01, val: 0b01 }));
        assert!(!Cube { care: 0b01, val: 0b01 }.within(Cube { care: 0b11, val: 0b01 }));
    }
}
