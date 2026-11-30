//! `atf15xx-fit`: fit a CUPL `.tt2` netlist for any ATF1502AS/1504AS/1508AS device; the family
//! comes from the device. The same command line as `atf15xx-tool fit` (`fit1502`, `fit1504`,
//! `fit1508` keep the vendor fitters' command line).
//!
//!   atf15xx-fit design.tt2 -d ATF1504AS-PLCC44 [-o out/design] [--preassign keep]
//!       [--no-jtag] [--security] [--output-fast all|PINS] [--set KEY=VALUE]...

use atf15xx_fit::cli_native::{run, FitArgs, AFTER_HELP};
use clap::Parser;

#[derive(Parser)]
#[command(name = "atf15xx-fit", version, after_help = AFTER_HELP)]
struct Cli {
    #[command(flatten)]
    args: FitArgs,
}

fn main() {
    if let Err(e) = run(&Cli::parse().args) {
        eprintln!("atf15xx-fit: {e}");
        std::process::exit(1);
    }
}
