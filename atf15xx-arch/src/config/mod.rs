//! The configuration of a device (spec `docs/architecture/config/`): every fuse as a named
//! field ([`model`], C1), its human-readable text form ([`text`], C2), and the lowering to fuse
//! arrays and JEDEC files (C3; [`crate::fuses`], [`crate::jedec`]).
//!
//! ```
//! use atf15xx_arch::config::{text, Config};
//! use atf15xx_arch::{Device, McBit, Source};
//! let dev = Device::by_name("P1504C44").unwrap();
//! let mut c = Config::for_device(dev);
//! // UIM mux 0 of block A: its first input
//! let src = *dev.family.uim_choices(0).iter().find(|s| **s != Source::None).unwrap();
//! c.set_uim(0, 0, Some(src)).unwrap();
//! c.mc_mut(1).set(McBit::PtPowerOff, false);
//! let t = text::write(&c);
//! assert!(t.contains(&format!("[uim.A]\n0 = \"{}\"", text::source_name(src))));
//! let back = text::parse(&t).unwrap();
//! assert_eq!(back, c);
//! // the fuse array does not record the package
//! let again = Config { device: c.device, ..Config::from_fuses(&c.to_fuses()) };
//! assert_eq!(again, c);
//! ```

pub mod model;
pub mod text;

pub use model::{Config, Field, Kind, Lit, Macrocell, Pt, Sel, Unreachable, GLOBAL_FIELDS, MC_FIELDS};
