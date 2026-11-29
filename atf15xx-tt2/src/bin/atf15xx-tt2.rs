//! `atf15xx-tt2`: check, reformat and summarise CUPL `.tt2` files (spec F3).
use atf15xx_tt2::{Role, Tt2};
use clap::{Parser, Subcommand};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "atf15xx-tt2", version, about = "Check, reformat and summarise CUPL .tt2 files (spec F3)")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Read each file, apply the semantic rules (F3.5) and say whether the canonical writer
    /// reproduces it byte for byte. Exit 1 if any file has an error.
    Check {
        files: Vec<PathBuf>,
        /// Also fail (exit 1) when a file is not in canonical layout.
        #[arg(long)]
        canonical: bool,
    },
    /// Rewrite a file in the canonical layout (F3.6).
    Fmt {
        file: PathBuf,
        /// Output file (default: standard output).
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Summarise a file: device, properties, and every signal with its pin/node and functions.
    Info { file: PathBuf },
}

fn read(p: &PathBuf) -> Result<(Vec<u8>, Tt2), String> {
    let raw = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let t = Tt2::parse_bytes(&raw).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok((raw, t))
}

fn run(cli: Cli) -> Result<bool, String> {
    match cli.cmd {
        Cmd::Check { files, canonical } => {
            let mut ok = true;
            for f in &files {
                let (raw, t) = match read(f) {
                    Ok(x) => x,
                    Err(e) => {
                        eprintln!("{e}");
                        ok = false;
                        continue;
                    }
                };
                let probs = t.check();
                let same = t.to_bytes() == raw;
                let errors = probs.iter().filter(|p| p.is_error()).count();
                println!(
                    "{}: {} inputs, {} outputs, {} cubes; {} error(s), {} warning(s); {}",
                    f.display(),
                    t.inputs.len(),
                    t.outputs.len(),
                    t.cubes.len(),
                    errors,
                    probs.len() - errors,
                    if same { "canonical" } else { "not canonical (atf15xx-tt2 fmt rewrites it)" }
                );
                for p in &probs {
                    println!("  {p}");
                }
                ok &= errors == 0 && (same || !canonical);
            }
            Ok(ok)
        }
        Cmd::Fmt { file, output } => {
            let (_, t) = read(&file)?;
            match output {
                Some(o) => std::fs::write(&o, t.to_bytes()).map_err(|e| format!("{}: {e}", o.display()))?,
                None => {
                    use std::io::Write;
                    std::io::stdout().write_all(&t.to_bytes()).map_err(|e| e.to_string())?;
                }
            }
            Ok(true)
        }
        Cmd::Info { file } => {
            let (_, t) = read(&file)?;
            println!("device   {}", t.device().unwrap_or("(none)"));
            println!("title    {}", t.title().unwrap_or("(none)"));
            for (k, v) in t.atmel_properties() {
                println!("property {k} {v}");
            }
            let mut funcs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
            for (i, l) in t.outputs.iter().enumerate() {
                let what = match l.role() {
                    Some(Role::Data(s)) => format!("{s:?}{}", if l.active_low { " (active low)" } else { "" }).to_lowercase(),
                    Some(r) => format!("{r:?}").to_lowercase(),
                    None => format!(".{}", l.suffix.as_ref().map_or("", |s| s.as_str())),
                };
                funcs.entry(&l.name).or_default().push(format!("{what}: {} PT", t.cover(i).len()));
            }
            for d in t.pins() {
                let at = d.number.map_or("floating".to_string(), |n| format!("pin {n}"));
                let f = funcs.get(d.name.as_str()).map_or("input".to_string(), |v| v.join(", "));
                println!("pin      {:<20} {:<9} {f}", d.name, at);
            }
            for d in t.nodes() {
                let at = d.number.map_or("floating".to_string(), |n| format!("node {n}"));
                let f = funcs.get(d.name.as_str()).map_or("-".to_string(), |v| v.join(", "));
                println!("node     {:<20} {:<9} {f}", d.name, at);
            }
            Ok(true)
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("atf15xx-tt2: {e}");
            ExitCode::from(2)
        }
    }
}
