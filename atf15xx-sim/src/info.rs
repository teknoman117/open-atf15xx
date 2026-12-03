//! Architecture and fuse-map queries for scripts (plain text, one fact per line), so tools in
//! other languages get the tables from the Rust crates instead of a copy:
//! `atf15xx-sim device`, `fuses`, `mc`, `stats`.

use crate::{Error, Result};
use atf15xx_arch::decode::{Decoded, Literal};
use atf15xx_arch::{block_letter, Device, Family, McBit};
use std::fmt::Write;

/// `device P1508C84`: the device record.
///
/// ```text
/// device P1508C84 family 1508 package PLCC84 tt2 f1508plcc84
/// io PIN MC                (every I/O pin)
/// input PIN MC             (input-only pins that reach a macrocell pad)
/// gclk1 PIN / oe1 PIN / gclr PIN / gclk2_oe2 PIN / gclk3 PIN / pd1 PIN / pd2 PIN
/// jtag TDI TMS TCK TDO
/// ```
pub fn device_lines(d: &Device) -> String {
    let mut o = format!("device {} family {} package {} tt2 {}\n", d.name, d.family.number(), d.package, d.tt2_device);
    for (p, m) in d.io_pins() {
        writeln!(o, "io {p} {m}").unwrap();
    }
    for (p, m) in d.input_only_pins() {
        writeln!(o, "input {p} {m}").unwrap();
    }
    for (k, v) in [
        ("gclk1", d.gclk1),
        ("oe1", d.oe1),
        ("gclr", d.gclr),
        ("gclk2_oe2", d.gclk2_oe2),
        ("gclk3", d.gclk3),
        ("pd1", d.pd1),
        ("pd2", d.pd2),
    ] {
        writeln!(o, "{k} {v}").unwrap();
    }
    writeln!(o, "jtag {} {} {} {}", d.jtag.tdi, d.jtag.tms, d.jtag.tck, d.jtag.tdo).unwrap();
    o
}

/// `fuses 1508`: every fuse field of a family and the selectable inputs.
///
/// ```text
/// qf N / blocks N / uim_width N
/// pt ADDR MC PT            (96 fuses)
/// mcbit ADDR MC NAME       (1 fuse)
/// mcfg ADDR BLOCK SA SB    (32 fuses: the labelled macrocell field of bits Sa, Sb of a block)
/// filler ADDR              (16 fuses: an unlabelled field of the macrocell region)
/// uim ADDR BLOCK MUX       (uim_width fuses)
/// goe ADDR N               (uim_width fuses, network N = 1..6)
/// config ADDR / special ADDR / ues ADDR / reserved ADDR LEN
/// uim-input MUX POS NAME   (selecting position POS of mux MUX reads NAME; XXXX = never selected)
/// goe-input N POS NAME
/// ```
pub fn fuse_lines(f: Family) -> String {
    let mut o = format!("qf {}\nblocks {}\nuim_width {}\n", f.fuse_count(), f.blocks(), f.uim_width());
    for mc in 1..=f.macrocells() {
        for pt in 1..=5 {
            writeln!(o, "pt {} {mc} {pt}", f.pt_addr(mc, pt)).unwrap();
        }
    }
    for mc in 1..=f.macrocells() {
        for b in McBit::ALL {
            writeln!(o, "mcbit {} {mc} {}", f.mc_bit_addr(mc, b), b.name()).unwrap();
        }
    }
    for (a, b, [sa, sb]) in f.mc_fields() {
        writeln!(o, "mcfg {a} {} {sa} {sb}", block_letter(b)).unwrap();
    }
    for a in f.mc_filler_fields() {
        writeln!(o, "filler {a}").unwrap();
    }
    for b in 0..f.blocks() {
        for m in 0..40 {
            writeln!(o, "uim {} {} {m}", f.uim_addr(b, m), block_letter(b)).unwrap();
        }
    }
    for n in 1..=6 {
        writeln!(o, "goe {} {n}", f.goe_addr(n)).unwrap();
    }
    let (ra, rn) = f.reserved();
    writeln!(o, "config {}\nspecial {}\nues {}\nreserved {ra} {rn}", f.config_base(), f.special_base(), f.ues_base()).unwrap();
    for m in 0..40 {
        for (i, s) in f.uim_choices(m).iter().enumerate() {
            writeln!(o, "uim-input {m} {i} {}", s.vendor_name()).unwrap();
        }
    }
    for n in 1..=6 {
        for (i, s) in f.goe_choices(n).iter().enumerate() {
            writeln!(o, "goe-input {n} {i} {}", s.vendor_name()).unwrap();
        }
    }
    o
}

