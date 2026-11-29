//! The configuration model (spec C1): every fuse of the device as a named field.
//!
//! A [`Config`] is a lossless view of a fuse array: [`Config::from_fuses`] and
//! [`Config::to_fuses`] are inverse bijections (plus the JEDEC security flag). The fields are
//! grouped as the hardware is:
//!
//! * per macrocell: five product terms ([`Pt`], the set of connected columns) and the 24
//!   configuration bits, read and written through the named fields of [`MC_FIELDS`];
//! * per block: 40 UIM selectors; six global-OE selectors (raw one-cold fields, see [`Sel`]);
//! * the 32 device-configuration and 4 special bits ([`GLOBAL_FIELDS`]), the UES, and the fuses
//!   with no known function (fillers, reserved), kept raw.
//!
//! The *default* of every field is what the vendor fitter writes for an unused resource, so
//! [`Config::new`] is the vendor's image of an empty design and the text form only needs to list
//! what differs from it.

use crate::fuses::Fuses;
use crate::{ConfigBit, Device, Family, McBit, Source};

// ---------------------------------------------------------------- field tables

/// How a field's code (its bits, first listed bit = bit 0) is named in the text form.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// Named values: `(name, code)`; every code of the field's width has a name.
    Enum(&'static [(&'static str, u8)]),
    /// A flag: `true` when the code equals `on`.
    Bool { on: u8 },
    /// A raw fuse value written as the integer code (fuses whose function is unknown).
    Raw,
}

/// One named field of a macrocell or of the global configuration.
#[derive(Clone, Copy, Debug)]
pub struct Field<B: 'static> {
    /// Text key, e.g. `oe_mux`.
    pub key: &'static str,
    /// The bits, least significant first.
    pub bits: &'static [B],
    pub kind: Kind,
    /// The code the vendor writes for an unused resource / by default.
    pub default: u8,
    /// One line of meaning (spec C1.3, F2.3.1, F2.6).
    pub doc: &'static str,
}

impl<B> Field<B> {
    /// The text name of `code` (enum fields), `"true"`/`"false"` (flags) or the integer.
    pub fn name_of(&self, code: u8) -> String {
        match self.kind {
            Kind::Enum(v) => v.iter().find(|x| x.1 == code).map(|x| x.0.to_string()).unwrap_or_else(|| code.to_string()),
            Kind::Bool { on } => (code == on).to_string(),
            Kind::Raw => code.to_string(),
        }
    }
    /// Number of bits.
    pub fn width(&self) -> usize {
        self.bits.len()
    }
}

use McBit as M;

