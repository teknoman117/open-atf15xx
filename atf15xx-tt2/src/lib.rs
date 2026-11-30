//! The CUPL `.tt2` format: a Berkeley PLA (espresso) file with CUPL `#$` header lines and
//! dotted signal suffixes, the input of the ATF150x fitters (`fit1502`/`fit1504`/`fit1508`).
//!
//! The format is specified in `docs/architecture/fitter/03-tt2-format.md` (F3). This crate is
//! its canonical implementation:
//!
//! * [`Tt2::parse`] / [`Tt2::parse_bytes`]: the reader (CRLF or LF, Latin-1 bytes);
//! * [`Tt2::to_bytes`] / `Display`: the canonical writer. It writes CUPL's own layout (F3.6), so
//!   for every file CUPL 5.0a wrote, `write(parse(file)) == file` byte for byte;
//! * [`Tt2::check`]: the semantic rules (F3.5) a fitter relies on, as a list of [`Problem`]s;
//! * [`Tt2::new`] and the `add_*` methods: building a file (e.g. from a netlist).
//!
//! ```
//! use atf15xx_tt2::{Bit, Label, Tt2};
//! let mut t = Tt2::new("f1504plcc44", "demo");
//! t.add_pin("A", Some(4));
//! t.add_pin("B", None);
//! t.add_pin("Y", Some(12));
//! let a = t.add_input(Label::parse("A"));
//! let b = t.add_input(Label::parse("B"));
//! let y = t.add_output(Label::parse("Y"));
//! t.add_product(&[(a, true), (b, true)], &[y]);
//! assert!(t.check().iter().all(|p| !p.is_error()));
//! let again = Tt2::parse(&t.to_string()).unwrap();
//! assert_eq!(again, t);
//! assert_eq!(again.cubes[0].inputs, vec![Bit::One, Bit::One]);
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A whole `.tt2` file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tt2 {
    /// The lines before the PLA body (`#$` headers and `#` comments), in file order.
    pub header: Vec<Header>,
    /// `.type` (CUPL writes `f`); `None` when the file has no `.type` line.
    pub pla_type: Option<String>,
    /// `.ilb`: one label per input column.
    pub inputs: Vec<Label>,
    /// `.ob`: one label per output column.
    pub outputs: Vec<Label>,
    /// `.phase`: one flag per output (`true` = `1`); `None` when the file has no `.phase` line.
    pub phase: Option<Vec<bool>>,
    /// The product terms, in file order.
    pub cubes: Vec<Cube>,
}

/// One line of the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Header {
    /// `#$ TOOL <text>`
    Tool(String),
    /// `#$ TITLE  <text>`
    Title(String),
    /// `#$ MODULE  <text>`
    Module(String),
    /// `#$ JEDECFILE  <text>`
    JedecFile(String),
    /// `#$ DEVICE  <CUPL device name>`
    Device(String),
    /// `#$ PROPERTY <text>`, e.g. `ATMEL JTAG = OFF`
    Property(String),
    /// `#$ PINS  <n> <decl>…`
    Pins(Vec<Decl>),
    /// `#$ NODES <n> <decl>…`
    Nodes(Vec<Decl>),
    /// `#<text>`: a comment; `text` is everything after the `#` (CUPL's `#` alone is `""`).
    Comment(String),
    /// Any other `#$ <KEY> <value>` line.
    Other { key: String, value: String },
}

/// A pin or node declaration in `#$ PINS` / `#$ NODES`: `name±[:number]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decl {
    pub name: String,
    /// `-`: declared active low in the CUPL source (informational; the logic in the body is
    /// already in the polarity of the output labels).
    pub active_low: bool,
    /// Pin number (`PINS`) or node number (`NODES`: `6nn` = feedback node of MC nn, `3nn` =
    /// foldback node); `None` = not constrained.
    pub number: Option<u16>,
}

/// A signal label in `.ilb` or `.ob`: `name[.SUFFIX][-]`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Label {
    pub name: String,
    pub suffix: Option<Suffix>,
    /// Trailing `-` (outputs only): the function is given active low, so the register or pin
    /// gets its complement.
    pub active_low: bool,
}

