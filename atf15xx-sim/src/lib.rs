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

use atf15xx_arch::Device;

/// What the library's fallible functions report (the binary adds its own context, `anyhow`).
/// A cause from another library is the error's `source`, not part of its message.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file could not be read.
    #[error("reading {path}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    /// A JEDEC file the reader refuses (the file's path first, when known).
    #[error("{0}")]
    Jedec(String),
    /// A JSON file (a `map.json`) that does not parse.
    #[error("reading {path} as JSON")]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    /// A device name no part, fitter or CUPL name matches.
    #[error("unknown device '{name}': {reason} (fitter names: {known})")]
    UnknownDevice { name: String, reason: String, known: String },
    /// A fuse map of another family than the device's.
    #[error("{jed} is a {jed_family} fuse map but device {device} is a {device_family}")]
    FamilyMismatch { jed: String, jed_family: String, device: String, device_family: String },
    /// An argument the function cannot use (a macrocell, a setting, a fuse to patch).
    #[error("{0}")]
    Invalid(String),
}

/// The library's result type.
pub type Result<T> = std::result::Result<T, Error>;

/// A JEDEC fuse array (`atf15xx_arch::fuses`).
pub use atf15xx_arch::fuses::Fuses;

/// Read a JEDEC file: [`atf15xx_arch::jedec::read_bytes`] (on the `jedec` crate; ATMISP's own
/// reader quirks are `atf15xx-tool`'s business, `isp::jedec`).
pub fn parse_jed_bytes(raw: &[u8]) -> Result<Fuses> {
    atf15xx_arch::jedec::read_bytes(raw).map_err(|e| Error::Jedec(e.to_string()))
}

/// [`parse_jed_bytes`] of a file read as text (characters are bytes, as [`read_jed`] reads them).
pub fn parse_jed(text: &str) -> Result<Fuses> {
    let raw: Vec<u8> = text.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect();
    parse_jed_bytes(&raw)
}

/// Read a JEDEC file and return its fuse array.
pub fn read_jed(path: &std::path::Path) -> Result<Fuses> {
    let raw = std::fs::read(path).map_err(|source| Error::Io { path: path.display().to_string(), source })?;
    atf15xx_arch::jedec::read_bytes(&raw).map_err(|e| Error::Jedec(format!("{}: {e}", path.display())))
}

/// Look up a device by fitter name (`P1504C44`) or CUPL name (`f1504plcc44`).
/// A device by any of its names: the part (`ATF1504AS-PLCC44`, also Microchip ordering codes such
/// as `ATF1504AS-10JU44`), the fitter name (`P1504C44`) or the CUPL name (`f1504plcc44`).
pub fn device(name: &str) -> Result<&'static Device> {
    atf15xx_arch::part::parse(name).map(|p| p.device).map_err(|e| Error::UnknownDevice {
        name: name.to_string(),
        reason: e.to_string(),
        known: Device::all().map(|d| d.name).collect::<Vec<_>>().join(" "),
    })
}

/// Build the model of a JEDEC file for a device.
pub fn load(jed: &std::path::Path, device_name: &str, opts: model::Options) -> Result<model::Model> {
    let dev = device(device_name)?;
    let fz = read_jed(jed)?;
    if fz.family != dev.family {
        return Err(Error::FamilyMismatch {
            jed: jed.display().to_string(),
            jed_family: fz.family.to_string(),
            device: dev.name.to_string(),
            device_family: dev.family.to_string(),
        });
    }
    Ok(model::Model::new(dev, &fz.bits, opts))
}
