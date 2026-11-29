//! `atf15xx-tool config`: a JEDEC file as its configuration text, a JEDEC file from one, and a
//! field-level diff of two (spec `docs/architecture/config/`, C2/C3).
use anyhow::{anyhow, bail, Context, Result};
use atf15xx_arch::config::{text, Config};
use atf15xx_arch::{jedec, part, Device};
use clap::Subcommand;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum ConfigCmd {
    /// Print the configuration of a JEDEC file (or a configuration file) as text
    Show {
        /// .jed or configuration (.toml) file
        file: PathBuf,
        /// Device (names pins in the comments, sets QP), e.g. ATF1504AS-PLCC44 or P1504C44;
        /// default: the configuration's own, or the one the JED's QP pin count identifies
        #[arg(short, long)]
        device: Option<String>,
        /// List every field, defaults included
        #[arg(long)]
        all: bool,
        /// Output file (default: standard output)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Lower a configuration file to a JEDEC file (our layout, spec F5.0)
    Build {
        /// Configuration (.toml) file
        file: PathBuf,
        /// Output .jed
        #[arg(short, long)]
        output: PathBuf,
        /// Device, if the configuration names none (needed for the JEDEC QP field)
        #[arg(short, long)]
        device: Option<String>,
        /// Date for the JEDEC header (default: now)
        #[arg(long)]
        created: Option<String>,
    },
    /// Field-level differences between two JEDEC or configuration files (exit 1 if any)
    Diff { a: PathBuf, b: PathBuf },
}

/// Read a `.jed` (any JESD3 file: ours, the vendor's, ATMISP's) or a configuration text.
pub fn load(p: &Path, device: Option<&str>) -> Result<Config> {
    let raw = std::fs::read(p).with_context(|| format!("reading {}", p.display()))?;
    let is_jed = raw.contains(&0x02);
    let mut c = if is_jed {
        Config::from_fuses(&jedec::read_bytes(&raw).with_context(|| p.display().to_string())?)
    } else {
        text::parse(&String::from_utf8_lossy(&raw)).with_context(|| p.display().to_string())?
    };
    if let Some(d) = device {
        let part = part::parse(d).map_err(|e| anyhow!(e))?;
        if part.device.family != c.family {
            bail!("{}: an {} configuration, but {d} is an {}", p.display(), c.family, part.device.family);
        }
        c.device = Some(part.device);
    } else if c.device.is_none() && is_jed {
        // the QP pin count names the package when one device of the family has it
        let qp = jedec::pin_count(&String::from_utf8_lossy(&raw));
        let cands: Vec<&'static Device> = Device::all().filter(|d| d.family == c.family && Some(d.pin_count()) == qp).collect();
        if let [d] = cands.as_slice() {
            c.device = Some(d);
        }
    }
    Ok(c)
}

/// Returns `false` when `diff` found differences (exit status 1).
pub fn run(cmd: ConfigCmd) -> Result<bool> {
    match cmd {
        ConfigCmd::Show { file, device, all, output } => {
            let c = load(&file, device.as_deref())?;
            let t = if all { text::write_all(&c) } else { text::write(&c) };
            match output {
                Some(o) => std::fs::write(&o, t).with_context(|| format!("writing {}", o.display()))?,
                None => print!("{t}"),
            }
            Ok(true)
        }
        ConfigCmd::Build { file, output, device, created } => {
            let c = load(&file, device.as_deref())?;
            if c.device.is_none() {
                bail!("{}: no device (give one with -d; the JEDEC QP field needs it)", file.display());
            }
            let created = created.unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
            std::fs::write(&output, c.to_jedec(&created)).with_context(|| format!("writing {}", output.display()))?;
            Ok(true)
        }
        ConfigCmd::Diff { a, b } => {
            let (ca, cb) = (load(&a, None)?, load(&b, None)?);
            if ca.family != cb.family {
                bail!("{} is an {}, {} an {}", a.display(), ca.family, b.display(), cb.family);
            }
            let d = text::diff(&ca, &cb);
            for (k, x, y) in &d {
                println!("{k}: {x} -> {y}");
            }
            println!("{} difference(s)", d.len());
            Ok(d.is_empty())
        }
    }
}