/// The 24 macrocell bits as 21 named fields, in the order the text form writes them.
pub const MC_FIELDS: &[Field<McBit>] = &[
    Field {
        key: "pt1_mux",
        bits: &[M::Pt1Mux],
        kind: Kind::Enum(&[("sum", 0), ("foldback", 1)]),
        default: 0,
        doc: "PT1 to the sum, or to the block's foldback line (inverted)",
    },
    Field {
        key: "pt2_mux",
        bits: &[M::Pt2Mux],
        kind: Kind::Enum(&[("sum", 0), ("xor", 1)]),
        default: 0,
        doc: "PT2 to the sum, or to the XOR's B input",
    },
    Field {
        key: "pt3_mux",
        bits: &[M::Pt3Mux],
        kind: Kind::Enum(&[("sum", 0), ("reset", 1)]),
        default: 0,
        doc: "PT3 to the sum, or to the asynchronous reset",
    },
    Field {
        key: "pt4_mux",
        bits: &[M::Pt4Mux],
        kind: Kind::Enum(&[("sum", 0), ("special", 1)]),
        default: 0,
        doc: "PT4 to the sum, or to its special line (clock or clock enable, see pt4_func)",
    },
    Field {
        key: "pt4_func",
        bits: &[M::Pt4Func],
        kind: Kind::Enum(&[("ce", 0), ("clock", 1)]),
        default: 1,
        doc: "PT4 special line drives the clock (1), or the clock enable with a global clock (0)",
    },
    Field {
        key: "pt5_mux",
        bits: &[M::Pt5Mux],
        kind: Kind::Enum(&[("sum", 0), ("special", 1)]),
        default: 0,
        doc: "PT5 to the sum, or to its special line (preset or OE, see pt5_func)",
    },
    Field {
        key: "pt5_func",
        bits: &[M::Pt5Func],
        kind: Kind::Enum(&[("oe", 0), ("preset", 1)]),
        default: 1,
        doc: "PT5 special line drives the asynchronous preset (1) or the OE mux's code 7 (0)",
    },
    Field {
        key: "pt_power",
        bits: &[M::PtPowerOff],
        kind: Kind::Enum(&[("on", 0), ("off", 1)]),
        default: 1,
        doc: "all five product terms powered",
    },
    Field {
        key: "cascade",
        bits: &[M::CasMux],
        kind: Kind::Bool { on: 1 },
        default: 0,
        doc: "the sum drives the cascade input of MC+1 (the own XOR A input is then 1)",
    },
    Field {
        key: "xor_b",
        bits: &[M::XorB],
        kind: Kind::Enum(&[("pt2", 0), ("q", 1)]),
        default: 0,
        doc: "XOR B input: PT2 / constant (0), register Q (1, T flip-flop)",
    },
    Field {
        key: "invert",
        bits: &[M::Invert],
        kind: Kind::Bool { on: 1 },
        default: 0,
        doc: "XOR B enable; without an XOR PT: the output is the complement of the sum",
    },
    Field {
        key: "storage",
        bits: &[M::Storage],
        kind: Kind::Enum(&[("latch", 0), ("ff", 1)]),
        default: 0,
        doc: "register: flip-flop (1) or latch (0)",
    },
    Field {
        key: "d_mux",
        bits: &[M::DMux],
        kind: Kind::Enum(&[("fast", 0), ("logic", 1)]),
        default: 1,
        doc: "register D: the XOR output (1), or the fast path (PT2 if o_mux = comb, else the pad)",
    },
    Field {
        key: "gclk_mux",
        bits: &[M::Gclk0, M::Gclk1],
        kind: Kind::Enum(&[("gclk2", 0), ("code1", 1), ("gclk3", 2), ("gclk1", 3)]),
        default: 0,
        doc: "global clock network (code1 never observed)",
    },
    Field { key: "gclr", bits: &[M::GclrMux], kind: Kind::Bool { on: 0 }, default: 1, doc: "the global clear resets the register" },
    Field {
        key: "o_mux",
        bits: &[M::OMux],
        kind: Kind::Enum(&[("reg", 0), ("comb", 1)]),
        default: 1,
        doc: "pin output: register Q (0) or the XOR output (1); shared with the fast-path select",
    },
    Field {
        key: "fb_mux",
        bits: &[M::FbMux],
        kind: Kind::Enum(&[("reg", 0), ("comb", 1)]),
        default: 1,
        doc: "feedback to the UIM: register Q (0) or the XOR output (1)",
    },
    Field {
        key: "oe_mux",
        bits: &[M::OeMux0, M::OeMux1, M::OeMux2],
        kind: Kind::Enum(&[("off", 0), ("goe4", 1), ("goe2", 2), ("goe6", 3), ("goe1", 4), ("goe5", 5), ("goe3", 6), ("pt5", 7)]),
        default: 0,
        doc: "output enable: off, global OE n, or code 7 (PT5's special line, or always on with pt5_func = preset)",
    },
    Field { key: "slew", bits: &[M::Slew], kind: Kind::Enum(&[("fast", 0), ("slow", 1)]), default: 1, doc: "output slew rate" },
    Field { key: "open_drain", bits: &[M::OpenDrain], kind: Kind::Bool { on: 1 }, default: 0, doc: "open-drain output (else push-pull)" },
    Field { key: "low_power", bits: &[M::LowPower], kind: Kind::Bool { on: 1 }, default: 0, doc: "reduced-power macrocell" },
];

use ConfigBit as C;

