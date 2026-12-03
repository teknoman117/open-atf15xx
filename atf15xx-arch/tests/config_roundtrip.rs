//! The configuration model is lossless (spec C1.2, C2.3, C3): for every JEDEC file committed in
//! the repository that the JEDEC reader accepts (vendor-fitted designs rewritten in our layout,
//! ATMISP vectors), fuses → `Config` → fuses, `Config` → text → `Config` (canonical and full
//! listings) and fuses → JEDEC → fuses are identities.
use atf15xx_arch::config::{text, Config};
use atf15xx_arch::jedec;
use std::path::{Path, PathBuf};

fn jeds(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            jeds(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("jed")) {
            out.push(p);
        }
    }
}

#[test]
fn every_committed_jed_round_trips() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = vec![];
    for d in ["atf15xx-fit/tests/vectors", "atf15xx-tool/tests/vectors", "examples", "tools/silicon"] {
        if root.join(d).exists() {
            jeds(&root.join(d), &mut files);
        }
    }
    let mut n = 0;
    for p in &files {
        let Ok(fz) = jedec::read_bytes(&std::fs::read(p).unwrap()) else { continue };
        let c = Config::from_fuses(&fz);
        assert!(c.to_fuses() == fz, "{}: fuses -> Config -> fuses", p.display());
        let t = text::write(&c);
        assert!(text::parse(&t).unwrap() == c, "{}: canonical text round trip", p.display());
        assert!(text::parse(&text::write_all(&c)).unwrap() == c, "{}: full text round trip", p.display());
        assert!(jedec::read_str(&jedec::write(&fz, "x", 44)).unwrap() == fz, "{}: JEDEC round trip", p.display());
        assert!(text::diff(&c, &c).is_empty());
        n += 1;
    }
    assert!(n >= 95, "only {n} JEDs read");
}

#[test]
fn default_config_is_the_vendor_empty_image() {
    use atf15xx_arch::{ConfigBit, Family, McBit};
    for f in Family::ALL {
        let fz = Config::new(f).to_fuses();
        // what the vendor fitter writes for unused resources (F2.3.3, F2.6)
        assert!(fz.get(f.mc_bit_addr(1, McBit::PtPowerOff)) && fz.get(f.mc_bit_addr(1, McBit::FbMux)));
        assert!(!fz.get(f.mc_bit_addr(1, McBit::Storage)));
        assert!(fz.get(f.config_addr(ConfigBit::Jtag)) && !fz.get(f.config_addr(ConfigBit::Termination)));
        assert!(fz.get(f.config_addr(ConfigBit::GclkMux(1, 0))) && fz.get(f.config_addr(ConfigBit::GclkMux(1, 1))));
        assert_eq!(fz.range_str(f.ues_base(), 16), "1".repeat(16));
        assert_eq!(text::write(&Config::new(f)).matches("[mc.").count(), 0);
    }
}

#[test]
fn text_errors_name_the_key() {
    let ok = "format = \"atf15xx-config/1\"\nfamily = \"ATF1504AS\"\n";
    assert!(text::parse(ok).is_ok());
    let e = text::parse(&format!("{ok}[mc.3]\noe_mux = \"goe9\"\n")).unwrap_err().to_string();
    assert!(e.starts_with("mc.3.oe_mux: 'goe9' is not one of"), "{e}");
    let e = text::parse(&format!("{ok}[mc.3]\npt1 = \"uim40\"\n")).unwrap_err().to_string();
    assert!(e.contains("mc.3.pt1"), "{e}");
    let e = text::parse(&format!("{ok}[global]\njtagg = true\n")).unwrap_err().to_string();
    assert_eq!(e, "global.jtagg: unknown key");
    let e = text::parse(&format!("{ok}[goe.7]\ninverted = true\n")).unwrap_err().to_string();
    assert!(e.contains("goe.7"), "{e}");
}

