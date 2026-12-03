//! The configuration text form (spec C2): a TOML document that lists what differs from the
//! vendor's empty-design image, with comments that name the pins and the routed signals.

use super::model::{Config, Field, Kind, Lit, Macrocell, Pt, Sel, GLOBAL_FIELDS, MC_FIELDS};
use crate::{block_letter, part, ConfigBit, Family, Source};
use std::fmt::Write as _;

/// The `format` value of this version of the text form.
pub const FORMAT: &str = "atf15xx-config/1";

/// A text form that cannot be read: the TOML key path (`mc.12.oe_mux`) and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct TextError(pub String);

fn terr<T>(m: impl Into<String>) -> Result<T, TextError> {
    Err(TextError(m.into()))
}

// ---------------------------------------------------------------- names

/// The text name of a selector input: `MC12.fb`, `MC12.pad`, `GND`, `GCLK1`, `GCLR`, `OE1`, `OE2`.
pub fn source_name(s: Source) -> String {
    match s {
        Source::Pad(m) => format!("MC{m}.pad"),
        Source::Fb(m) => format!("MC{m}.fb"),
        Source::Gnd => "GND".into(),
        Source::Gclk1 => "GCLK1".into(),
        Source::Gclr => "GCLR".into(),
        Source::Oe1 => "OE1".into(),
        Source::Oe2 => "OE2".into(),
        Source::None => "none".into(),
    }
}

/// Read a selector input name: the [`source_name`] form or the vendor's (`C44fb`, `A3p`, `GCLK`).
pub fn parse_source(s: &str) -> Option<Source> {
    if let Some(rest) = s.strip_prefix("MC") {
        let (n, kind) = rest.split_once('.')?;
        let n: u16 = n.parse().ok()?;
        return match kind {
            "pad" => Some(Source::Pad(n)),
            "fb" => Some(Source::Fb(n)),
            _ => None,
        };
    }
    match s {
        "GCLK1" => Some(Source::Gclk1),
        _ => Source::parse(s).filter(|x| *x != Source::None),
    }
}

/// The text of a selector field: a source name, `#i` (entry `i`, when the table has no unique
/// name for it), or `raw:<fuses>` (several entries selected; fuse 0 first).
pub fn sel_text(raw: u32, w: usize, choices: &[Source]) -> Option<String> {
    match Sel::of_raw(raw, w) {
        Sel::Unused => None,
        Sel::Entry(i) => {
            let s = choices.get(i).copied().unwrap_or(Source::None);
            if s != Source::None && choices.iter().filter(|&&x| x == s).count() == 1 {
                Some(source_name(s))
            } else {
                Some(format!("#{i}"))
            }
        }
        Sel::Raw(r) => Some(format!("raw:{}", (0..w).map(|i| if r >> i & 1 == 1 { '1' } else { '0' }).collect::<String>())),
    }
}

fn parse_sel(s: &str, w: usize, choices: &[Source], at: &str) -> Result<u32, TextError> {
    if s == "unused" {
        return Ok(Sel::Unused.raw(w));
    }
    if let Some(bits) = s.strip_prefix("raw:") {
        if bits.len() != w || !bits.chars().all(|c| c == '0' || c == '1') {
            return terr(format!("{at}: raw selector needs {w} characters 0/1"));
        }
        return Ok(bits.chars().enumerate().fold(0, |v, (i, c)| v | u32::from(c == '1') << i));
    }
    if let Some(i) = s.strip_prefix('#') {
        let i: usize = i.parse().map_err(|_| TextError(format!("{at}: bad entry '{s}'")))?;
        if i >= w {
            return terr(format!("{at}: entry {i} out of range (width {w})"));
        }
        return Ok(Sel::Entry(i).raw(w));
    }
    let src = parse_source(s).ok_or_else(|| TextError(format!("{at}: unknown source '{s}'")))?;
    let pos: Vec<usize> = choices.iter().enumerate().filter(|(_, &x)| x == src).map(|(i, _)| i).collect();
    match pos.as_slice() {
        [i] => Ok(Sel::Entry(*i).raw(w)),
        [] => terr(format!("{at}: this selector cannot reach {s}")),
        _ => terr(format!("{at}: {s} is at several entries; write #i")),
    }
}