/// `mc X.jed -d D --mc 16`: a macrocell's configuration bits and product terms.
pub fn mc_lines(dec: &Decoded, dev: &Device, mc: u16) -> Result<String> {
    let c = dec.macrocells.get(mc as usize - 1).ok_or_else(|| Error::Invalid(format!("no MC{mc} in {}", dev.name)))?;
    let b = (mc as usize - 1) / 16;
    let pin = dev.mc_pin(mc).map_or("-".to_string(), |p| p.to_string());
    let mut o = format!("MC{mc} (block {}, pin {pin}):\n ", block_letter(b));
    for &bit in McBit::ALL.iter() {
        write!(o, " {}={}", bit.name(), u8::from(c.bit(bit))).unwrap();
    }
    o.push('\n');
    for (k, pt) in c.pts.iter().enumerate() {
        match pt {
            None => writeln!(o, "  PT{}: unused", k + 1).unwrap(),
            Some(lits) => {
                let txt: Vec<String> = lits
                    .iter()
                    .map(|l| match *l {
                        Literal::Uim { mux, positive } => {
                            let name = dec.uim[b][mux as usize].map_or(format!("uim{mux}?"), |s| s.vendor_name());
                            format!("{}{name}", if positive { "" } else { "!" })
                        }
                        Literal::Foldback { local } => format!("fold{local}"),
                    })
                    .collect();
                writeln!(o, "  PT{}: {}", k + 1, if txt.is_empty() { "1".into() } else { txt.join(" & ") }).unwrap();
            }
        }
    }
    Ok(o)
}

/// Resource counts of a fitted fuse map, measured the same way whoever fitted it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Macrocells with logic (a product term in the sum, a cascade, or the fast input path).
    pub macrocells: usize,
    /// Macrocells used only to lend a foldback term.
    pub foldback_only: usize,
    pub product_terms: usize,
    pub foldbacks: usize,
    pub cascades: usize,
}

pub fn stats(dec: &Decoded) -> Stats {
    let mut s = Stats::default();
    for c in &dec.macrocells {
        let p = &c.pts;
        let fold = c.bit(McBit::Pt1Mux) && p[0].is_some();
        let logic = p[1..].iter().any(Option::is_some)
            || (p[0].is_some() && !fold)
            || c.bit(McBit::CasMux)
            || (!c.bit(McBit::DMux) && !c.bit(McBit::OMux));
        s.macrocells += usize::from(logic);
        s.foldback_only += usize::from(fold && !logic);
        s.product_terms += p.iter().filter(|x| x.is_some()).count();
        s.foldbacks += usize::from(fold);
        s.cascades += usize::from(c.bit(McBit::CasMux) && p.iter().any(Option::is_some));
    }
    s
}