/// The section comment says what the macrocell does (spec C2.1): the spec's example, the same
/// macrocell with `pt4_func` at its default (the clock tied high, F2.8 rule 10), and a
/// macrocell without logic.
#[test]
fn section_comments_summarise_the_macrocell() {
    let head = "format = \"atf15xx-config/1\"\nfamily = \"ATF1504AS\"\ndevice = \"ATF1504AS-PLCC44\"\n\n[uim.A]\n5 = \"MC2.pad\"\n\n[mc.8]\npt1 = \"!uim5\"\n";
    let tail = "pt_power = \"on\"\nstorage = \"ff\"\ngclk_mux = \"gclk1\"\no_mux = \"reg\"\noe_mux = \"pt5\"\n[mc.9]\no_mux = \"reg\"\n";
    let comments = |src: &str| -> Vec<String> {
        text::write(&text::parse(src).unwrap()).lines().filter(|l| l.starts_with("[mc.")).map(String::from).collect()
    };
    assert_eq!(
        comments(&format!("{head}pt4_func = \"ce\"\n{tail}")),
        ["[mc.8]  # block A, local 7, pin 7: D flip-flop (GCLK1), pin Q on, feedback x", "[mc.9]  # block A, local 8, buried: no logic"]
    );
    assert_eq!(
        comments(&format!("{head}{tail}"))[0],
        "[mc.8]  # block A, local 7, pin 7: D flip-flop (clock tied high), pin Q on, feedback x"
    );
}

/// Product-term literals by source name (spec C2.2): a source the block's UIM already selects
/// takes that mux; the others get unused muxes, matched so that one literal's choice never
/// blocks another's; the canonical text names the muxes and comes back the same.
#[test]
fn source_named_literals_are_routed_through_the_uim() {
    use atf15xx_arch::{Family, Source};
    let f = Family::F1504;
    let head = "format = \"atf15xx-config/1\"\nfamily = \"ATF1504AS\"\n";
    let fuses = |src: &str| text::parse(src).unwrap().to_fuses().bits;
    // the spec's example: MC2.pad is on mux 5 already
    let given = format!("{head}[uim.A]\n5 = \"MC2.pad\"\n[mc.8]\npt1 = \"!MC2.pad\"\n");
    let muxed = format!("{head}[uim.A]\n5 = \"MC2.pad\"\n[mc.8]\npt1 = \"!uim5\"\n");
    assert_eq!(fuses(&given), fuses(&muxed));
    // no [uim]: a mux is chosen, the comment names the sources, the canonical text reads back
    let c = text::parse(&format!("{head}[mc.8]\npt1 = \"!MC2.pad & MC12.fb\"\n")).unwrap();
    let w = text::write(&c);
    let pt1 = w.lines().find(|l| l.starts_with("pt1 = ")).unwrap();
    assert!(pt1.contains("uim") && pt1.contains("!MC2.pad") && pt1.contains("MC12.fb"), "{pt1}");
    assert_eq!(text::parse(&w).unwrap().to_fuses().bits, c.to_fuses().bits);
    // two sources, two free muxes a < b; s1 reaches both, s2 only a. Taken in order and
    // greedily, s1 would take a and leave s2 without a mux.
    let named = |s: Source| s != Source::None && text::parse_source(&text::source_name(s)) == Some(s);
    let mut case = None;
    'search: for a in 0..40 {
        for b in a + 1..40 {
            let (ca, cb) = (f.uim_choices(a), f.uim_choices(b));
            let s1 = ca.iter().copied().find(|&s| named(s) && cb.contains(&s));
            let s2 = ca.iter().copied().find(|&s| named(s) && !cb.contains(&s));
            if let (Some(s1), Some(s2)) = (s1, s2) {
                case = Some((a, b, s1, s2));
                break 'search;
            }
        }
    }
    let (a, b, s1, s2) = case.expect("two muxes that share a source");
    let mut doc = format!("{head}[uim.A]\n");
    for m in (0..40).filter(|&m| m != a && m != b) {
        let other = f.uim_choices(m).iter().copied().find(|&s| named(s) && s != s1 && s != s2).unwrap();
        doc += &format!("{m} = \"{}\"\n", text::source_name(other));
    }
    doc += &format!("[mc.1]\npt1 = \"{} & {}\"\n", text::source_name(s1), text::source_name(s2));
    let c = text::parse(&doc).unwrap();
    assert_eq!((c.uim_source(0, a), c.uim_source(0, b)), (Some(s2), Some(s1)));
    // a third source with no mux left is an error naming the key
    let selected: Vec<Source> = (0..40).filter_map(|m| c.uim_source(0, m)).collect();
    let s3 = (0..40).flat_map(|m| f.uim_choices(m).iter().copied()).find(|&s| named(s) && !selected.contains(&s)).unwrap();
    let e =
        text::parse(&doc.replace("\"\n[mc.1]", "\"\n[mc.2]\npt1 = \"PLACEHOLDER\"\n[mc.1]").replace("PLACEHOLDER", &text::source_name(s3)));
    assert!(e.unwrap_err().to_string().starts_with("mc.2.pt1: no unused UIM mux of block A"));
}