/// The dotted suffix of a label (F3.4).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Suffix {
    /// `.Q` (input): register output of the signal.
    Q,
    /// `.PIN` (input): the pad of an output.
    Pin,
    /// `.dfb`, `.tfb`, `.lfb` (input): CUPL's "registered / T registered / latched feedback path
    /// selection", the storage element's output; on the ATF15xx the same as `.Q`. CUPL writes
    /// them in lower case.
    Dfb,
    Tfb,
    Lfb,
    /// `.D` (output): D flip-flop input.
    D,
    /// `.REG` (output): D flip-flop input (CUPL's spelling for a registered output).
    Reg,
    /// `.T` (output): T flip-flop input.
    T,
    /// `.L` (output): latch data.
    L,
    /// `.C` (output): clock.
    C,
    /// `.CK` (output): clock (alternative spelling).
    Ck,
    /// `.LE` (output): latch enable.
    Le,
    /// `.CE` (output): clock enable.
    Ce,
    /// `.AR` (output): asynchronous reset.
    Ar,
    /// `.AP` (output): asynchronous preset.
    Ap,
    /// `.OE` (output): output enable.
    Oe,
    /// `.P` (output): synchronous preset (CUPL's `.SP`): at the clock edge the register becomes 1.
    P,
    /// Any other suffix, as written (not understood by the fitters).
    Other(String),
}

/// What an output label defines (F3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// The signal's logic: `X` (combinatorial), `.D`/`.REG`, `.T`, `.L`.
    Data(Storage),
    Clock,
    LatchEnable,
    ClockEnable,
    Reset,
    Preset,
    OutputEnable,
    /// `.P`: synchronous preset.
    SyncPreset,
}

/// The storage a data label asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Storage {
    Comb,
    Dff,
    Tff,
    Latch,
}

/// One input position of a cube.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bit {
    /// `0`: the complemented literal.
    Zero,
    /// `1`: the true literal.
    One,
    /// `-`: the input is not in the product term.
    Any,
}

/// One product term: a cube over the inputs and the outputs whose sum it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cube {
    /// One entry per `.ilb` label.
    pub inputs: Vec<Bit>,
    /// One entry per `.ob` label: `true` = the term is in that output's sum.
    pub outputs: Vec<bool>,
}

/// A syntax error: the 1-based line number and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {message}")]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

fn perr(line: usize, message: impl Into<String>) -> ParseError {
    ParseError { line, message: message.into() }
}

/// A semantic problem found by [`Tt2::check`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub severity: Severity,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Allowed, but not understood by our fitter (or unusual for CUPL).
    Warning,
    /// The file is not a valid fitter input (F3.5).
    Error,
}

impl Problem {
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self.severity {
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        write!(f, "{s}: {}", self.message)
    }
}

// ---------------------------------------------------------------- labels and declarations

impl Suffix {
    /// The suffix for its text (case-insensitive); unknown text gives [`Suffix::Other`].
    pub fn parse(s: &str) -> Suffix {
        match s.to_ascii_uppercase().as_str() {
            "Q" => Suffix::Q,
            "PIN" => Suffix::Pin,
            "DFB" => Suffix::Dfb,
            "TFB" => Suffix::Tfb,
            "LFB" => Suffix::Lfb,
            "D" => Suffix::D,
            "REG" => Suffix::Reg,
            "T" => Suffix::T,
            "L" => Suffix::L,
            "C" => Suffix::C,
            "CK" => Suffix::Ck,
            "LE" => Suffix::Le,
            "CE" => Suffix::Ce,
            "AR" => Suffix::Ar,
            "AP" => Suffix::Ap,
            "OE" => Suffix::Oe,
            "P" => Suffix::P,
            _ => Suffix::Other(s.to_string()),
        }
    }
    /// The canonical spelling (upper case, without the dot).
    pub fn as_str(&self) -> &str {
        match self {
            Suffix::Q => "Q",
            Suffix::Pin => "PIN",
            Suffix::Dfb => "dfb",
            Suffix::Tfb => "tfb",
            Suffix::Lfb => "lfb",
            Suffix::D => "D",
            Suffix::Reg => "REG",
            Suffix::T => "T",
            Suffix::L => "L",
            Suffix::C => "C",
            Suffix::Ck => "CK",
            Suffix::Le => "LE",
            Suffix::Ce => "CE",
            Suffix::Ar => "AR",
            Suffix::Ap => "AP",
            Suffix::Oe => "OE",
            Suffix::P => "P",
            Suffix::Other(s) => s,
        }
    }
}