/// The text of a product term: `all` (every column: the unused row, value 0), `1` (no column),
/// or literals `fold3`, `uim5`, `!uim5` joined by ` & `.
pub fn pt_text(f: Family, p: Pt) -> String {
    if p == Pt::ALL {
        return "all".into();
    }
    if p == Pt::ONE {
        return "1".into();
    }
    p.lits(f)
        .iter()
        .map(|l| match l {
            Lit::Fold(k) => format!("fold{k}"),
            Lit::Uim { mux, positive: true } => format!("uim{mux}"),
            Lit::Uim { mux, positive: false } => format!("!uim{mux}"),
        })
        .collect::<Vec<_>>()
        .join(" & ")
}

/// A literal of a product term as written: a resolved one, or a source name to route through
/// the block's UIM (spec C2.2).
#[derive(Clone, Debug)]
enum Written {
    Lit(Lit),
    Source { src: Source, positive: bool },
}

/// Read a product term, source names kept (`None`: `all`).
fn parse_pt_written(s: &str) -> Result<Option<Vec<Written>>, String> {
    match s.trim() {
        "all" => return Ok(None),
        "1" => return Ok(Some(vec![])),
        _ => {}
    }
    let mut lits = vec![];
    for t in s.split('&').map(str::trim) {
        let (neg, body) = match t.strip_prefix('!') {
            Some(b) => (true, b.trim()),
            None => (false, t),
        };
        let lit = if let Some(n) = body.strip_prefix("fold") {
            let k: u8 = n.parse().map_err(|_| format!("bad literal '{t}'"))?;
            if neg || k >= 16 {
                return Err(format!("bad foldback literal '{t}' (fold0..fold15, no complement)"));
            }
            Written::Lit(Lit::Fold(k))
        } else if let Some(n) = body.strip_prefix("uim") {
            let m: u8 = n.parse().map_err(|_| format!("bad literal '{t}'"))?;
            if m >= 40 {
                return Err(format!("bad literal '{t}' (uim0..uim39)"));
            }
            Written::Lit(Lit::Uim { mux: m, positive: !neg })
        } else if let Some(src) = parse_source(body) {
            Written::Source { src, positive: !neg }
        } else {
            return Err(format!("bad literal '{t}' (fold<n>, uim<n>, !uim<n>, or a source such as MC5.pad)"));
        };
        lits.push(lit);
    }
    Ok(Some(lits))
}

fn pt_of(f: Family, lits: Option<Vec<Lit>>) -> Pt {
    match lits {
        None => Pt::ALL,
        Some(l) => Pt::from_lits(f, &l),
    }
}

