//! Fitter core for ATF150xAS CPLDs: the back end, where every fitting decision is made (spec
//! F10, `docs/architecture/fitter/10-architecture.md`: the levels and every pass in order).
//!
//! Pipeline: front end (`atf15xx_tt2::Tt2`, the `.tt2` crate, or `atf15xx-yosys`'s Yosys import)
//! → [`netlist::Design`] (SOP cells with storage, clocks, resets, OE and pin constraints) → for
//! the Verilog flow [`search::search_all`] over the front end's candidates ([`search::search`]
//! per candidate: the cell orders of [`order`], the netlist passes of [`passes`] in several
//! strategies, the best fit kept by [`search::rank`]) → [`fit::fit_design`] (placement, global
//! nets, product-term allocation, foldbacks, UIM routing, fuse assembly) → [`jed::write`];
//! [`tt2out`] renders a netlist as `.tt2` for the vendor fitter.
pub mod capacity;
pub mod cli;
pub mod cli_native;
pub mod fit;
pub mod jed;
pub mod logic;
pub mod map;
pub mod netlist;
pub mod opt;
pub mod order;
pub mod passes;
pub mod report;
pub mod retime;
pub mod search;
pub mod tt2out;

pub use fit::{fit, fit_design, routable_pins, FitError, FitResult, Options, Place, Preassign, Select};