impl Label {
    /// Split `name[.SUFFIX][-]`. The suffix is the text after the last `.`; the name keeps any
    /// earlier dots.
    pub fn parse(s: &str) -> Label {
        let (s, active_low) = match s.strip_suffix('-') {
            Some(b) if !b.is_empty() => (b, true),
            _ => (s, false),
        };
        match s.rsplit_once('.') {
            Some((n, suf)) if !n.is_empty() && !suf.is_empty() => {
                Label { name: n.to_string(), suffix: Some(Suffix::parse(suf)), active_low }
            }
            _ => Label { name: s.to_string(), suffix: None, active_low },
        }
    }
    pub fn new(name: &str, suffix: Option<Suffix>, active_low: bool) -> Label {
        Label { name: name.to_string(), suffix, active_low }
    }
    /// What this label defines when it is an output; `None` for input-only suffixes (`.Q`,
    /// `.PIN`) and unknown ones.
    pub fn role(&self) -> Option<Role> {
        Some(match &self.suffix {
            None => Role::Data(Storage::Comb),
            Some(Suffix::D | Suffix::Reg) => Role::Data(Storage::Dff),
            Some(Suffix::T) => Role::Data(Storage::Tff),
            Some(Suffix::L) => Role::Data(Storage::Latch),
            Some(Suffix::C | Suffix::Ck) => Role::Clock,
            Some(Suffix::Le) => Role::LatchEnable,
            Some(Suffix::Ce) => Role::ClockEnable,
            Some(Suffix::Ar) => Role::Reset,
            Some(Suffix::Ap) => Role::Preset,
            Some(Suffix::Oe) => Role::OutputEnable,
            Some(Suffix::P) => Role::SyncPreset,
            Some(Suffix::Q | Suffix::Pin | Suffix::Dfb | Suffix::Tfb | Suffix::Lfb | Suffix::Other(_)) => return None,
        })
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)?;
        if let Some(s) = &self.suffix {
            write!(f, ".{}", s.as_str())?;
        }
        if self.active_low {
            f.write_str("-")?;
        }
        Ok(())
    }
}

impl Decl {
    pub fn parse(tok: &str) -> Result<Decl, String> {
        let (n, number) = match tok.split_once(':') {
            Some((a, b)) => (a, Some(b.parse::<u16>().map_err(|_| format!("bad number in declaration '{tok}'"))?)),
            None => (tok, None),
        };
        let (name, active_low) = if let Some(s) = n.strip_suffix('+') {
            (s, false)
        } else if let Some(s) = n.strip_suffix('-') {
            (s, true)
        } else {
            return Err(format!("declaration '{tok}' has no polarity (+ or -)"));
        };
        if name.is_empty() {
            return Err(format!("declaration '{tok}' has no name"));
        }
        Ok(Decl { name: name.to_string(), active_low, number })
    }
}

