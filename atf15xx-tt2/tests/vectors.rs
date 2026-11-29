//! Every committed `.tt2` test vector (written by `tools/fuzzers/common/tt2gen.py`, which follows
//! CUPL's layout) is read without error, passes the F3.5 rules and is written back byte for byte
//! (spec F3.6).
use atf15xx_tt2::Tt2;

#[test]
fn committed_vectors_are_canonical() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../atf15xx-fit/tests/vectors");
    let mut n = 0;
    for fam in std::fs::read_dir(root).unwrap() {
        for f in std::fs::read_dir(fam.unwrap().path()).unwrap() {
            let p = f.unwrap().path();
            if p.extension().map_or(true, |e| e != "tt2") {
                continue;
            }
            let raw = std::fs::read(&p).unwrap();
            let t = Tt2::parse_bytes(&raw).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            let errors: Vec<_> = t.check().into_iter().filter(|e| e.is_error()).collect();
            assert!(errors.is_empty(), "{}: {errors:?}", p.display());
            assert!(t.to_bytes() == raw, "{} is not reproduced byte for byte", p.display());
            n += 1;
        }
    }
    assert_eq!(n, 95);
}
