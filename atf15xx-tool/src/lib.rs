//! `atf15xx-tool`: programming files and in-circuit debugging for ATF15xx CPLDs.
//!
//! * [`isp`]: the conversions of Microchip ATMISP 7.3 (chain files, JEDEC, SVF), specified in
//!   `docs/architecture/atmisp/` (§1–§11);
//! * [`guard`]: does an image keep the JTAG port (JED fuse, SVF special-register writes);
//! * [`dbg`] (feature `jtag`, default): in-circuit debugging over JTAG boundary scan through
//!   OpenOCD, with the Atmel BSDL files (spec D1).
//!
//! Library users that only need SVF generation (the flow) depend on this crate without default
//! features.

pub mod guard;
/// The ATMISP conversions live in `atf15xx-arch` (below the Yosys flow, which writes SVFs too);
/// re-exported here under their old path.
pub use atf15xx_arch::isp;

#[cfg(feature = "jtag")]
pub mod dbg;