/// The device-configuration and special bits as named fields, in text order. The GOE inversion
/// bits (`ConfigBit::GoeInvert`) are written with their selectors (`[goe.n] inverted`).
pub const GLOBAL_FIELDS: &[Field<ConfigBit>] = &[
    Field { key: "jtag", bits: &[C::Jtag], kind: Kind::Bool { on: 1 }, default: 1, doc: "JTAG pins reserved for JTAG (special bit 1)" },
    Field {
        key: "pin_keep",
        bits: &[C::Termination],
        kind: Kind::Bool { on: 0 },
        default: 0,
        doc: "bus keeper on every I/O pin (else high-Z)",
    },
    Field { key: "pd1", bits: &[C::Pd1], kind: Kind::Bool { on: 0 }, default: 1, doc: "the PD1 pin is a power-down input" },
    Field { key: "pd2", bits: &[C::Pd2], kind: Kind::Bool { on: 0 }, default: 1, doc: "the PD2 pin is a power-down input" },
    Field { key: "gclr_inverted", bits: &[C::GclrInvert], kind: Kind::Bool { on: 0 }, default: 1, doc: "global clear active low" },
    Field {
        key: "gclk1_mux",
        bits: &[C::GclkMux(1, 0), C::GclkMux(1, 1)],
        kind: Kind::Enum(&[("gclk3", 0), ("gclk2", 1), ("code2", 2), ("gclk1", 3)]),
        default: 3,
        doc: "pin driving global clock network 1",
    },
    Field {
        key: "gclk1_inverted",
        bits: &[C::GclkInvert(1)],
        kind: Kind::Bool { on: 1 },
        default: 0,
        doc: "global clock network 1 inverted",
    },
    Field {
        key: "gclk2_mux",
        bits: &[C::GclkMux(2, 0), C::GclkMux(2, 1)],
        kind: Kind::Enum(&[("gclk3", 0), ("gclk2", 1), ("code2", 2), ("gclk1", 3)]),
        default: 1,
        doc: "pin driving global clock network 2",
    },
    Field {
        key: "gclk2_inverted",
        bits: &[C::GclkInvert(2)],
        kind: Kind::Bool { on: 1 },
        default: 0,
        doc: "global clock network 2 inverted",
    },
    Field {
        key: "gclk3_mux",
        bits: &[C::GclkMux(3, 0), C::GclkMux(3, 1)],
        kind: Kind::Enum(&[("gclk3", 0), ("gclk2", 1), ("code2", 2), ("gclk1", 3)]),
        default: 0,
        doc: "pin driving global clock network 3",
    },
    Field {
        key: "gclk3_inverted",
        bits: &[C::GclkInvert(3)],
        kind: Kind::Bool { on: 1 },
        default: 0,
        doc: "global clock network 3 inverted",
    },
    Field { key: "itd1", bits: &[C::Itd(1)], kind: Kind::Bool { on: 0 }, default: 0, doc: "input-transition detection on the GCLK1 pin" },
    Field { key: "itd2", bits: &[C::Itd(2)], kind: Kind::Bool { on: 0 }, default: 0, doc: "input-transition detection on the GCLK2 pin" },
    Field { key: "itd3", bits: &[C::Itd(3)], kind: Kind::Bool { on: 0 }, default: 0, doc: "input-transition detection on the GCLK3 pin" },
    Field { key: "tms_pullup", bits: &[C::TmsPullup], kind: Kind::Bool { on: 0 }, default: 1, doc: "TMS pull-up" },
    Field { key: "tdi_pullup", bits: &[C::TdiPullup], kind: Kind::Bool { on: 0 }, default: 1, doc: "TDI pull-up" },
    Field { key: "power_reset", bits: &[C::PowerReset], kind: Kind::Bool { on: 0 }, default: 1, doc: "power-on reset hysteresis option" },
    Field { key: "arming", bits: &[C::Arming], kind: Kind::Raw, default: 0, doc: "configuration offset 0 (prjbureau: arming switch)" },
    Field { key: "cfg26", bits: &[C::Unknown(26)], kind: Kind::Raw, default: 1, doc: "configuration offset 26, function unknown" },
    Field { key: "cfg27", bits: &[C::Unknown(27)], kind: Kind::Raw, default: 1, doc: "configuration offset 27, function unknown" },
    Field { key: "cfg28", bits: &[C::Unknown(28)], kind: Kind::Raw, default: 1, doc: "configuration offset 28, function unknown" },
    Field { key: "cfg29", bits: &[C::Unknown(29)], kind: Kind::Raw, default: 1, doc: "configuration offset 29, function unknown" },
    Field { key: "cfg30", bits: &[C::Unknown(30)], kind: Kind::Raw, default: 1, doc: "configuration offset 30, function unknown" },
    Field { key: "cfg31", bits: &[C::Unknown(31)], kind: Kind::Raw, default: 1, doc: "configuration offset 31, function unknown" },
    Field { key: "special0", bits: &[C::Special0], kind: Kind::Raw, default: 1, doc: "special bit 0, function unknown" },
    Field { key: "special2", bits: &[C::Special(2)], kind: Kind::Raw, default: 1, doc: "special bit 2, function unknown" },
    Field { key: "special3", bits: &[C::Special(3)], kind: Kind::Raw, default: 1, doc: "special bit 3, function unknown" },
];

