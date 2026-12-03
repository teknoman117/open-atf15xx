//! Truth tables of up to [`MAX_VARS`] variables and the Minato–Morreale irredundant cover of one
//! (spec F11.3): what the mapper minimises the functions of narrow cuts with. The tables are
//! `volute`'s ([`volute::Lut`]: the operations, the cofactors); this module adds what that crate
//! has not: the table of a cover of 64-variable cubes, and the irredundant cover of a table.

use super::cover::Cube;

/// The most variables a truth table has here (4096 bits, 64 words).
pub const MAX_VARS: usize = 12;

/// A truth table over `n` variables: bit `b` is the value at the assignment `b` (variable `i`
/// is bit `i` of `b`).
pub type Tt = volute::Lut;

const VAR: [u64; 6] = [
    0xAAAA_AAAA_AAAA_AAAA,
    0xCCCC_CCCC_CCCC_CCCC,
    0xF0F0_F0F0_F0F0_F0F0,
    0xFF00_FF00_FF00_FF00,
    0xFFFF_0000_FFFF_0000,
    0xFFFF_FFFF_0000_0000,
];

pub fn ones(n: usize) -> Tt {
    Tt::one(n)
}
pub fn zeros(n: usize) -> Tt {
    Tt::zero(n)
}
/// Variable `i` of `n`.
pub fn var(i: usize, n: usize) -> Tt {
    Tt::nth_var(n, i)
}
pub fn and(a: &Tt, b: &Tt) -> Tt {
    a.and(b)
}
pub fn or(a: &Tt, b: &Tt) -> Tt {
    a.or(b)
}
pub fn xor(a: &Tt, b: &Tt) -> Tt {
    a.xor(b)
}
pub fn and_not(a: &Tt, b: &Tt) -> Tt {
    let mut x = b.not();
    x.and_inplace(a);
    x
}
pub fn not(a: &Tt, _n: usize) -> Tt {
    a.not()
}
pub fn is_zero(a: &Tt) -> bool {
    a.blocks().iter().all(|&x| x == 0)
}
pub fn is_one(a: &Tt, _n: usize) -> bool {
    a.count_zeros() == 0
}
/// The cofactors of `t` by variable `v` (`v = 0`, `v = 1`), each a function of all the
/// variables that does not depend on `v`.
pub fn cofactors(t: &Tt, v: usize, _n: usize) -> (Tt, Tt) {
    t.cofactors(v)
}

pub fn depends(t: &Tt, v: usize) -> bool {
    let b = t.blocks();
    if v < 6 {
        let s = 1u32 << v;
        // (the unused bits of a table of fewer than 6 variables are 0 in both halves)
        b.iter().any(|&x| (x & !VAR[v]) != (x & VAR[v]) >> s)
    } else {
        let run = 1usize << (v - 6);
        (0..b.len()).any(|k| (k / run) & 1 == 0 && b[k] != b[k + run])
    }
}

/// The truth table of a cover over `n` variables (`vars[i]` = [`var`]`(i, n)`).
pub fn of_cover(cover: &[Cube], vars: &[Tt], n: usize) -> Tt {
    let words = Tt::zero(n).num_blocks();
    let mut acc = vec![0u64; words];
    for c in cover {
        // (the bits beyond a small table's stay 0: every product starts from the table of 1)
        let mut p: Vec<u64> = Tt::one(n).blocks().to_vec();
        let mut care = c.care;
        while care != 0 {
            let i = care.trailing_zeros() as usize;
            care &= care - 1;
            for (x, v) in p.iter_mut().zip(vars[i].blocks()) {
                *x &= if c.val >> i & 1 == 1 { *v } else { !*v };
            }
        }
        for (a, x) in acc.iter_mut().zip(&p) {
            *a |= x;
        }
    }
    Tt::from_blocks(n, &acc)
}

/// Minato–Morreale ISOP of the incompletely specified function `[lower, upper]` over `n`
/// variables, using the variables below `top` only: the cubes, and the function they cover.
/// `None` once the cover has more than `cap` cubes.
fn isop_rec(lower: &Tt, upper: &Tt, top: usize, n: usize, cap: usize, out: &mut Vec<Cube>, cube: Cube) -> Option<Tt> {
    if is_zero(lower) {
        return Some(zeros(n));
    }
    if is_one(upper, n) {
        out.push(cube);
        return (out.len() <= cap).then(|| ones(n));
    }
    let mut v = top;
    while v > 0 && !depends(lower, v - 1) && !depends(upper, v - 1) {
        v -= 1;
    }
    assert!(v > 0, "isop: a non-constant bound depends on no variable");
    let x = v - 1;
    let (l0, l1) = lower.cofactors(x);
    let (u0, u1) = upper.cofactors(x);
    let bit = 1u64 << x;
    let r0 = isop_rec(&and_not(&l0, &u1), &u0, x, n, cap, out, Cube { care: cube.care | bit, val: cube.val })?;
    let r1 = isop_rec(&and_not(&l1, &u0), &u1, x, n, cap, out, Cube { care: cube.care | bit, val: cube.val | bit })?;
    let lnew = or(&and_not(&l0, &r0), &and_not(&l1, &r1));
    let rs = isop_rec(&lnew, &and(&u0, &u1), x, n, cap, out, cube)?;
    let xv = var(x, n);
    Some(or(&or(&and_not(&r0, &xv), &and(&r1, &xv)), &rs))
}