/// The feature combinations of a fuse map's macrocells, by the rows of spec F2.8 that give them
/// their meaning: `(group, signature)` per macrocell and group that applies to it. The same
/// listing over the vendor's fuse maps, the bench's and our fitter's shows which combinations
/// our fitter writes that only the model vouches for (`tools/fuzzers/fuse-coverage`).
///
/// A group holds the fuses of one circuit of the macrocell, so that a signature is a setting
/// of that circuit and not a product of unrelated settings:
/// `xor` (rows 6, 6a, 7: what reaches the XOR and where its output goes), `dq` (rows 8, 12: the
/// D source and the output and feedback taps), `clk` (rows 9, 10), `arap` (row 11: which
/// resets and presets act), `oe` (rows 13, 14), `fold` (row 3: what else a foldback host is),
/// `cas` (row 5, the lending side: what the macrocell whose sum goes to the cascade is
/// itself) and `casin` (the receiving side).
pub fn combos(dec: &Decoded) -> Vec<(&'static str, String)> {
    let mut out = vec![];
    // what each macrocell hands to the next one's sum: a cascade (`CasMux` = 1 and something in
    // its own sum or coming in from below), or nothing although `CasMux` = 1 and product terms
    // are in use (a foldback host with the idle pattern: its sum is empty)
    let own_sum =
        |c: &atf15xx_arch::decode::MacrocellConfig| (0..5).any(|k| c.pt_use[k] == atf15xx_arch::decode::PtUse::Sum && c.pts[k].is_some());
    let mut gives: Vec<bool> = vec![];
    for (i, c) in dec.macrocells.iter().enumerate() {
        let from_below = i % 16 != 0 && gives[i - 1];
        gives.push(c.bit(McBit::CasMux) && (own_sum(c) || from_below));
    }
    for (i, c) in dec.macrocells.iter().enumerate() {
        let b = |k: McBit| u8::from(c.bit(k));
        let p = |k: usize| u8::from(c.pts[k].is_some());
        let fold = c.bit(McBit::Pt1Mux) && c.pts[0].is_some();
        let fast_in = !c.bit(McBit::DMux) && !c.bit(McBit::OMux);
        let cas_in = i % 16 != 0 && gives[i - 1];
        // next to a macrocell with `CasMux` = 1 that uses product terms and has an empty sum
        let empty_cascade = i % 16 != 0 && !gives[i - 1] && dec.macrocells[i - 1].bit(McBit::CasMux) && dec.macrocells[i - 1].uses_pts();
        let logic = c.pts[1..].iter().any(Option::is_some) || (c.pts[0].is_some() && !fold) || c.bit(McBit::CasMux) || fast_in || cas_in;
        // (an input pin's or an unused pin's macrocell: nothing powered, never driven; the
        // vendor's and our idle pattern has `CasMux` = 1 there)
        let idle =
            c.bit(McBit::PtPowerOff) && !c.bit(McBit::OeMux0) && !c.bit(McBit::OeMux1) && !c.bit(McBit::OeMux2) && !fast_in && !cas_in;
        let logic = logic && !idle;
        if fold {
            out.push((
                "fold",
                format!(
                    "host logic={} XorB={} Pt2Mux={} CasMux={} fast_in={} cas_in={}",
                    u8::from(logic),
                    b(McBit::XorB),
                    b(McBit::Pt2Mux),
                    b(McBit::CasMux),
                    u8::from(fast_in),
                    u8::from(cas_in)
                ),
            ));
        }
        if !logic {
            continue;
        }
        let sum = (0..5).any(|k| c.pt_use[k] == atf15xx_arch::decode::PtUse::Sum && c.pts[k].is_some()) || cas_in;
        // is the register in use (a tap reads Q), and is x read without it
        let reg = !(c.bit(McBit::OMux) && c.bit(McBit::FbMux));
        // (a pin tap counts only when the pin is driven)
        let driven = c.bit(McBit::OeMux0) || c.bit(McBit::OeMux1) || c.bit(McBit::OeMux2);
        let comb = c.bit(McBit::FbMux) || (c.bit(McBit::OMux) && driven);
        if c.bit(McBit::DMux) || comb {
            out.push((
                "xor",
                format!(
                    "XorB={} Pt2Mux={} CasMux={} Invert={} sum={} pt2={} x_to={}{}",
                    b(McBit::XorB),
                    b(McBit::Pt2Mux),
                    b(McBit::CasMux),
                    b(McBit::Invert),
                    u8::from(sum),
                    p(1),
                    if c.bit(McBit::DMux) && reg { "D" } else { "" },
                    if comb { "comb" } else { "" }
                ),
            ));
        }
        // (the storage element's kind only where a tap reads it)
        out.push((
            "dq",
            format!(
                "DMux={} OMux={} FbMux={} Storage={} XorB={} pt2={}",
                b(McBit::DMux),
                b(McBit::OMux),
                b(McBit::FbMux),
                if reg { b(McBit::Storage).to_string() } else { "-".to_string() },
                b(McBit::XorB),
                p(1)
            ),
        ));
        if reg {
            out.push((
                "clk",
                format!(
                    "Storage={} Pt4Mux={} Pt4Func={} Gclk1={} Gclk0={} pt4={}",
                    b(McBit::Storage),
                    b(McBit::Pt4Mux),
                    b(McBit::Pt4Func),
                    b(McBit::Gclk1),
                    b(McBit::Gclk0),
                    p(3)
                ),
            ));
            // row 11: reset by PT3, by GCLR (`GclrMux` = 0), preset by PT5
            out.push((
                "arap",
                format!(
                    "Storage={} reset_pt3={} reset_gclr={} preset_pt5={}",
                    b(McBit::Storage),
                    u8::from(c.bit(McBit::Pt3Mux) && c.pts[2].is_some()),
                    u8::from(!c.bit(McBit::GclrMux)),
                    u8::from(c.bit(McBit::Pt5Mux) && c.bit(McBit::Pt5Func) && c.pts[4].is_some())
                ),
            ));
        }
        // row 13: off, a global network (codes 1 to 6 are one multiplexer), or code 7 with
        // what PT5 is
        let code = (b(McBit::OeMux2), b(McBit::OeMux1), b(McBit::OeMux0));
        out.push((
            "oe",
            match code {
                (0, 0, 0) => "off".to_string(),
                (1, 1, 1) => format!(
                    "code 7 Pt5Func={} Pt5Mux={} pt5={} OpenDrain={} OMux={}",
                    b(McBit::Pt5Func),
                    b(McBit::Pt5Mux),
                    p(4),
                    b(McBit::OpenDrain),
                    b(McBit::OMux)
                ),
                _ => format!("global network OpenDrain={} OMux={}", b(McBit::OpenDrain), b(McBit::OMux)),
            },
        ));
        if c.bit(McBit::CasMux) {
            out.push((
                "cas",
                format!(
                    "lends own_pts={} Pt2Mux={} XorB={} fast_in={} x_to={}{} Invert={} fold={} cas_in={}",
                    u8::from(c.uses_pts()),
                    b(McBit::Pt2Mux),
                    b(McBit::XorB),
                    u8::from(fast_in),
                    if c.bit(McBit::DMux) && reg { "D" } else { "" },
                    if comb { "comb" } else { "" },
                    b(McBit::Invert),
                    u8::from(fold),
                    u8::from(cas_in)
                ),
            ));
        }
        if empty_cascade && logic {
            out.push(("casin", format!("beside a foldback host with CasMux = 1 and an empty sum; own_sum={}", u8::from(own_sum(c)))));
        }
        if cas_in {
            out.push((
                "casin",
                format!(
                    "receives XorB={} Pt2Mux={} Pt1Mux={} CasMux={} own_sum={}",
                    b(McBit::XorB),
                    b(McBit::Pt2Mux),
                    b(McBit::Pt1Mux),
                    b(McBit::CasMux),
                    u8::from(own_sum(c))
                ),
            ));
        }
    }
    out
}