/// The global-OE code of network `n` (1..=6) in [`MC_FIELDS`]' `oe_mux`.
pub fn oe_code_of_goe(n: u8) -> u8 {
    [4, 2, 6, 1, 5, 3][n as usize - 1]
}

// ---------------------------------------------------------------- product terms

/// A product term: the set of connected columns of its 96-fuse row (bit `j` set = fuse `j` of the
/// row is 0). Columns 0–15 are the block's foldback lines, 16–95 the true and complemented UIM
/// muxes (F2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pt(pub u128);

/// One literal of a product term (by meaning; the column depends on the family, F2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lit {
    /// Foldback line of block-local macrocell `local` (0..16).
    Fold(u8),
    /// UIM mux `mux` (0..40) of the block; `positive` = true literal.
    Uim { mux: u8, positive: bool },
}

impl Pt {
    /// Every column connected: the vendor's unused row (its value is 0).
    pub const ALL: Pt = Pt((1u128 << 96) - 1);
    /// No column connected: the constant 1.
    pub const ONE: Pt = Pt(0);

    pub fn column(f: Family, l: Lit) -> usize {
        match l {
            Lit::Fold(k) => f.pt_foldback_column(k as usize),
            Lit::Uim { mux, positive } => f.pt_input_column(mux as usize, !positive),
        }
    }
    pub fn lit_of_column(f: Family, j: usize) -> Lit {
        if j < 16 {
            Lit::Fold(j as u8)
        } else {
            let mux = (j - 16) / 2;
            Lit::Uim { mux: mux as u8, positive: j != f.pt_input_column(mux, true) }
        }
    }
    pub fn from_lits(f: Family, lits: &[Lit]) -> Pt {
        Pt(lits.iter().fold(0, |m, &l| m | 1u128 << Pt::column(f, l)))
    }
    /// The connected literals, foldbacks first, then by mux (true before complement).
    pub fn lits(self, f: Family) -> Vec<Lit> {
        let mut v: Vec<Lit> = (0..96).filter(|&j| self.0 >> j & 1 == 1).map(|j| Pt::lit_of_column(f, j)).collect();
        v.sort_by_key(|l| match *l {
            Lit::Fold(k) => (0, k, false),
            Lit::Uim { mux, positive } => (1, mux, !positive),
        });
        v
    }
    pub fn connected(self, j: usize) -> bool {
        self.0 >> j & 1 == 1
    }
}

// ---------------------------------------------------------------- selectors

/// The reading of a one-cold selector field (UIM mux or global OE).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sel {
    /// All fuses 1: nothing selected.
    Unused,
    /// Exactly one fuse 0, at position `i`.
    Entry(usize),
    /// Any other pattern (several 0s): kept as the raw field, fuse `i` = bit `i`.
    Raw(u32),
}

impl Sel {
    pub fn of_raw(raw: u32, w: usize) -> Sel {
        let ones = (1u32 << w) - 1;
        let zeros = !raw & ones;
        if zeros == 0 {
            Sel::Unused
        } else if zeros.count_ones() == 1 {
            Sel::Entry(zeros.trailing_zeros() as usize)
        } else {
            Sel::Raw(raw)
        }
    }
    pub fn raw(self, w: usize) -> u32 {
        let ones = (1u32 << w) - 1;
        match self {
            Sel::Unused => ones,
            Sel::Entry(i) => ones & !(1 << i),
            Sel::Raw(r) => r & ones,
        }
    }
}

// ---------------------------------------------------------------- the configuration

