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

/// A sum factored by foldbacks (spec F4.6a, as the product-term planner does it,
/// `fit::pts::factor_with_foldback`): products that share a cube `C` and have one more literal
/// each, `C·r1 + C·r2 + … + C·rk`, are `C · !(!r1·!r2·…·!rk)`: one product that reads a
/// foldback. Repeated while the sum has more than `free` products and a step applies; a step
/// takes the cube that replaces the most products (of equals a one-literal cube, then the
/// lowest). Variables from `first_fold` up stand for the foldbacks made, one each; a product
/// that reads one is not factored again.
///
/// Returns the sum and the foldbacks' products (foldback `k` is variable `first_fold + k`), or
/// none if the 64 variables run out.
pub fn factor(sum: &[Cube], first_fold: usize, free: usize) -> Option<(Cover, Vec<Cube>)> {
    let mut sum: Cover = sum.to_vec();
    let mut folds: Vec<Cube> = vec![];
    let fold_bits = !0u64 << first_fold;
    while sum.len() > free {
        if first_fold + folds.len() >= 64 {
            return None;
        }
        // every product without a foldback, less one literal: the cubes that could be common
        let mut groups: std::collections::BTreeMap<Cube, Vec<usize>> = Default::default();
        for (pi, p) in sum.iter().enumerate().filter(|(_, p)| p.care & fold_bits == 0) {
            let mut care = p.care;
            while care != 0 {
                let bit = care & care.wrapping_neg();
                care &= care - 1;
                let g = groups.entry(Cube { care: p.care & !bit, val: p.val & !bit }).or_default();
                if g.last() != Some(&pi) {
                    g.push(pi);
                }
            }
        }
        let best = groups
            .iter()
            .filter(|(_, m)| m.len() >= 2)
            .max_by(|(a, ma), (b, mb)| ma.len().cmp(&mb.len()).then((a.literals() == 1).cmp(&(b.literals() == 1))).then(b.cmp(a)));
        let Some((&c, members)) = best else { break };
        // the foldback: the remainders' literals, each inverted
        let mut fold = Cube::ONE;
        let mut clash = false;
        for &i in members {
            let bit = sum[i].care & !c.care;
            let val = !sum[i].val & bit;
            clash |= fold.care & bit != 0 && fold.val & bit != val;
            fold = Cube { care: fold.care | bit, val: fold.val | val };
        }
        if clash {
            // r and !r among the remainders: the sum of them is 1, which is the minimiser's
            break;
        }
        let var = 1u64 << (first_fold + folds.len());
        let mut next: Cover = sum.iter().enumerate().filter(|(i, _)| !members.contains(i)).map(|(_, p)| *p).collect();
        next.push(Cube { care: c.care | var, val: c.val | var });
        sum = next;
        folds.push(fold);
    }
    Some((sum, folds))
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

    /// Factored sums are the functions they were: the foldbacks expanded, by truth table, on
    /// random covers of 8 variables; and a sum with a common cube comes out as one product.
    #[test]
    fn factored_sums_keep_their_function() {
        let n = 8;
        let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(3);
        let mut factored = 0;
        for round in 0..400 {
            // products of two or three literals over few variables share cubes often
            let cover: Cover = tidy(
                (0..4 + round % 6)
                    .map(|_| {
                        let mut care = 0u64;
                        while care.count_ones() < 2 + (round as u32 % 2) {
                            care |= 1 << rng.random_range(0..n);
                        }
                        Cube { care, val: rng.random::<u64>() & care }
                    })
                    .collect(),
            );
            let (sum, folds) = factor(&cover, n, 2).unwrap();
            factored += usize::from(!folds.is_empty());
            assert!(sum.len() <= cover.len());
            // variables n.. are the foldbacks: each the complement of its product
            let m = n + folds.len();
            assert!(m <= tt::MAX_VARS, "{} foldbacks", folds.len());
            let vars: Vec<tt::Tt> = (0..m).map(|i| tt::var(i, m)).collect();
            let mut is = tt::ones(m);
            for (k, f) in folds.iter().enumerate() {
                // constrain variable n + k to !product
                let p = tt::of_cover(&[*f], &vars, m);
                is = tt::and(&is, &tt::xor(&vars[n + k], &p));
            }
            let (a, b) = (tt::of_cover(&cover, &vars, m), tt::of_cover(&sum, &vars, m));
            assert!(tt::is_zero(&tt::and(&is, &tt::xor(&a, &b))), "round {round}: {cover:?} -> {sum:?} with {folds:?}");
        }
        assert!(factored > 100, "only {factored} of 400 covers were factored");
        // a·b + a·c + a·!d = a · !( !b · !c · d )
        let a = |i: u64, v: u64| Cube { care: 1 | 1 << i, val: 1 | v << i };
        let (sum, folds) = factor(&[a(1, 1), a(2, 1), a(3, 0)], 8, 1).unwrap();
        assert_eq!(sum, vec![Cube { care: 1 | 1 << 8, val: 1 | 1 << 8 }]);
        assert_eq!(folds, vec![Cube { care: 0b1110, val: 0b1000 }]);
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