impl fmt::Display for Decl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.name, if self.active_low { '-' } else { '+' })?;
        if let Some(n) = self.number {
            write!(f, ":{n}")?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- reader

fn count_of(it: &mut std::str::SplitWhitespace<'_>, ln: usize, what: &str) -> Result<usize, ParseError> {
    it.next().and_then(|s| s.parse().ok()).ok_or_else(|| perr(ln, format!("{what} needs a count")))
}

impl Tt2 {
    /// Read a `.tt2` file from bytes; each byte is one character (Latin-1), as CUPL writes them.
    pub fn parse_bytes(raw: &[u8]) -> Result<Tt2, ParseError> {
        let text: String = raw.iter().map(|&b| b as char).collect();
        Tt2::parse(&text)
    }

    /// Read a `.tt2` file (F3.1–F3.3). Lines may end in CRLF or LF. Everything after `.e` is
    /// ignored.
    pub fn parse(text: &str) -> Result<Tt2, ParseError> {
        let mut t = Tt2::default();
        let (mut ni, mut no, mut np, mut phase_line) = (None, None, None, 0);
        let mut in_body = false;
        let mut ended = false;
        for (k, raw) in text.split('\n').enumerate() {
            let ln = k + 1;
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            if line.trim().is_empty() {
                continue;
            }
            if let Some(h) = line.strip_prefix("#$") {
                if in_body {
                    return Err(perr(ln, "header line after the PLA body started"));
                }
                t.header.push(parse_header(h, ln)?);
                continue;
            }
            if let Some(c) = line.strip_prefix('#') {
                if !in_body {
                    t.header.push(Header::Comment(c.to_string()));
                }
                continue;
            }
            in_body = true;
            let trimmed = line.trim();
            if let Some(d) = trimmed.strip_prefix('.') {
                let mut it = d.split_whitespace();
                let key = it.next().unwrap_or("");
                let once = |slot: bool, what: &str| if slot { Err(perr(ln, format!("second .{what} line"))) } else { Ok(()) };
                match key {
                    "i" => {
                        once(ni.is_some(), "i")?;
                        ni = Some((count_of(&mut it, ln, ".i")?, ln));
                    }
                    "o" => {
                        once(no.is_some(), "o")?;
                        no = Some((count_of(&mut it, ln, ".o")?, ln));
                    }
                    "p" => {
                        once(np.is_some(), "p")?;
                        np = Some((count_of(&mut it, ln, ".p")?, ln));
                    }
                    "type" => {
                        once(t.pla_type.is_some(), "type")?;
                        t.pla_type = Some(it.next().ok_or_else(|| perr(ln, ".type needs a value"))?.to_string());
                    }
                    "ilb" => {
                        once(!t.inputs.is_empty(), "ilb")?;
                        t.inputs = it.map(Label::parse).collect();
                    }
                    "ob" => {
                        once(!t.outputs.is_empty(), "ob")?;
                        t.outputs = it.map(Label::parse).collect();
                    }
                    "phase" => {
                        once(t.phase.is_some(), "phase")?;
                        phase_line = ln;
                        let bits = it.next().unwrap_or("");
                        let ph = bits
                            .chars()
                            .map(|c| match c {
                                '1' => Ok(true),
                                '0' => Ok(false),
                                _ => Err(perr(ln, "bad .phase character")),
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        t.phase = Some(ph);
                    }
                    "e" | "end" => {
                        ended = true;
                        break;
                    }
                    other => return Err(perr(ln, format!("unknown directive .{other}"))),
                }
                continue;
            }
            let mut it = trimmed.split_whitespace();
            let (ins, outs) = (it.next().unwrap_or(""), it.next());
            let Some(outs) = outs else {
                return Err(perr(ln, "cube without an output part"));
            };
            if it.next().is_some() {
                return Err(perr(ln, "cube has more than two fields"));
            }
            let inputs = ins
                .chars()
                .map(|c| match c {
                    '1' => Ok(Bit::One),
                    '0' => Ok(Bit::Zero),
                    '-' | '~' | '2' => Ok(Bit::Any),
                    _ => Err(perr(ln, "bad cube character")),
                })
                .collect::<Result<Vec<_>, _>>()?;
            if inputs.len() != t.inputs.len() {
                return Err(perr(ln, "cube width does not match .ilb"));
            }
            let outputs = outs
                .chars()
                .map(|c| match c {
                    '1' | '4' => Ok(true),
                    '0' | '-' | '~' | '2' | '3' => Ok(false),
                    _ => Err(perr(ln, "bad cube output character")),
                })
                .collect::<Result<Vec<_>, _>>()?;
            if outputs.len() != t.outputs.len() {
                return Err(perr(ln, "output width does not match .ob"));
            }
            t.cubes.push(Cube { inputs, outputs });
        }
        if !ended && in_body {
            // CUPL always ends with `.e`; a file cut short is most likely truncated
            return Err(perr(text.split('\n').count(), "missing .e"));
        }
        if let Some((n, ln)) = ni {
            if n != t.inputs.len() {
                return Err(perr(ln, format!(".i {} but {} input labels", n, t.inputs.len())));
            }
        }
        if let Some((n, ln)) = no {
            if n != t.outputs.len() {
                return Err(perr(ln, format!(".o {} but {} output labels", n, t.outputs.len())));
            }
        }
        if let Some((n, ln)) = np {
            if n != t.cubes.len() {
                return Err(perr(ln, format!(".p {} but {} cubes", n, t.cubes.len())));
            }
        }
        if let Some(ph) = &t.phase {
            if ph.len() != t.outputs.len() {
                return Err(perr(phase_line, format!(".phase has {} characters for {} outputs", ph.len(), t.outputs.len())));
            }
        }
        Ok(t)
    }
}

fn parse_header(h: &str, ln: usize) -> Result<Header, ParseError> {
    let h = h.trim_start();
    let (key, rest) = match h.find(char::is_whitespace) {
        Some(i) => (&h[..i], h[i..].trim()),
        None => (h, ""),
    };
    let decls = |rest: &str| -> Result<Vec<Decl>, ParseError> {
        let mut it = rest.split_whitespace();
        let n: usize = it.next().and_then(|s| s.parse().ok()).ok_or_else(|| perr(ln, format!("#$ {key} needs a count")))?;
        let v = it.map(Decl::parse).collect::<Result<Vec<_>, _>>().map_err(|m| perr(ln, m))?;
        if v.len() != n {
            return Err(perr(ln, format!("#$ {key} {n} but {} declarations", v.len())));
        }
        Ok(v)
    };
    Ok(match key {
        "TOOL" => Header::Tool(rest.to_string()),
        "TITLE" => Header::Title(rest.to_string()),
        "MODULE" => Header::Module(rest.to_string()),
        "JEDECFILE" => Header::JedecFile(rest.to_string()),
        "DEVICE" => Header::Device(rest.to_string()),
        "PROPERTY" => Header::Property(rest.to_string()),
        "PINS" => Header::Pins(decls(rest)?),
        "NODES" => Header::Nodes(decls(rest)?),
        "" => return Err(perr(ln, "#$ without a key")),
        _ => Header::Other { key: key.to_string(), value: rest.to_string() },
    })
}

// ---------------------------------------------------------------- writer

impl fmt::Display for Header {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |v: &[Decl]| -> String { v.iter().map(|d| format!("{d} ")).collect() };
        match self {
            Header::Tool(s) => write!(f, "#$ TOOL {s}"),
            Header::Title(s) => write!(f, "#$ TITLE  {s}"),
            Header::Module(s) => write!(f, "#$ MODULE  {s}"),
            Header::JedecFile(s) => write!(f, "#$ JEDECFILE  {s}"),
            Header::Device(s) => write!(f, "#$ DEVICE  {s}"),
            Header::Property(s) => write!(f, "#$ PROPERTY {s}"),
            // CUPL right-aligns the counts: PINS in 3 columns, NODES in 2 (`#$ PINS   8`, `#$ PINS  54`)
            Header::Pins(v) => write!(f, "#$ PINS {:>3} {}", v.len(), list(v)),
            Header::Nodes(v) => write!(f, "#$ NODES {:>2} {}", v.len(), list(v)),
            Header::Comment(s) => write!(f, "#{s}"),
            Header::Other { key, value } => write!(f, "#$ {key} {value}"),
        }
    }
}

/// The canonical layout (F3.6): CUPL 5.0a's, CRLF line ends.
impl fmt::Display for Tt2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const NL: &str = "\r\n";
        for h in &self.header {
            write!(f, "{h}{NL}")?;
        }
        write!(f, ".i {}{NL}.o {}{NL}", self.inputs.len(), self.outputs.len())?;
        if let Some(ty) = &self.pla_type {
            write!(f, ".type {ty}{NL}")?;
        }
        let labels = |v: &[Label]| -> String { v.iter().map(|l| format!("{l} ")).collect() };
        write!(f, ".ilb  {}{NL}.ob   {}{NL}", labels(&self.inputs), labels(&self.outputs))?;
        if let Some(ph) = &self.phase {
            let s: String = ph.iter().map(|&b| if b { '1' } else { '0' }).collect();
            write!(f, ".phase {s}{NL}")?;
        }
        write!(f, ".p {}{NL}", self.cubes.len())?;
        for c in &self.cubes {
            let i: String = c
                .inputs
                .iter()
                .map(|b| match b {
                    Bit::Zero => '0',
                    Bit::One => '1',
                    Bit::Any => '-',
                })
                .collect();
            let o: String = c.outputs.iter().map(|&b| if b { '1' } else { '0' }).collect();
            write!(f, "{i} {o}{NL}")?;
        }
        write!(f, ".e{NL}")
    }
}