/// A selector asked for an input its table does not contain (F2.4, F2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unreachable {
    #[error("UIM mux {mux} cannot select {}", input.vendor_name())]
    Uim { mux: usize, input: Source },
    #[error("global OE {network} cannot select {}", input.vendor_name())]
    Goe { network: usize, input: Source },
}

/// One macrocell: its product terms and its 24 configuration bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Macrocell {
    /// PT1..PT5.
    pub pts: [Pt; 5],
    /// The configuration bits, bit `i` = `McBit::ALL[i]` (raw fuse values).
    pub bits: u32,
}

fn mc_index(b: McBit) -> usize {
    McBit::ALL.iter().position(|&x| x == b).unwrap()
}

impl Macrocell {
    /// The vendor's unused macrocell: every PT row all-zero, the bits of F2.3.3 "unused".
    pub fn unused() -> Macrocell {
        let mut m = Macrocell { pts: [Pt::ALL; 5], bits: 0 };
        for f in MC_FIELDS {
            m.set_code(f, f.default);
        }
        m
    }
    pub fn get(&self, b: McBit) -> bool {
        self.bits >> mc_index(b) & 1 == 1
    }
    pub fn set(&mut self, b: McBit, v: bool) {
        let i = mc_index(b);
        self.bits = self.bits & !(1 << i) | u32::from(v) << i;
    }
    pub fn code(&self, f: &Field<McBit>) -> u8 {
        f.bits.iter().enumerate().fold(0, |c, (i, &b)| c | u8::from(self.get(b)) << i)
    }
    pub fn set_code(&mut self, f: &Field<McBit>, code: u8) {
        for (i, &b) in f.bits.iter().enumerate() {
            self.set(b, code >> i & 1 == 1);
        }
    }
    /// The code of the field named `key`.
    pub fn field(&self, key: &str) -> Option<u8> {
        MC_FIELDS.iter().find(|f| f.key == key).map(|f| self.code(f))
    }
    pub fn is_unused(&self) -> bool {
        *self == Macrocell::unused()
    }
}

/// The whole configuration of one device.
#[derive(Clone, Debug)]
pub struct Config {
    pub family: Family,
    /// The package (pin numbers in the text form's comments, `QP` of the JEDEC file); not part
    /// of the fuse array.
    pub device: Option<&'static Device>,
    /// JEDEC `G1`: read-out protection. Not a fuse.
    pub security: bool,
    /// Index `mc - 1`.
    pub macrocells: Vec<Macrocell>,
    /// `uim[block][mux]`: the raw selector field (fuse `i` of the field = bit `i`).
    pub uim: Vec<[u32; 40]>,
    /// Global OE networks 1..=6 (index n-1): the raw selector field.
    pub goe: [u32; 6],
    /// The 32 device-configuration bits (bit `i` = offset `i`) and the 4 special bits (32..36).
    pub cfg: u64,
    /// The user electronic signature, fuse `i` = bit `i`.
    pub ues: u16,
    /// The unlabelled 16-fuse fields of the macrocell region (`Family::mc_filler_fields` order).
    pub fillers: Vec<u16>,
    /// The reserved fuses at the end of the array, fuse `i` = bit `i`.
    pub reserved: u8,
}

/// Equal when every fuse, the security flag and the device (by name) are equal.
impl PartialEq for Config {
    fn eq(&self, o: &Config) -> bool {
        self.family == o.family
            && self.device.map(|d| d.name) == o.device.map(|d| d.name)
            && self.security == o.security
            && self.macrocells == o.macrocells
            && self.uim == o.uim
            && self.goe == o.goe
            && self.cfg == o.cfg
            && self.ues == o.ues
            && self.fillers == o.fillers
            && self.reserved == o.reserved
    }
}
impl Eq for Config {}

fn cfg_index(b: ConfigBit) -> usize {
    b.offset()
}

impl Config {
    /// The vendor fitter's image of an empty design: every field at its default.
    pub fn new(family: Family) -> Config {
        let w = family.uim_width();
        let ones = (1u32 << w) - 1;
        let mut c = Config {
            family,
            device: None,
            security: false,
            macrocells: vec![Macrocell::unused(); family.macrocells()],
            uim: vec![[ones; 40]; family.blocks()],
            goe: [ones; 6],
            cfg: 0,
            ues: 0xffff,
            fillers: vec![0xffff; family.blocks() * 6],
            reserved: 0,
        };
        for f in GLOBAL_FIELDS {
            c.set_global_code(f, f.default);
        }
        for n in 1..=6 {
            c.set_cfg(ConfigBit::GoeInvert(n), true);
        }
        c
    }
    /// [`Config::new`] for a device.
    pub fn for_device(dev: &'static Device) -> Config {
        Config { device: Some(dev), ..Config::new(dev.family) }
    }