/// `MC16.CasMux=1` -> (fuse address, value).
pub fn parse_setting(f: Family, s: &str) -> Result<(usize, bool)> {
    let bad = || Error::Invalid(format!("bad setting '{s}' (want MC<n>.<Bit>=0|1)"));
    let (lhs, v) = s.split_once('=').ok_or_else(bad)?;
    let (mc, bit) = lhs.strip_prefix("MC").and_then(|r| r.split_once('.')).ok_or_else(bad)?;
    let mc: usize = mc.parse().map_err(|_| bad())?;
    if !(1..=f.macrocells()).contains(&mc) {
        return Err(Error::Invalid(format!("no MC{mc} in the {f}")));
    }
    let b = McBit::ALL
        .into_iter()
        .find(|b| b.name() == bit)
        .ok_or_else(|| Error::Invalid(format!("unknown bit {bit} (known: {})", McBit::ALL.map(|b| b.name()).join(" "))))?;
    let v = match v {
        "0" => false,
        "1" => true,
        _ => return Err(bad()),
    };
    Ok((f.mc_bit_addr(mc, b), v))
}

/// Set fuses of a JEDEC file in place: only digits inside existing `L` fields change, so the layout
/// stays the same; the `C` checksum is recomputed. Fails if a fuse is in no `L` field.
pub fn patch_jed(text: &str, sets: &[(usize, bool)]) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    let mut done = vec![false; sets.len()];
    let mut rest = text;
    // fields are `*`-terminated; patch the L fields
    while let Some(i) = rest.find('*') {
        let (field, tail) = rest.split_at(i + 1);
        let body = &field[..field.len() - 1];
        let t = body.trim_start();
        if let Some(r) = t.strip_prefix('L') {
            let lead = body.len() - t.len();
            let digits: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(a) = digits.parse::<usize>() {
                let (head, bits) = body.split_at(lead + 1 + digits.len());
                let mut k = a;
                let mut nb = String::with_capacity(bits.len());
                for ch in bits.chars() {
                    if ch == '0' || ch == '1' {
                        let mut c = ch;
                        for (j, &(fa, v)) in sets.iter().enumerate() {
                            if fa == k {
                                c = if v { '1' } else { '0' };
                                done[j] = true;
                            }
                        }
                        nb.push(c);
                        k += 1;
                    } else {
                        nb.push(ch);
                    }
                }
                out.push_str(head);
                out.push_str(&nb);
                out.push('*');
                rest = tail;
                continue;
            }
        }
        out.push_str(field);
        rest = tail;
    }
    out.push_str(rest);
    if let Some(j) = done.iter().position(|d| !d) {
        return Err(Error::Invalid(format!("fuse {} is in no L field of the file", sets[j].0)));
    }
    let Some(ci) = find_c_field(&out) else { return Ok(out) };
    let end = out[ci..].find('*').map(|e| ci + e + 1).unwrap();
    // the fuses of the patched text without its (now stale) checksum: the reader verifies a
    // `C` field, so parsing the patched text with the old one in it fails
    let mut unsummed = out.clone();
    unsummed.replace_range(ci..end, "");
    let fz = crate::parse_jed(&unsummed)?;
    let mut sum = 0u32;
    for chunk in fz.bits.chunks(8) {
        sum += chunk.iter().enumerate().map(|(k, &b)| u32::from(b) << k).sum::<u32>();
    }
    out.replace_range(ci..end, &format!("C{:04X}*", sum & 0xffff));
    Ok(out)
}