impl Tt2 {
    /// The canonical file as bytes (Latin-1: characters above U+00FF are written as `?`).
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_string().chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect()
    }
}

// ---------------------------------------------------------------- building

impl Tt2 {
    /// An empty design with CUPL's header lines (`TOOL`, `TITLE`, `MODULE`, `JEDECFILE`,
    /// `DEVICE`), `.type f` and an all-`1` `.phase`. Pins and nodes are added by [`Tt2::add_pin`]
    /// and [`Tt2::add_node`]; `PROPERTY` lines by [`Tt2::add_property`].
    pub fn new(device: &str, title: &str) -> Tt2 {
        Tt2 {
            header: vec![
                Header::Tool("CUPL".into()),
                Header::Title(title.into()),
                Header::Module(title.into()),
                Header::JedecFile(title.into()),
                Header::Device(device.into()),
            ],
            pla_type: Some("f".into()),
            phase: Some(vec![]),
            ..Tt2::default()
        }
    }

    fn decl_list(&mut self, pins: bool) -> &mut Vec<Decl> {
        let pos = self.header.iter().position(|h| matches!((h, pins), (Header::Pins(_), true) | (Header::Nodes(_), false)));
        let i = match pos {
            Some(i) => i,
            None => {
                // PINS after every other header line, NODES after PINS
                let at = if pins {
                    self.header.iter().rposition(|h| !matches!(h, Header::Nodes(_))).map_or(0, |i| i + 1)
                } else {
                    self.header.len()
                };
                self.header.insert(at, if pins { Header::Pins(vec![]) } else { Header::Nodes(vec![]) });
                at
            }
        };
        match &mut self.header[i] {
            Header::Pins(v) | Header::Nodes(v) => v,
            _ => unreachable!(),
        }
    }

