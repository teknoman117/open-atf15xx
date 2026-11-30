//! `atf15xx-tool`: one command line for ATF15xx CPLDs: the design flow (`build` from Verilog,
//! `fit` from a `.tt2` netlist, `fit-json`, `yosys-script`; spec F4, F9), programming files (the
//! ATMISP-compatible `svf`, `chain`, `jed`; spec §10), programming (`program`, `erase`), in-circuit
//! debugging over JTAG (`part`, `idcode`, `probe`, `sample`, `watch`, `capture`, `drive`, `seq`;
//! spec D1), and the device configuration as text (`config show|build|diff`; spec
//! `docs/architecture/config/`).
mod cli_config;
mod cli_flow;
mod cli_isp;
mod cli_jtag;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "atf15xx-tool",
    version,
    about = "Open toolchain for ATF15xx CPLDs: build from Verilog or fit a .tt2, programming files (ATMISP-compatible SVF), programming and in-circuit debugging (JTAG boundary scan)"
)]
struct Cli {
    #[command(flatten)]
    jtag: cli_jtag::JtagArgs,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(flatten)]
    Flow(cli_flow::Cmd),
    #[command(flatten)]
    Isp(cli_isp::Cmd),
    #[command(flatten)]
    Jtag(cli_jtag::Cmd),
    /// The device configuration as text: show a JED as text, build a JED from text, diff two
    #[command(subcommand)]
    Config(cli_config::ConfigCmd),
}

fn main() {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Flow(cmd) => match cli_flow::run(cmd) {
            Ok(0) => {}
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        },
        Cmd::Isp(cmd) => {
            if let Err(e) = cli_isp::run(cmd) {
                eprintln!("error: {}", e.to_string().replace('\n', " "));
                std::process::exit(e.exit_code());
            }
        }
        Cmd::Config(cmd) => match cli_config::run(cmd) {
            Ok(true) => {}
            Ok(false) => std::process::exit(1),
            Err(e) => {
                eprintln!("Error: {e:#}");
                std::process::exit(2);
            }
        },
        Cmd::Jtag(cmd) => {
            if let Err(e) = cli_jtag::run(&cli.jtag, cmd) {
                eprintln!("Error: {e:#}");
                std::process::exit(1);
            }
        }
    }
}
