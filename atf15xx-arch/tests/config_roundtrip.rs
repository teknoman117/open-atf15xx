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