    /// Declare a pin signal (`#$ PINS`), active high, with an optional pin constraint.
    pub fn add_pin(&mut self, name: &str, pin: Option<u16>) {
        self.decl_list(true).push(Decl { name: name.into(), active_low: false, number: pin });
    }
    /// Declare a buried node (`#$ NODES`), with an optional node number.
    pub fn add_node(&mut self, name: &str, number: Option<u16>) {
        self.decl_list(false).push(Decl { name: name.into(), active_low: false, number });
    }
    /// Add a `#$ PROPERTY` line (before the `PINS`/`NODES` lists).
    pub fn add_property(&mut self, text: &str) {
        let at = self.header.iter().position(|h| matches!(h, Header::Pins(_) | Header::Nodes(_))).unwrap_or(self.header.len());
        self.header.insert(at, Header::Property(text.into()));
    }
    /// Add an input column (the label must not be there yet); returns its index.
    pub fn add_input(&mut self, l: Label) -> usize {
        for c in &mut self.cubes {
            c.inputs.push(Bit::Any);
        }
        self.inputs.push(l);
        self.inputs.len() - 1
    }
    /// Add an output column; returns its index.
    pub fn add_output(&mut self, l: Label) -> usize {
        for c in &mut self.cubes {
            c.outputs.push(false);
        }
        if let Some(ph) = &mut self.phase {
            ph.push(true);
        }
        self.outputs.push(l);
        self.outputs.len() - 1
    }
    /// Add a product term over `(input index, true literal?)` feeding the outputs `outs`.
    pub fn add_product(&mut self, lits: &[(usize, bool)], outs: &[usize]) {
        let mut inputs = vec![Bit::Any; self.inputs.len()];
        for &(i, pos) in lits {
            inputs[i] = if pos { Bit::One } else { Bit::Zero };
        }
        let mut outputs = vec![false; self.outputs.len()];
        for &o in outs {
            outputs[o] = true;
        }
        self.cubes.push(Cube { inputs, outputs });
    }
}

// ---------------------------------------------------------------- reading the contents

impl Tt2 {
    fn header_value(&self, pick: fn(&Header) -> Option<&String>) -> Option<&str> {
        self.header.iter().find_map(pick).map(|s| s.as_str())
    }
    /// `#$ DEVICE`, if present.
    pub fn device(&self) -> Option<&str> {
        self.header_value(|h| if let Header::Device(s) = h { Some(s) } else { None })
    }
    /// `#$ TITLE`, if present.
    pub fn title(&self) -> Option<&str> {
        self.header_value(|h| if let Header::Title(s) = h { Some(s) } else { None })
    }
    /// Every `#$ PINS` declaration, in order.
    pub fn pins(&self) -> impl Iterator<Item = &Decl> {
        self.header.iter().flat_map(|h| if let Header::Pins(v) = h { v.as_slice() } else { &[] })
    }
    /// Every `#$ NODES` declaration, in order.
    pub fn nodes(&self) -> impl Iterator<Item = &Decl> {
        self.header.iter().flat_map(|h| if let Header::Nodes(v) = h { v.as_slice() } else { &[] })
    }
    /// Every `#$ PROPERTY` text, in order.
    pub fn properties(&self) -> impl Iterator<Item = &str> {
        self.header.iter().filter_map(|h| if let Header::Property(s) = h { Some(s.as_str()) } else { None })
    }
    /// The `#$ PROPERTY ATMEL <key> <value…>` entries as `(key, value)`, the fitter options of
    /// the design (same vocabulary as the fitters' `-strategy`).
    pub fn atmel_properties(&self) -> Vec<(String, String)> {
        self.properties()
            .filter_map(|p| p.strip_prefix("ATMEL "))
            .map(|p| {
                let mut it = p.trim().splitn(2, char::is_whitespace);
                (it.next().unwrap_or("").to_string(), it.next().unwrap_or("").trim().to_string())
            })
            .collect()
    }
    /// The cover of output `o`: its product terms as `(input index, true literal?)` lists, in
    /// file order (an empty list is the constant-1 term; no terms is constant 0).
    pub fn cover(&self, o: usize) -> Vec<Vec<(usize, bool)>> {
        self.cubes
            .iter()
            .filter(|c| c.outputs[o])
            .map(|c| {
                c.inputs
                    .iter()
                    .enumerate()
                    .filter_map(|(i, b)| match b {
                        Bit::One => Some((i, true)),
                        Bit::Zero => Some((i, false)),
                        Bit::Any => None,
                    })
                    .collect()
            })
            .collect()
    }
}

// ---------------------------------------------------------------- semantic checks

