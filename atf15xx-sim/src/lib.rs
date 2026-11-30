//! Functional model, cycle simulator and Verilog emitter for ATF1502AS/1504AS/1508AS fuse maps.
//!
//! The model is built from [`atf15xx_arch::decode::decode`] and follows the functional semantics
//! of `docs/architecture/fitter/02-fuse-map.md` §F2.8; see `docs/architecture/sim/` for the exact
//! rules, which are inferred, and the [`model::Options`] that make those choices configurable.

pub mod info;
pub mod model;
pub mod sim;
pub mod timing;
pub mod verilog;

use anyhow::{anyhow, Context, Result};
use atf15xx_arch::Device;

/// A JEDEC fuse array (`atf15xx_arch::fuses`).
pub use atf15xx_arch::fuses::Fuses;

/// Read a JEDEC file: [`atf15xx_arch::jedec::read_bytes`] (on the `jedec` crate; ATMISP's own
/// reader quirks are `atf15xx-tool`'s business, `isp::jedec`).
pub fn parse_jed_bytes(raw: &[u8]) -> Result<Fuses> {
    atf15xx_arch::jedec::read_bytes(raw).map_err(|e| anyhow!("{e}"))
}

/// [`parse_jed_bytes`] of a file read as text (characters are bytes, as [`read_jed`] reads them).
pub fn parse_jed(text: &str) -> Result<Fuses> {
    let raw: Vec<u8> = text.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect();
    parse_jed_bytes(&raw)
}

/// Read a JEDEC file and return its fuse array.
pub fn read_jed(path: &std::path::Path) -> Result<Fuses> {
    let raw = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    parse_jed_bytes(&raw).with_context(|| path.display().to_string())
}

/// Look up a device by fitter name (`P1504C44`) or CUPL name (`f1504plcc44`).
/// A device by any of its names: the part (`ATF1504AS-PLCC44`, also Microchip ordering codes such
/// as `ATF1504AS-10JU44`), the fitter name (`P1504C44`) or the CUPL name (`f1504plcc44`).
pub fn device(name: &str) -> Result<&'static Device> {
    atf15xx_arch::part::parse(name).map(|p| p.device).map_err(|e| {
        let all: Vec<&str> = Device::all().map(|d| d.name).collect();
        anyhow!("unknown device '{name}': {e} (fitter names: {})", all.join(" "))
    })
}

/// Build the model of a JEDEC file for a device.
pub fn load(jed: &std::path::Path, device_name: &str, opts: model::Options) -> Result<model::Model> {
    let dev = device(device_name)?;
    let fz = read_jed(jed)?;
    if fz.family != dev.family {
        return Err(anyhow!("{} is a {} fuse map but device {} is a {}", jed.display(), fz.family, dev.name, dev.family));
    }
    Ok(model::Model::new(dev, &fz.bits, opts))
}