    pub fn mc(&self, mc: usize) -> &Macrocell {
        &self.macrocells[mc - 1]
    }
    pub fn mc_mut(&mut self, mc: usize) -> &mut Macrocell {
        &mut self.macrocells[mc - 1]
    }

    pub fn cfg(&self, b: ConfigBit) -> bool {
        self.cfg >> cfg_index(b) & 1 == 1
    }
    pub fn set_cfg(&mut self, b: ConfigBit, v: bool) {
        let i = cfg_index(b);
        self.cfg = self.cfg & !(1 << i) | u64::from(v) << i;
    }
    pub fn global_code(&self, f: &Field<ConfigBit>) -> u8 {
        f.bits.iter().enumerate().fold(0, |c, (i, &b)| c | u8::from(self.cfg(b)) << i)
    }
    pub fn set_global_code(&mut self, f: &Field<ConfigBit>, code: u8) {
        for (i, &b) in f.bits.iter().enumerate() {
            self.set_cfg(b, code >> i & 1 == 1);
        }
    }

    pub fn uim_sel(&self, block: usize, mux: usize) -> Sel {
        Sel::of_raw(self.uim[block][mux], self.family.uim_width())
    }
    /// The source UIM mux `mux` of `block` selects, if exactly one is selected.
    pub fn uim_source(&self, block: usize, mux: usize) -> Option<Source> {
        match self.uim_sel(block, mux) {
            Sel::Entry(i) => self.family.uim_choices(mux).get(i).copied(),
            _ => None,
        }
    }
    /// Select `src` on UIM mux `mux` of `block` (`None`: unused). Fails if the mux cannot reach it.
    pub fn set_uim(&mut self, block: usize, mux: usize, src: Option<Source>) -> Result<(), Unreachable> {
        let w = self.family.uim_width();
        self.uim[block][mux] = match src {
            None => Sel::Unused.raw(w),
            Some(s) => {
                let i = self.family.uim_choices(mux).iter().position(|&x| x == s).ok_or(Unreachable::Uim { mux, input: s })?;
                Sel::Entry(i).raw(w)
            }
        };
        Ok(())
    }
    pub fn goe_sel(&self, n: usize) -> Sel {
        Sel::of_raw(self.goe[n - 1], self.family.uim_width())
    }
    /// Select `src` on global OE network `n` (1..=6), `None`: unused.
    pub fn set_goe(&mut self, n: usize, src: Option<Source>) -> Result<(), Unreachable> {
        let w = self.family.uim_width();
        self.goe[n - 1] = match src {
            None => Sel::Unused.raw(w),
            Some(s) => {
                let i = self.family.goe_choices(n).iter().position(|&x| x == s).ok_or(Unreachable::Goe { network: n, input: s })?;
                Sel::Entry(i).raw(w)
            }
        };
        Ok(())
    }

    /// Read a fuse array (total: every array has exactly one configuration).
    pub fn from_fuses(fz: &Fuses) -> Config {
        let f = fz.family;
        assert_eq!(fz.bits.len(), f.fuse_count(), "fuse count");
        let mut c = Config::new(f);
        c.security = fz.security;
        for mc in 1..=f.macrocells() {
            let m = c.mc_mut(mc);
            for k in 1..=5 {
                let a = f.pt_addr(mc, k);
                m.pts[k - 1] = Pt((0..96).filter(|&j| !fz.bits[a + j]).fold(0, |v, j| v | 1u128 << j));
            }
            for b in McBit::ALL {
                m.set(b, fz.get(f.mc_bit_addr(mc, b)));
            }
        }
        let w = f.uim_width();
        for b in 0..f.blocks() {
            for m in 0..40 {
                c.uim[b][m] = fz.range_u64(f.uim_addr(b, m), w) as u32;
            }
        }
        for n in 1..=6 {
            c.goe[n - 1] = fz.range_u64(f.goe_addr(n), w) as u32;
        }
        c.cfg = fz.range_u64(f.config_base(), 32) | fz.range_u64(f.special_base(), 4) << 32;
        c.ues = fz.range_u64(f.ues_base(), 16) as u16;
        c.fillers = f.mc_filler_fields().iter().map(|&a| fz.range_u64(a, 16) as u16).collect();
        let (r, n) = f.reserved();
        c.reserved = fz.range_u64(r, n) as u8;
        c
    }