/// Read a product term ([`pt_text`] syntax). Source-named literals (C2.2) need the block's UIM
/// and are read by [`parse`] only.
pub fn parse_pt(f: Family, s: &str) -> Result<Pt, String> {
    let lits = parse_pt_written(s)?
        .map(|ls| {
            ls.into_iter()
                .map(|w| match w {
                    Written::Lit(l) => Ok(l),
                    Written::Source { .. } => Err(format!("'{s}': a source-named literal needs the block's UIM (the text form)")),
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    Ok(pt_of(f, lits))
}

/// Route the source-named literals of the product terms `pts` (`(mc, k, key path, literals)`,
/// in macrocell and PT order) through their blocks' UIM (spec C2.2): a source a mux already
/// selects takes the lowest such mux; the others get unused muxes that reach them, as a
/// maximum bipartite matching (augmenting paths, sources in order of first use, muxes in
/// ascending order), so that one literal's choice never blocks another's.
fn route_sources(c: &mut Config, pts: Vec<(usize, usize, String, Option<Vec<Written>>)>) -> Result<(), TextError> {
    let f = c.family;
    for b in 0..f.blocks() {
        let mine: Vec<&(usize, usize, String, Option<Vec<Written>>)> = pts.iter().filter(|p| (p.0 - 1) / 16 == b).collect();
        let mut need: Vec<(Source, &str)> = vec![];
        for (_, _, at, lits) in &mine {
            for w in lits.iter().flatten() {
                if let Written::Source { src, .. } = w {
                    let selected = (0..40).any(|m| c.uim_source(b, m) == Some(*src));
                    if !selected && !need.iter().any(|(s, _)| s == src) {
                        need.push((*src, at));
                    }
                }
            }
        }
        let cand: Vec<Vec<usize>> = need
            .iter()
            .map(|(s, _)| (0..40).filter(|&m| c.uim_sel(b, m) == Sel::Unused && f.uim_choices(m).contains(s)).collect())
            .collect();
        fn augment(i: usize, cand: &[Vec<usize>], seen: &mut [bool], owner: &mut [Option<usize>]) -> bool {
            for &m in &cand[i] {
                if !seen[m] {
                    seen[m] = true;
                    if owner[m].is_none_or(|j| augment(j, cand, seen, owner)) {
                        owner[m] = Some(i);
                        return true;
                    }
                }
            }
            false
        }
        let mut owner: Vec<Option<usize>> = vec![None; 40];
        for (i, &(s, at)) in need.iter().enumerate() {
            if !augment(i, &cand, &mut [false; 40], &mut owner) {
                return terr(format!(
                    "{at}: no unused UIM mux of block {} can take {} (with the other sources of the block)",
                    block_letter(b),
                    source_name(s)
                ));
            }
        }
        for (m, o) in owner.iter().enumerate() {
            if let Some(i) = o {
                c.set_uim(b, m, Some(need[*i].0)).expect("a mux that reaches the source");
            }
        }
    }
    for (mc, k, _, lits) in pts {
        let b = (mc - 1) / 16;
        let lits = lits.map(|ls| {
            ls.into_iter()
                .map(|w| match w {
                    Written::Lit(l) => l,
                    Written::Source { src, positive } => {
                        let mux = (0..40).find(|&m| c.uim_source(b, m) == Some(src)).expect("routed above") as u8;
                        Lit::Uim { mux, positive }
                    }
                })
                .collect::<Vec<_>>()
        });
        c.mc_mut(mc).pts[k - 1] = pt_of(f, lits);
    }
    Ok(())
}

// ---------------------------------------------------------------- entries

/// One line of the text form: section, key, value (TOML syntax), comment, and whether the value
/// is the field's default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub section: String,
    pub key: String,
    pub value: String,
    pub comment: Option<String>,
    pub default: bool,
}

fn value_of<B>(f: &Field<B>, code: u8) -> String {
    match f.kind {
        Kind::Enum(_) => format!("\"{}\"", f.name_of(code)),
        Kind::Bool { .. } => f.name_of(code),
        Kind::Raw => code.to_string(),
    }
}

/// The header comment of macrocell `mc`'s section: block, local index, pin, and what the
/// macrocell does (`decode::MacrocellConfig::summary`, from the decoded fuses `d`).
fn mc_header(c: &Config, d: &crate::decode::Decoded, mc: usize) -> String {
    let (b, l) = ((mc - 1) / 16, (mc - 1) % 16);
    let pin = c.device.and_then(|d| d.mc_pin(mc as u16));
    let at = pin.map_or(String::from("buried"), |p| format!("pin {p}"));
    let what = d.macrocells[mc - 1].summary(pin.is_some());
    format!("block {}, local {l}, {at}: {what}", block_letter(b))
}

/// The routed names of a product term's literals (comment), when every mux is selected.
fn pt_comment(c: &Config, mc: usize, p: Pt) -> Option<String> {
    if p == Pt::ALL || p == Pt::ONE {
        return None;
    }
    let f = c.family;
    let b = (mc - 1) / 16;
    let mut out = vec![];
    for l in p.lits(f) {
        out.push(match l {
            Lit::Fold(k) => format!("fold(MC{})", b * 16 + k as usize + 1),
            Lit::Uim { mux, positive } => {
                let s = c.uim_source(b, mux as usize)?;
                format!("{}{}", if positive { "" } else { "!" }, source_name(s))
            }
        });
    }
    Some(out.join(" & "))
}

/// Every field of the configuration as text entries, in canonical order. With `all`, default
/// values and unused resources are included too (for listings and diffs).
pub fn entries(c: &Config, all: bool) -> Vec<Entry> {
    let f = c.family;
    let w = f.uim_width();
    let mut v = vec![];
    let mut push = |section: String, key: String, value: String, comment: Option<String>, default: bool| {
        if all || !default {
            v.push(Entry { section, key, value, comment, default });
        }
    };
    push(String::new(), "format".into(), format!("\"{FORMAT}\""), None, false);
    push(String::new(), "family".into(), format!("\"{}\"", f.chip_name()), None, false);
    if let Some(d) = c.device {
        push(
            String::new(),
            "device".into(),
            format!("\"{}-{}\"", f.chip_name(), d.package),
            Some(format!("fitter name {}", d.name)),
            false,
        );
    }
    push(String::new(), "security".into(), c.security.to_string(), None, false);
    for fd in GLOBAL_FIELDS {
        let code = c.global_code(fd);
        // the named global fields are always written; the raw ones only when they differ
        let default = matches!(fd.kind, Kind::Raw) && code == fd.default;
        push("global".into(), fd.key.into(), value_of(fd, code), None, default);
    }
    push("global".into(), "ues".into(), format!("0x{:04X}", c.ues), None, false);
    for n in 1..=6 {
        let sec = format!("goe.{n}");
        let src = sel_text(c.goe[n - 1], w, f.goe_choices(n));
        push(sec.clone(), "source".into(), format!("\"{}\"", src.clone().unwrap_or("unused".into())), None, src.is_none());
        let inv = !c.cfg(ConfigBit::GoeInvert(n as u8));
        push(sec, "inverted".into(), inv.to_string(), None, !inv);
    }
    for b in 0..f.blocks() {
        for m in 0..40 {
            let src = sel_text(c.uim[b][m], w, f.uim_choices(m));
            push(
                format!("uim.{}", block_letter(b)),
                m.to_string(),
                format!("\"{}\"", src.clone().unwrap_or("unused".into())),
                None,
                src.is_none(),
            );
        }
    }
    let unused = Macrocell::unused();
    for mc in 1..=f.macrocells() {
        let m = c.mc(mc);
        let sec = format!("mc.{mc}");
        for k in 0..5 {
            let p = m.pts[k];
            push(sec.clone(), format!("pt{}", k + 1), format!("\"{}\"", pt_text(f, p)), pt_comment(c, mc, p), p == unused.pts[k]);
        }
        for fd in MC_FIELDS {
            let code = m.code(fd);
            push(sec.clone(), fd.key.into(), value_of(fd, code), None, code == fd.default);
        }
    }
    let n_res = f.reserved().1;
    for (i, &x) in c.fillers.iter().enumerate() {
        push("raw".into(), format!("filler{i}"), format!("0x{x:04X}"), None, x == 0xffff);
    }
    push("raw".into(), "reserved".into(), format!("0b{:0n$b}", c.reserved, n = n_res), None, c.reserved == 0);
    v
}

/// The canonical text form (spec C2.2): defaults omitted, sections in order, a comment line per
/// macrocell section.
pub fn write(c: &Config) -> String {
    write_entries(c, &entries(c, false))
}

/// The text form with every field, defaults included.
pub fn write_all(c: &Config) -> String {
    write_entries(c, &entries(c, true))
}

fn write_entries(c: &Config, es: &[Entry]) -> String {
    let mut o = String::new();
    writeln!(o, "# {} configuration, open-atf150x {} (spec docs/architecture/config/)", c.family.chip_name(), env!("CARGO_PKG_VERSION"))
        .unwrap();
    writeln!(o, "# fields not listed are at their default (the vendor's unused / empty-design value)").unwrap();
    let mut section = String::new();
    let decoded = crate::decode::decode(c.family, &c.to_fuses().bits);
    for e in es {
        if e.section != section {
            section = e.section.clone();
            let head = match section.strip_prefix("mc.") {
                Some(n) => format!("[{section}]  # {}", mc_header(c, &decoded, n.parse().unwrap())),
                None => format!("[{section}]"),
            };
            writeln!(o, "\n{head}").unwrap();
        }
        match &e.comment {
            Some(cm) => writeln!(o, "{} = {}  # {cm}", e.key, e.value).unwrap(),
            None => writeln!(o, "{} = {}", e.key, e.value).unwrap(),
        }
    }
    o
}

// ---------------------------------------------------------------- reader

fn table<'a>(v: &'a toml::Value, at: &str) -> Result<&'a toml::Table, TextError> {
    v.as_table().ok_or_else(|| TextError(format!("{at}: expected a table")))
}

fn code_from<B>(fd: &Field<B>, v: &toml::Value, at: &str) -> Result<u8, TextError> {
    let max = (1u16 << fd.width()) - 1;
    match (fd.kind, v) {
        (Kind::Enum(names), toml::Value::String(s)) => names
            .iter()
            .find(|x| x.0 == s)
            .map(|x| x.1)
            .ok_or_else(|| TextError(format!("{at}: '{s}' is not one of {}", names.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")))),
        (Kind::Bool { on }, toml::Value::Boolean(b)) => Ok(if *b { on } else { on ^ max as u8 }),
        (Kind::Raw | Kind::Enum(_), toml::Value::Integer(i)) if (0..=i64::from(max)).contains(i) => Ok(*i as u8),
        _ => terr(format!("{at}: wrong value type")),
    }
}

fn int(v: &toml::Value, max: i64, at: &str) -> Result<i64, TextError> {
    match v.as_integer() {
        Some(i) if (0..=max).contains(&i) => Ok(i),
        _ => terr(format!("{at}: expected an integer 0..={max}")),
    }
}

fn string<'a>(v: &'a toml::Value, at: &str) -> Result<&'a str, TextError> {
    v.as_str().ok_or_else(|| TextError(format!("{at}: expected a string")))
}

/// Read the text form (spec C2). Every field not given takes its default.
pub fn parse(text: &str) -> Result<Config, TextError> {
    let doc: toml::Table = text.parse().map_err(|e: toml::de::Error| TextError(format!("TOML: {}", e.message())))?;
    match doc.get("format").and_then(|v| v.as_str()) {
        Some(FORMAT) => {}
        Some(other) => return terr(format!("format: '{other}' is not '{FORMAT}'")),
        None => return terr(format!("format: missing (expected \"{FORMAT}\")")),
    }
    let fam = string(doc.get("family").ok_or_else(|| TextError("family: missing".into()))?, "family")?;
    let family = Family::ALL
        .into_iter()
        .find(|f| f.chip_name().eq_ignore_ascii_case(fam) || f.number() == fam)
        .ok_or_else(|| TextError(format!("family: unknown '{fam}' (ATF1502AS, ATF1504AS, ATF1508AS)")))?;
    let mut c = Config::new(family);
    let w = family.uim_width();
    let mut pts = vec![];
    for (k, v) in &doc {
        match k.as_str() {
            "format" | "family" => {}
            "device" => {
                let p = part::parse(string(v, "device")?).map_err(|e| TextError(format!("device: {e}")))?;
                if p.device.family != family {
                    return terr(format!("device: {} is not an {}", p.device.name, family.chip_name()));
                }
                c.device = Some(p.device);
            }
            "security" => c.security = v.as_bool().ok_or_else(|| TextError("security: expected true/false".into()))?,
            "global" => {
                for (gk, gv) in table(v, "global")? {
                    let at = format!("global.{gk}");
                    if gk == "ues" {
                        c.ues = int(gv, 0xffff, &at)? as u16;
                    } else if let Some(fd) = GLOBAL_FIELDS.iter().find(|f| f.key == gk) {
                        let code = code_from(fd, gv, &at)?;
                        c.set_global_code(fd, code);
                    } else {
                        return terr(format!("{at}: unknown key"));
                    }
                }
            }
            "goe" => {
                for (n, t) in table(v, "goe")? {
                    let at = format!("goe.{n}");
                    let n: usize =
                        n.parse().ok().filter(|n| (1..=6).contains(n)).ok_or_else(|| TextError(format!("{at}: networks are 1..6")))?;
                    for (gk, gv) in table(t, &at)? {
                        match gk.as_str() {
                            "source" => c.goe[n - 1] = parse_sel(string(gv, &at)?, w, family.goe_choices(n), &format!("{at}.source"))?,
                            "inverted" => c.set_cfg(
                                ConfigBit::GoeInvert(n as u8),
                                !gv.as_bool().ok_or_else(|| TextError(format!("{at}.inverted: expected true/false")))?,
                            ),
                            _ => return terr(format!("{at}.{gk}: unknown key")),
                        }
                    }
                }
            }
            "uim" => {
                for (bl, t) in table(v, "uim")? {
                    let at = format!("uim.{bl}");
                    let b = (0..family.blocks())
                        .find(|&b| block_letter(b).to_string() == *bl)
                        .ok_or_else(|| TextError(format!("{at}: no such block")))?;
                    for (m, sv) in table(t, &at)? {
                        let mat = format!("{at}.{m}");
                        let m: usize = m.parse().ok().filter(|m| *m < 40).ok_or_else(|| TextError(format!("{mat}: muxes are 0..39")))?;
                        c.uim[b][m] = parse_sel(string(sv, &mat)?, w, family.uim_choices(m), &mat)?;
                    }
                }
            }
            "mc" => {
                for (n, t) in table(v, "mc")? {
                    let at = format!("mc.{n}");
                    let mc: usize = n
                        .parse()
                        .ok()
                        .filter(|m| (1..=family.macrocells()).contains(m))
                        .ok_or_else(|| TextError(format!("{at}: macrocells are 1..{}", family.macrocells())))?;
                    for (fk, fv) in table(t, &at)? {
                        let fat = format!("{at}.{fk}");
                        if let Some(k) = fk.strip_prefix("pt").and_then(|k| k.parse::<usize>().ok()).filter(|k| (1..=5).contains(k)) {
                            let lits = parse_pt_written(string(fv, &fat)?).map_err(|e| TextError(format!("{fat}: {e}")))?;
                            pts.push((mc, k, fat, lits));
                        } else if let Some(fd) = MC_FIELDS.iter().find(|f| f.key == fk) {
                            let code = code_from(fd, fv, &fat)?;
                            c.mc_mut(mc).set_code(fd, code);
                        } else {
                            return terr(format!("{fat}: unknown key"));
                        }
                    }
                }
            }
            "raw" => {
                for (rk, rv) in table(v, "raw")? {
                    let at = format!("raw.{rk}");
                    if rk == "reserved" {
                        c.reserved = int(rv, (1 << family.reserved().1) - 1, &at)? as u8;
                    } else if let Some(i) = rk.strip_prefix("filler").and_then(|i| i.parse::<usize>().ok()).filter(|&i| i < c.fillers.len())
                    {
                        c.fillers[i] = int(rv, 0xffff, &at)? as u16;
                    } else {
                        return terr(format!("{at}: unknown key"));
                    }
                }
            }
            _ => return terr(format!("{k}: unknown key")),
        }
    }
    pts.sort_by_key(|p| (p.0, p.1));
    route_sources(&mut c, pts)?;
    Ok(c)
}

/// The differences between two configurations of the same family: `(key path, a, b)`, in
/// canonical order (a field present on one side only is compared with `-`).
pub fn diff(a: &Config, b: &Config) -> Vec<(String, String, String)> {
    let path = |e: &Entry| if e.section.is_empty() { e.key.clone() } else { format!("{}.{}", e.section, e.key) };
    let eb: std::collections::BTreeMap<String, String> = entries(b, true).iter().map(|e| (path(e), e.value.clone())).collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut out = vec![];
    for e in entries(a, true) {
        let p = path(&e);
        let other = eb.get(&p).cloned().unwrap_or_else(|| "-".into());
        if other != e.value {
            out.push((p.clone(), e.value.clone(), other));
        }
        seen.insert(p);
    }
    for e in entries(b, true) {
        let p = path(&e);
        if !seen.contains(&p) {
            out.push((p, "-".into(), e.value));
        }
    }
    out
}
