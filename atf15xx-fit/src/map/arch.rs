//! The target as the mapper sees it (spec F11.2): a logic cell that is an OR of product terms
//! with a register behind it, in a block of such cells that share their inputs. Everything the
//! mapper decides, it decides from a [`PlaArch`]: no constant of one family is in the mapper.
//!
//! [`PlaArch::atf15xx`] is the ATF1502/1504/1508 (the only target the fitter places and
//! encodes). [`PlaArch::xc9500xl_like`] and [`PlaArch::plain`] are not targets: they are other
//! points of the parameter space (a product-term allocator that takes single terms from both
//! neighbours, 18 cells and 54 inputs a block, no foldbacks; a cell with nothing but its own
//! terms) that the mapper's tests map for, so that a parameter that only one family exercises
//! is noticed.

/// Which neighbours of a cell can give it product terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Neighbours {
    /// The cell below only (ATF15xx: the cascade runs from macrocell n−1 to n).
    Lower,
    /// The cells below and above (XC9500: the product-term allocator).
    Both,
}

/// How a cell gets more product terms than its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Expansion {
    /// It does not.
    None,
    /// Whole cells: a neighbour gives its sum (all its terms), and takes its own neighbour's
    /// in turn. A cell that gives is used up, but for what [`PlaArch::lender_terms`] says.
    Cells {
        from: Neighbours,
        /// The longest chain, the cell's own included.
        max_cells: usize,
    },
    /// Single terms: a neighbour gives the terms it does not use and keeps the others.
    Terms {
        from: Neighbours,
        /// The most terms one cell can have in all.
        max_terms: usize,
    },
}

/// Foldbacks (shared expanders): a product term of a cell, inverted, as an input of every
/// product term of its block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foldback {
    /// Foldbacks a block can host (ATF15xx: one per cell, in place of its first term).
    pub per_block: usize,
    /// Foldbacks that may read foldbacks: the levels one cell can have.
    pub levels: usize,
}

/// Delays, in ns, of the paths the mapper weighs. A path through one cell costs
/// `route + array (+ expansion + foldback)`; `comb_out` more to leave it combinatorially.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Delays {
    /// Pin to the block's inputs.
    pub pin_in: f64,
    /// Clock to a register's output at the block's inputs.
    pub reg_out: f64,
    /// Through the interconnect into a block.
    pub route: f64,
    /// Through a product term and the sum.
    pub array: f64,
    /// Per step of expansion a term is away (a cascade hop).
    pub expand_step: f64,
    /// Through a foldback (on top of `route`, in place of nothing: the term it feeds adds `array`).
    pub foldback: f64,
    /// From the sum to the cell's combinatorial feedback or output.
    pub comb_out: f64,
    /// A register's setup.
    pub setup: f64,
    /// Output buffer.
    pub pad_out: f64,
}

/// A PLA-style cell and its block.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaArch {
    pub name: &'static str,
    /// Product terms of one cell.
    pub cell_terms: usize,
    /// Cells of a block.
    pub block_cells: usize,
    /// Signals a block can read (what all its product terms share).
    pub block_inputs: usize,
    pub expansion: Expansion,
    pub foldback: Option<Foldback>,
    /// The sum can be inverted (either polarity of a function costs its cheaper cover).
    pub invert: bool,
    /// One product term can be XOR-ed with the sum of the others.
    pub xor_term: bool,
    /// The register can be a T flip-flop.
    pub t_flip_flop: bool,
    /// The register has a clock enable, from a product term of its cell.
    pub clock_enable: bool,
    /// Product terms a cell that gives its sum away can keep for a function of its own
    /// ([`Expansion::Cells`]; ATF15xx: 1, the lender cell of spec F4.3).
    pub lender_terms: usize,
    pub delays: Delays,
}

impl PlaArch {
    /// The ATF1502/1504/1508 at a speed grade (spec F2, F4.3, F8.3). The parameters:
    /// *oracle-verified* (the capacity model of [`crate::capacity`], `tools/fuzzers/fitter-cascade`)
    /// and the timing tables of `atf15xx-arch` (`tools/fuzzers/fitter-timing`).
    pub fn atf15xx(family: atf15xx_arch::Family, grade: &str) -> Result<PlaArch, String> {
        use atf15xx_arch::timing;
        let gi = timing::grade_index(grade).ok_or_else(|| format!("unknown speed grade {grade}"))?;
        let t = |name: &str| timing::value(family, name, gi).unwrap_or(0.0);
        Ok(PlaArch {
            name: "atf15xx",
            cell_terms: crate::capacity::PTS_PER_MC,
            block_cells: 16,
            block_inputs: 40,
            expansion: Expansion::Cells { from: Neighbours::Lower, max_cells: crate::capacity::MAX_CHAIN_MCS },
            foldback: Some(Foldback { per_block: 16, levels: 2 }),
            invert: true,
            xor_term: true,
            t_flip_flop: true,
            clock_enable: true,
            lender_terms: 1,
            delays: Delays {
                pin_in: t("tIN"),
                reg_out: t("tRD"),
                route: t("tUIM"),
                array: t("tLAD"),
                expand_step: t("tPEXP"),
                foldback: t("tSEXP"),
                comb_out: t("tCOMB"),
                setup: t("tSU"),
                pad_out: t("tOD1"),
            },
        })
    }

