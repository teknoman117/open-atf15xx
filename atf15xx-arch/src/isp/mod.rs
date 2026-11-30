//! Reference implementation of the conversions performed by Microchip ATMISP 7.3 (in
//! `atf15xx-tool` until 2026-11-29, which re-exports it as `atf15xx_tool::isp`; here so that the
//! Verilog flow in `atf15xx-yosys` can write SVFs while `atf15xx-tool` builds on that flow).
//!
//! The behaviour implemented here is specified in `docs/architecture/atmisp/`; section numbers in
//! comments (e.g. `§7.3`) refer to that specification.

pub mod bits;
pub mod chain;
pub mod device;
pub mod diag;
pub mod fusemap;
pub mod generate;
pub mod jedec;
pub mod jedout;
pub mod svf;
pub mod timefmt;

pub use diag::{Diagnostics, Error};
