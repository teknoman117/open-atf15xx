//! JEDEC files (JESD3-C): the reader for any ATF150x fuse file (ours, the vendor fitters',
//! ATMISP's) and the writer in our own layout (spec F5.0).

use crate::fuses::Fuses;
use crate::{block_letter, Family};
use std::fmt::Write as _;

/// A JEDEC file that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JedError {
    #[error("JEDEC: {0}")]
    Syntax(String),
    #[error("QF{0} is not an ATF1502AS/1504AS/1508AS fuse count")]
    FuseCount(usize),
}

/// Read a JEDEC file with the `jedec` crate: STX, `*`-terminated fields, ETX and the file
/// checksum; `QF` gives the fuse count (and so the family), `F` the default, `L` fields set fuses,
/// and a `C` fuse checksum and a non-zero file checksum must be right. ATMISP's own reader quirks
/// are `atf15xx-tool`'s business (`isp::jedec`).
pub fn read_bytes(raw: &[u8]) -> Result<Fuses, JedError> {
    let quirks = jedec::Quirks::new();
    let read = |b: &[u8]| {
        jedec::JEDECFile::from_bytes(b, &quirks).map(|j| (j.f.iter().map(|b| *b).collect::<Vec<bool>>(), j.secure_fuse == Some(true)))
    };
    let (bits, security) = match read(raw) {
        Ok(x) => x,
        // jedec 0.1.0 allocates the fuse array at the first `L` field, so a file that is only
        // `QF` + `F` (every fuse at the default) fails with MissingF: read a copy with a no-op
        // `L0` (fuse 0 at the default) and the file checksum waived (candidate upstream fix)
        Err(jedec::JedParserError::MissingF) => match default_only_copy(raw) {
            Some(copy) => read(&copy).map_err(|e| JedError::Syntax(e.to_string()))?,
            None => return Err(JedError::Syntax(jedec::JedParserError::MissingF.to_string())),
        },
        Err(e) => return Err(JedError::Syntax(e.to_string())),
    };
    let qf = bits.len();
    let family = Family::ALL.into_iter().find(|f| f.fuse_count() == qf).ok_or(JedError::FuseCount(qf))?;
    Ok(Fuses { family, bits, security })
}

/// For a JEDEC file with an `F` default and no `L` field: a copy with `L0 <default>` after the `F`
/// field and the file checksum set to `0000` (see [`read_bytes`]).
fn default_only_copy(raw: &[u8]) -> Option<Vec<u8>> {
    let stx = raw.iter().position(|&b| b == 0x02)?;
    let etx = stx + raw[stx..].iter().position(|&b| b == 0x03)?;
    let body = &raw[stx + 1..etx];
    let fields: Vec<&[u8]> = body.split(|&b| b == b'*').collect();
    let is_field = |f: &[u8], c: u8| f.iter().find(|b| !b.is_ascii_whitespace()) == Some(&c);
    if fields.iter().skip(1).any(|f| is_field(f, b'L')) {
        return None;
    }
    let fi = fields.iter().skip(1).position(|f| is_field(f, b'F'))? + 1;
    let default = *fields[fi].iter().rev().find(|b| !b.is_ascii_whitespace())?;
    let mut out = raw[..=stx].to_vec();
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            out.push(b'*');
        }
        out.extend_from_slice(f);
        if i == fi {
            out.extend_from_slice(b"*L0 ");
            out.push(default);
        }
    }
    out.extend_from_slice(b"\x030000");
    Some(out)
}

/// [`read_bytes`] of a file read as text (each character one byte).
pub fn read_str(text: &str) -> Result<Fuses, JedError> {
    let raw: Vec<u8> = text.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect();
    read_bytes(&raw)
}

/// The fuse-map items in address order: `(address, length, label)`; they partition the array.
pub fn items(f: Family) -> Vec<(usize, usize, String)> {
    let mut items: Vec<(usize, usize, String)> = vec![];
    for mc in 1..=f.macrocells() {
        for pt in 1..=5 {
            items.push((f.pt_addr(mc, pt), 96, format!("MC{mc} PT{pt}")));
        }
    }
    for (a, b, _) in f.mc_fields() {
        items.push((a, 32, format!("block {} macrocell configuration", block_letter(b))));
    }
    for a in f.mc_filler_fields() {
        items.push((a, 16, "macrocell configuration (unused)".into()));
    }
    for b in 0..f.blocks() {
        for m in 0..40 {
            items.push((f.uim_addr(b, m), f.uim_width(), format!("block {} UIM mux {m}", block_letter(b))));
        }
    }
    for n in 1..=6 {
        items.push((f.goe_addr(n), f.uim_width(), format!("global OE {n}")));
    }
    items.push((f.config_base(), 32, "device configuration".into()));
    items.push((f.special_base(), 4, "JTAG special bits".into()));
    items.push((f.ues_base(), 16, "user electronic signature".into()));
    let (r, n) = f.reserved();
    items.push((r, n, "reserved".into()));
    items.sort();
    items
}

/// Write the fuse array as a JEDEC file (JESD3-C) in our layout (spec F5.0): one `L` field per
/// fuse-map item ([`items`]), in address order, each followed by an `N` (note) field naming it.
/// Every fuse is written explicitly; every field stays under 200 bytes (ATMISP's reader limit,
/// spec §3.3). `created` is a free-form date for the header, `pin_count` the `QP` field.
pub fn write(fz: &Fuses, created: &str, pin_count: u16) -> String {
    let f = fz.family;
    let items = items(f);
    debug_assert_eq!(items.iter().map(|i| i.1).sum::<usize>(), f.fuse_count());
    let crlf = "\r\n";
    let mut o = String::new();
    write!(o, "\x02JEDEC fuse map for {}, written by open-atf150x {}{crlf}", f.chip_name(), env!("CARGO_PKG_VERSION")).unwrap();
    write!(o, "Created: {created}*{crlf}").unwrap();
    write!(o, "QF{}* QP{pin_count}* F0* G{}*{crlf}", f.fuse_count(), u8::from(fz.security)).unwrap();
    for (a, len, label) in items {
        write!(o, "L{a:05} {}* N {label}*{crlf}", fz.range_str(a, len)).unwrap();
    }
    write!(o, "C{:04X}*{crlf}\x030000{crlf}", fz.checksum()).unwrap();
    o
}

/// The date of a JED: `Created on:` (vendor files) or `Created:` (ours), if present.
pub fn created_on(text: &str) -> Option<&str> {
    let (i, end) = match text.find("Created on: ") {
        Some(i) => (i + 12, &['\r', '\n'][..]),
        None => (text.find("Created: ")? + 9, &['*', '\r', '\n'][..]),
    };
    let e = text[i..].find(end)? + i;
    Some(&text[i..e])
}

/// `QP` pin count of a JED.
pub fn pin_count(text: &str) -> Option<u16> {
    let i = text.find("QP")? + 2;
    text[i..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}