    /// The same with the output buffer of the outputs' slew rate: `tOD1` with fast slew
    /// (what [`PlaArch::atf15xx`] has), `tOD3` with slow slew, the parts' and the fitter's
    /// default (spec F8.2; at -10: 1 and 5 ns).
    pub fn atf15xx_outputs(family: atf15xx_arch::Family, grade: &str, fast_slew: bool) -> Result<PlaArch, String> {
        use atf15xx_arch::timing;
        let mut a = PlaArch::atf15xx(family, grade)?;
        let gi = timing::grade_index(grade).ok_or_else(|| format!("unknown speed grade {grade}"))?;
        if !fast_slew {
            a.delays.pad_out = timing::value(family, "tOD3", gi).unwrap_or(a.delays.pad_out);
        }
        Ok(a)
    }

    /// Not a target: a cell like the XC9500XL's as far as this description goes (5 terms, 18
    /// cells and 54 inputs a block, single terms from both neighbours up to 90, no foldbacks,
    /// an XOR term, T flip-flops). The delays are round numbers, not a datasheet's.
    pub fn xc9500xl_like() -> PlaArch {
        PlaArch {
            name: "xc9500xl-like",
            cell_terms: 5,
            block_cells: 18,
            block_inputs: 54,
            expansion: Expansion::Terms { from: Neighbours::Both, max_terms: 90 },
            foldback: None,
            invert: true,
            xor_term: true,
            t_flip_flop: true,
            clock_enable: true,
            lender_terms: 0,
            delays: Delays {
                pin_in: 1.0,
                reg_out: 1.0,
                route: 2.0,
                array: 3.0,
                expand_step: 1.0,
                foldback: 0.0,
                comb_out: 1.0,
                setup: 2.0,
                pad_out: 2.0,
            },
        }
    }

    /// Not a target: a cell with its own terms and nothing else (a 22V10-like sum of `terms`
    /// products with a D register, no expansion, no foldbacks, no XOR).
    pub fn plain(terms: usize, block_cells: usize, block_inputs: usize) -> PlaArch {
        PlaArch {
            name: "plain",
            cell_terms: terms,
            block_cells,
            block_inputs,
            expansion: Expansion::None,
            foldback: None,
            invert: true,
            xor_term: false,
            t_flip_flop: false,
            clock_enable: false,
            lender_terms: 0,
            delays: Delays {
                pin_in: 1.0,
                reg_out: 1.0,
                route: 2.0,
                array: 3.0,
                expand_step: 0.0,
                foldback: 0.0,
                comb_out: 1.0,
                setup: 2.0,
                pad_out: 2.0,
            },
        }
    }

    /// The most product terms one cell can have, its own and those expansion gives it.
    pub fn max_terms(&self) -> usize {
        match self.expansion {
            Expansion::None => self.cell_terms,
            Expansion::Cells { max_cells, .. } => self.cell_terms * max_cells,
            Expansion::Terms { max_terms, .. } => max_terms,
        }
    }

    /// What a cell with `terms` product terms (its special functions' included) takes of the
    /// device, in cells, with a term or cell that expansion takes weighed by `weight` (1: at
    /// its full cost; less where the neighbours have terms to spare), or none if no cell has
    /// that many.
    pub fn area(&self, terms: usize, weight: f64) -> Option<f64> {
        if terms > self.max_terms() {
            return None;
        }
        let extra = terms.saturating_sub(self.cell_terms);
        Some(match self.expansion {
            Expansion::None => 1.0,
            Expansion::Cells { .. } => 1.0 + weight * extra.div_ceil(self.cell_terms) as f64,
            Expansion::Terms { .. } => 1.0 + weight * extra as f64 / self.cell_terms as f64,
        })
    }

    /// Whole cells a cell with `terms` product terms takes beside its own ([`Expansion::Cells`]).
    pub fn helpers(&self, terms: usize) -> usize {
        match self.expansion {
            Expansion::Cells { .. } => terms.saturating_sub(self.cell_terms).div_ceil(self.cell_terms),
            _ => 0,
        }
    }

    /// The delay expansion adds to a cell with `terms` product terms: a step per cell its
    /// furthest term is away.
    pub fn expand_delay(&self, terms: usize) -> f64 {
        let extra = terms.saturating_sub(self.cell_terms);
        let cells = extra.div_ceil(self.cell_terms);
        let steps = match self.expansion {
            Expansion::None => 0,
            Expansion::Cells { from: Neighbours::Lower, .. } | Expansion::Terms { from: Neighbours::Lower, .. } => cells,
            Expansion::Cells { from: Neighbours::Both, .. } | Expansion::Terms { from: Neighbours::Both, .. } => cells.div_ceil(2),
        };
        steps as f64 * self.delays.expand_step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_follow_the_expansion() {
        let a = PlaArch::atf15xx(atf15xx_arch::Family::F1508, "-10").unwrap();
        assert_eq!(a.max_terms(), 30);
        assert_eq!((a.area(5, 1.0), a.area(6, 1.0), a.area(11, 0.5), a.area(31, 1.0)), (Some(1.0), Some(2.0), Some(2.0), None));
        assert_eq!((a.helpers(5), a.helpers(6), a.helpers(30)), (0, 1, 5));
        let x = PlaArch::xc9500xl_like();
        assert_eq!((x.area(5, 1.0), x.area(7, 1.0), x.area(90, 1.0), x.area(91, 1.0)), (Some(1.0), Some(1.4), Some(18.0), None));
        // terms from both sides: half the steps
        assert_eq!((x.expand_delay(5), x.expand_delay(10), x.expand_delay(20)), (0.0, 1.0, 2.0));
        let p = PlaArch::plain(8, 10, 22);
        assert_eq!((p.area(8, 1.0), p.area(9, 1.0)), (Some(1.0), None));
    }
}
