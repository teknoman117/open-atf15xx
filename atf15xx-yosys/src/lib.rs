//! Open Verilog → ATF15xx synthesis (spec: `docs/architecture/fitter/07-yosys-flow.md`); with
//! feature `yosys`, also the Yosys plugin core (`plugin`, spec F9.7).
//!
//! The Verilog front end (spec F10.1): it prepares one candidate netlist per Yosys mapping and
//! word-level lowering, and `atf15xx-fit` decides which fit is kept.
//!
//! ```text
//! Verilog ──yosys + data/synth_atf15xx*.ys, per mapping──► netlist ──wordmap, per form──► yosys::import
//!   ──► atf15xx_fit::search::Candidate ──atf15xx_fit::search::search_all / best──► the kept fit
//!   ──► .jed ──atf15xx_arch::isp::generate──► .svf
//! ```
pub mod constraints;
pub mod flow;
#[cfg(feature = "yosys")]
pub mod plugin;
pub mod tristate;
pub use atf15xx_arch::part;
pub mod wordmap;
pub mod ynet;
pub mod yosys;