/// An irredundant cover of a function between `lower` and `upper` (what is in `upper` and not
/// in `lower` is free), or `None` if it has more than `cap` cubes.
pub fn isop_between(lower: &Tt, upper: &Tt, n: usize, cap: usize) -> Option<Vec<Cube>> {
    let mut out = vec![];
    isop_rec(lower, upper, n, n, cap, &mut out, Cube { care: 0, val: 0 })?;
    Some(out)
}

/// An irredundant cover of `t` (over `n` variables), or `None` if it has more than `cap` cubes.
pub fn isop(t: &Tt, n: usize, cap: usize) -> Option<Vec<Cube>> {
    isop_between(t, t, n, cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_and_dependence() {
        for n in [1usize, 3, 6, 7, 9] {
            for i in 0..n {
                let v = var(i, n);
                assert!((0..1usize << n).all(|b| v.value(b) == (b >> i & 1 == 1)), "var {i} of {n}");
                assert!(depends(&v, i));
                assert!((0..n).filter(|&j| j != i).all(|j| !depends(&v, j)));
            }
            // f = x0 ^ (x_{n-1} & x_{n/2}): what it depends on, by its cofactors
            let f = xor(&var(0, n), &and(&var(n - 1, n), &var(n / 2, n)));
            for v in 0..n {
                let (c0, c1) = cofactors(&f, v, n);
                assert_eq!(depends(&f, v), c0 != c1, "{n} variables, variable {v}");
            }
        }
    }

    /// The table of a cover: every assignment against the cubes.
    #[test]
    fn a_cover_s_table() {
        for n in [2usize, 5, 6, 8] {
            let vars: Vec<Tt> = (0..n).map(|k| var(k, n)).collect();
            let cover = [Cube { care: 0b11, val: 0b01 }, Cube { care: 1 << (n - 1), val: 1 << (n - 1) }];
            let t = of_cover(&cover, &vars, n);
            for b in 0..1usize << n {
                let want = cover.iter().any(|c| (b as u64 ^ c.val) & c.care == 0);
                assert_eq!(t.value(b), want, "{n} variables, assignment {b}");
            }
            assert!(is_zero(&of_cover(&[], &vars, n)) && is_one(&of_cover(&[Cube::ONE], &vars, n), n));
        }
    }

    /// The ISOP covers exactly the function for parity (2^(n-1) cubes, irreducible), a majority
    /// and a multiplexer, with 4, 7 and 9 variables; the cap stops a cover that is too large;
    /// between two bounds the cover uses what is free.
    #[test]
    fn isop_covers_the_function() {
        for n in [4usize, 7, 9] {
            let vars: Vec<Tt> = (0..n).map(|k| var(k, n)).collect();
            let parity = vars.iter().fold(zeros(n), |a, v| xor(&a, v));
            let maj = or(&or(&and(&vars[0], &vars[1]), &and(&vars[1], &vars[2])), &and(&vars[0], &vars[2]));
            let mux = or(&and(&vars[0], &vars[1]), &and_not(&vars[2], &vars[0]));
            for (t, want) in [(&parity, Some(1usize << (n - 1))), (&maj, Some(3)), (&mux, Some(2))] {
                let cubes = isop(t, n, usize::MAX).expect("no cap");
                assert_eq!(&of_cover(&cubes, &vars, n), t);
                assert_eq!(Some(cubes.len()), want);
                assert_eq!(&of_cover(&isop(&not(t, n), n, usize::MAX).unwrap(), &vars, n), &not(t, n));
            }
            assert!(isop(&parity, n, 3).is_none());
            // x0·x1 at least, x0 at most: one literal
            let c = isop_between(&and(&vars[0], &vars[1]), &vars[0], n, 9).unwrap();
            assert_eq!(c, vec![Cube { care: 1, val: 1 }]);
        }
    }
}