    /// Lower to a fuse array (spec C1.2).
    pub fn to_fuses(&self) -> Fuses {
        let f = self.family;
        let mut fz = Fuses::new(f);
        fz.security = self.security;
        for mc in 1..=f.macrocells() {
            let m = self.mc(mc);
            for k in 1..=5 {
                let a = f.pt_addr(mc, k);
                for j in 0..96 {
                    fz.set(a + j, !m.pts[k - 1].connected(j));
                }
            }
            for b in McBit::ALL {
                fz.set(f.mc_bit_addr(mc, b), m.get(b));
            }
        }
        let w = f.uim_width();
        for b in 0..f.blocks() {
            for m in 0..40 {
                fz.set_u64(f.uim_addr(b, m), w, u64::from(self.uim[b][m]));
            }
        }
        for n in 1..=6 {
            fz.set_u64(f.goe_addr(n), w, u64::from(self.goe[n - 1]));
        }
        fz.set_u64(f.config_base(), 32, self.cfg & 0xffff_ffff);
        fz.set_u64(f.special_base(), 4, self.cfg >> 32 & 0xf);
        fz.set_u64(f.ues_base(), 16, u64::from(self.ues));
        for (i, &a) in f.mc_filler_fields().iter().enumerate() {
            fz.set_u64(a, 16, u64::from(self.fillers[i]));
        }
        let (r, n) = f.reserved();
        fz.set_u64(r, n, u64::from(self.reserved));
        fz
    }

    /// Lower to a JEDEC file in our layout (spec F5.0). `QP` is the device's pin count (0 when
    /// the configuration names no device).
    pub fn to_jedec(&self, created: &str) -> String {
        crate::jedec::write(&self.to_fuses(), created, self.device.map_or(0, |d| d.pin_count()))
    }
}

/// The spec table row of a field (spec C1.3/C1.5): `| key | bits | values | default | meaning |`.
pub fn spec_row<B: std::fmt::Debug>(f: &Field<B>) -> String {
    let bits = f.bits.iter().map(|b| format!("`{b:?}`")).collect::<Vec<_>>().join(" ");
    let values = match f.kind {
        Kind::Enum(v) => v.iter().map(|(n, c)| format!("`{n}`={c}")).collect::<Vec<_>>().join(" "),
        Kind::Bool { on } => format!("`true`={on}"),
        Kind::Raw => "raw fuse value".to_string(),
    };
    format!("| `{}` | {bits} | {values} | `{}` | {} |", f.key, f.name_of(f.default), f.doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The field tables of `docs/architecture/config/01-model.md` are these tables.
    #[test]
    fn spec_tables_match() {
        let doc = include_str!("../../../docs/architecture/config/01-model.md");
        let mut missing = vec![];
        for row in MC_FIELDS.iter().map(spec_row).chain(GLOBAL_FIELDS.iter().map(spec_row)) {
            if !doc.lines().any(|l| l == row) {
                missing.push(row);
            }
        }
        assert!(missing.is_empty(), "rows missing from the spec:\n{}", missing.join("\n"));
    }

    #[test]
    fn fields_partition_the_bits() {
        let mut seen: Vec<McBit> = MC_FIELDS.iter().flat_map(|f| f.bits.iter().copied()).collect();
        seen.sort();
        let mut all = McBit::ALL.to_vec();
        all.sort();
        assert_eq!(seen, all);
        for f in MC_FIELDS.iter() {
            if let Kind::Enum(v) = f.kind {
                assert_eq!(v.len(), 1 << f.width(), "{}: every code has a name", f.key);
            }
        }
        let n: usize = GLOBAL_FIELDS.iter().map(|f| f.width()).sum();
        assert_eq!(n + 6, 36, "global fields + 6 GOE inversions = 32 config + 4 special bits");
    }
}
