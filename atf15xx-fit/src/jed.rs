//! Fuse arrays and JEDEC files, from `atf15xx_arch` (spec `docs/architecture/config/`, F5.0):
//! the writer in our own layout ([`write`]) and the reader for any JESD3 fuse file ([`parse`]).

pub use atf15xx_arch::fuses::Fuses;
pub use atf15xx_arch::jedec::{created_on, pin_count, write};

/// Read a JEDEC file (any: the vendor fitters', ATMISP's and ours).
pub fn parse(text: &str) -> Result<Fuses, String> {
    atf15xx_arch::jedec::read_str(text).map_err(|e| e.to_string())
}
