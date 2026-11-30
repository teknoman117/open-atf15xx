//! With feature `yosys`: compiles the C++ half of the plugin's cxx bridge against the Yosys
//! headers (`yosys-config --cxxflags`). Without it: nothing.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(atf15xx_twines)");
    #[cfg(feature = "yosys")]
    {
        use std::process::Command;
        let out = Command::new("yosys-config")
            .arg("--cxxflags")
            .output()
            .expect("yosys-config not found: the `yosys` feature needs Yosys's development files (tools/yosys-plugin/build.sh)");
        let flags = String::from_utf8(out.stdout).expect("yosys-config output");
        let mut b = cxx_build::bridge("src/plugin.rs");
        b.file("src/plugin/rtlil.cc");
        // Yosys 0.71 interns names as fragments (`Design::twines()`); older versions keep plain
        // `IdString`s. The headers have no version macro, so the API is detected from them.
        let datdir = Command::new("yosys-config").arg("--datdir").output().expect("yosys-config --datdir");
        let rtlil_h = std::path::PathBuf::from(String::from_utf8_lossy(&datdir.stdout).trim()).join("include/kernel/rtlil.h");
        if std::fs::read_to_string(&rtlil_h).is_ok_and(|h| h.contains("twines()")) {
            b.define("ATF15XX_TWINES", None);
            println!("cargo:rustc-cfg=atf15xx_twines");
        }
        println!("cargo:rerun-if-changed={}", rtlil_h.display());
        for f in flags.split_whitespace() {
            b.flag(f);
        }
        b.flag_if_supported("-Wno-unused-parameter");
        b.compile("atf15xx_yosys_bridge");
        for f in ["src/plugin.rs", "src/plugin/rtlil.cc", "src/plugin/rtlil.h"] {
            println!("cargo:rerun-if-changed={f}");
        }
    }
}