impl Tt2 {
    /// The semantic rules of F3.5. Errors make the file unusable as a fitter input; warnings
    /// flag what our fitter does not understand or CUPL never writes.
    pub fn check(&self) -> Vec<Problem> {
        let mut out = vec![];
        let mut err = |m: String| out.push(Problem { severity: Severity::Error, message: m });
        let mut warns = vec![];
        let mut warn = |m: String| warns.push(Problem { severity: Severity::Warning, message: m });
        let pins: BTreeMap<&str, &Decl> = self.pins().map(|d| (d.name.as_str(), d)).collect();
        let nodes: BTreeMap<&str, &Decl> = self.nodes().map(|d| (d.name.as_str(), d)).collect();
        // declarations
        let mut seen = BTreeSet::new();
        for d in self.pins().chain(self.nodes()) {
            if !seen.insert(d.name.as_str()) {
                err(format!("{} is declared twice", d.name));
            }
        }
        let mut numbers = BTreeMap::new();
        for d in self.pins() {
            if let Some(n) = d.number {
                if let Some(other) = numbers.insert(n, &d.name) {
                    err(format!("pin {n} is given to both {other} and {}", d.name));
                }
            }
        }
        if self.device().is_none() {
            warn("no #$ DEVICE line (the fitter needs a device option)".into());
        }
        match self.pla_type.as_deref() {
            Some("f") | None => {}
            Some(t) => warn(format!(".type {t}: only the ON-set (type f) is read")),
        }
        // outputs
        let mut data: BTreeMap<&str, Storage> = BTreeMap::new();
        let mut roles: BTreeMap<&str, BTreeSet<Role>> = BTreeMap::new();
        let mut labels = BTreeSet::new();
        for l in &self.outputs {
            if !labels.insert(l) {
                err(format!("output {l} appears twice in .ob"));
            }
            let Some(role) = l.role() else {
                match &l.suffix {
                    Some(Suffix::Other(s)) => err(format!("output {l}: unsupported suffix .{s}")),
                    _ => err(format!("output {l}: .{} is an input suffix", l.suffix.as_ref().unwrap().as_str())),
                }
                continue;
            };
            if !pins.contains_key(l.name.as_str()) && !nodes.contains_key(l.name.as_str()) {
                err(format!("output {l}: {} is neither a pin nor a node", l.name));
            }
            if l.active_low && !matches!(role, Role::Data(_)) {
                err(format!("output {l}: only a signal's logic can be active low"));
            }
            if let Role::Data(s) = role {
                if data.insert(&l.name, s).is_some() {
                    err(format!("{} has more than one logic output (.ob)", l.name));
                }
            }
            roles.entry(&l.name).or_default().insert(role);
        }
        for (name, rs) in &roles {
            let st = data.get(name).copied();
            if st.is_none() {
                err(format!("{name} has control outputs but no logic output"));
                continue;
            }
            let st = st.unwrap();
            let has = |r: Role| rs.contains(&r);
            if st == Storage::Comb && rs.iter().any(|r| !matches!(r, Role::Data(_) | Role::OutputEnable)) {
                err(format!("{name} is combinatorial but has a clock, enable, reset or preset"));
            }
            if has(Role::SyncPreset) && matches!(st, Storage::Tff | Storage::Latch) {
                let idx = self.outputs.iter().position(|l| l.name == *name && l.role() == Some(Role::SyncPreset)).unwrap();
                if !self.cover(idx).is_empty() {
                    err(format!("{name}: a synchronous preset (.P) is supported on D flip-flops only"));
                }
            }
            if st == Storage::Latch && (has(Role::Clock) || has(Role::ClockEnable)) {
                err(format!("{name} is a latch but has .C/.CE (a latch takes .LE)"));
            }
            if matches!(st, Storage::Dff | Storage::Tff) && has(Role::LatchEnable) {
                err(format!("{name} is a flip-flop but has .LE (a flip-flop takes .C)"));
            }
            if has(Role::OutputEnable) && !pins.contains_key(name) {
                err(format!("{name} has an output enable but is not a pin"));
            }
        }
        // inputs
        let mut labels = BTreeSet::new();
        for l in &self.inputs {
            if !labels.insert(l) {
                err(format!("input {l} appears twice in .ilb"));
            }
            if l.active_low {
                err(format!("input {l}: inputs cannot be active low"));
            }
            let n = l.name.as_str();
            match &l.suffix {
                None => {
                    if !pins.contains_key(n) && !nodes.contains_key(n) {
                        err(format!("input {l} is neither a pin nor a node"));
                    } else if nodes.contains_key(n) && !data.contains_key(n) {
                        err(format!("input {l}: node {n} has no logic"));
                    }
                }
                Some(Suffix::Q | Suffix::Dfb | Suffix::Tfb | Suffix::Lfb) => match data.get(n) {
                    Some(Storage::Dff | Storage::Tff | Storage::Latch) => {}
                    _ => err(format!("input {l}: {n} has no register")),
                },
                Some(Suffix::Pin) => {
                    if !pins.contains_key(n) {
                        err(format!("input {l}: {n} is not a pin"));
                    }
                }
                Some(s) => err(format!("input {l}: .{} is not an input suffix", s.as_str())),
            }
        }
        if let Some(ph) = &self.phase {
            for (i, &p) in ph.iter().enumerate() {
                if !p {
                    err(format!("output {}: .phase 0 (OFF-set given) is not supported", self.outputs[i]));
                }
            }
        }
        out.extend(warns);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUPL_LIKE: &str = "#$ TOOL CUPL\r\n# Berkeley PLA format generated using CUPL(WM) 5.0a\r\n#\r\n#$ TITLE  t\r\n#$ PROPERTY ATMEL JTAG = OFF\r\n#$ MODULE  t\r\n#$ JEDECFILE  t\r\n#$ DEVICE  f1504plcc44\r\n#$ PINS   3 A+:4 B+ Y-:12 \r\n#$ NODES  1 N+ \r\n.i 3\r\n.o 4\r\n.type f\r\n.ilb  A B N.Q \r\n.ob   Y- N.D N.C N.AR \r\n.phase 1111\r\n.p 3\r\n11- 1000\r\n0-1 0100\r\n--- 0010\r\n.e\r\n";

    #[test]
    fn round_trip_is_byte_identical() {
        let t = Tt2::parse(CUPL_LIKE).unwrap();
        assert_eq!(t.to_string(), CUPL_LIKE);
        assert_eq!(t.device(), Some("f1504plcc44"));
        assert_eq!(t.atmel_properties(), vec![("JTAG".to_string(), "= OFF".to_string())]);
        assert_eq!(t.outputs[0], Label::new("Y", None, true));
        assert_eq!(t.inputs[2], Label::new("N", Some(Suffix::Q), false));
        assert_eq!(t.cover(1), vec![vec![(0, false), (2, true)]]);
        assert_eq!(t.cover(2), vec![vec![]]);
        assert!(t.cover(3).is_empty());
        assert!(t.check().is_empty(), "{:?}", t.check());
    }

    #[test]
    fn lf_and_lenient_spacing_read_the_same() {
        let lf = CUPL_LIKE.replace("\r\n", "\n").replace(".ilb  ", ".ilb ").replace("#$ PINS   3", "#$ PINS 3");
        assert_eq!(Tt2::parse(&lf).unwrap(), Tt2::parse(CUPL_LIKE).unwrap());
    }

    #[test]
    fn errors_name_the_line() {
        let bad = CUPL_LIKE.replace("0-1 0100", "0-x 0100");
        assert_eq!(Tt2::parse(&bad).unwrap_err().to_string(), "line 19: bad cube character");
        let bad = CUPL_LIKE.replace(".p 3", ".p 4");
        assert_eq!(Tt2::parse(&bad).unwrap_err().to_string(), "line 17: .p 4 but 3 cubes");
        let bad = CUPL_LIKE.replace("PINS   3", "PINS   4");
        assert_eq!(Tt2::parse(&bad).unwrap_err().line, 9);
        let bad = CUPL_LIKE.replace(".e\r\n", "");
        assert!(Tt2::parse(&bad).unwrap_err().message.contains("missing .e"));
    }

    #[test]
    fn check_finds_semantic_errors() {
        let t = Tt2::parse(&CUPL_LIKE.replace(".ob   Y- N.D N.C N.AR", ".ob   Y- N.L N.C N.AR")).unwrap();
        assert!(t.check().iter().any(|p| p.is_error() && p.message.contains("latch")));
        let t = Tt2::parse(&CUPL_LIKE.replace(".ob   Y- N.D N.C N.AR", ".ob   Z N.D N.C N.AR")).unwrap();
        assert!(t.check().iter().any(|p| p.message.contains("Z is neither a pin nor a node")));
    }

    #[test]
    fn labels() {
        assert_eq!(Label::parse("Y.REG-").to_string(), "Y.REG-");
        assert_eq!(Label::parse("y.reg").to_string(), "y.REG");
        assert_eq!(Label::parse("a.b.Q"), Label::new("a.b", Some(Suffix::Q), false));
        assert_eq!(Label::parse("X.FOO").suffix, Some(Suffix::Other("FOO".into())));
        assert_eq!(Label::parse("-"), Label::new("-", None, false));
    }

    #[test]
    fn builder_matches_parser() {
        let mut t = Tt2::new("f1502plcc44", "b");
        t.add_property("ATMEL pin_keep OFF");
        t.add_pin("A", Some(4));
        t.add_node("N", None);
        t.add_pin("Y", None);
        let a = t.add_input(Label::parse("A"));
        let y = t.add_output(Label::parse("Y"));
        t.add_product(&[(a, false)], &[y]);
        let n = t.add_output(Label::parse("N"));
        t.add_product(&[], &[n]);
        let s = t.to_string();
        assert!(s.contains("#$ PROPERTY ATMEL pin_keep OFF\r\n#$ PINS   2 A+:4 Y+ \r\n#$ NODES  1 N+ \r\n"), "{s}");
        assert_eq!(Tt2::parse(&s).unwrap(), t);
    }
}