/// Start of the `C` (checksum) field: a `C` that begins a field (after `*` and whitespace).
fn find_c_field(text: &str) -> Option<usize> {
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(j) = text[i..].find('*') {
        let mut k = i + j + 1;
        while k < b.len() && (b[k] as char).is_whitespace() {
            k += 1;
        }
        if k < b.len() && b[k] == b'C' && b.get(k + 1).is_some_and(|c| c.is_ascii_hexdigit()) {
            return Some(k);
        }
        i = i + j + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `patch_jed` sets the fuses and writes a checksum the reader accepts (2026-11-29: it failed
    /// on every file once the reader verified checksums, "invalid fuse checksum").
    #[test]
    fn patched_jed_reads_back() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../atf15xx-fit/tests/vectors/1502/ft1502_comb_28.jed");
        let raw = std::fs::read(path).unwrap();
        let text: String = raw.iter().map(|&b| b as char).collect();
        let before = crate::parse_jed(&text).unwrap();
        let (a, v) = parse_setting(atf15xx_arch::Family::F1502, "MC1.Invert=1").unwrap();
        let flip = !before.bits[a];
        let (a, v) = if before.bits[a] == v { (a, flip) } else { (a, v) };
        let patched = patch_jed(&text, &[(a, v)]).unwrap();
        let after = crate::parse_jed(&patched).unwrap();
        assert_eq!(after.bits[a], v);
        let changed: Vec<usize> = (0..before.bits.len()).filter(|&k| before.bits[k] != after.bits[k]).collect();
        assert_eq!(changed, vec![a]);
    }
}
