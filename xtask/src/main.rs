// Developer tasks. Run cargo xtask help for usage.

mod fixtures;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser)]
#[command(about = "Magnetite developer tasks")]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Extract vanilla data from a server jar into generated
    Extract {
        /// Path to the vanilla server jar
        #[arg(long)]
        jar: PathBuf,
    },
    /// Write golden packet bytes from vanilla codecs
    Oracle,
    /// Write every vanilla comparison file the tests read into generated/oracle
    Fixtures {
        /// Dump processes that run at once
        #[arg(long, default_value_t = 3)]
        jobs: usize,
    },
    /// Decompile the vanilla jar into reference for local reading
    Decompile,
    /// Build rustdoc, Javadoc and the book
    Docs,
    /// Build the plugin bridge bundle
    Java,
    /// Build the server for this host and pack it with its start script into the release folder
    Dist,
    /// Build the Windows and Linux release zips into the release folder
    Release {
        /// Prebuilt Linux x86_64 binary with the bridge embedded to pack instead of building one
        #[arg(long)]
        linux: Option<PathBuf>,
        /// Prebuilt Windows x86_64 binary with the bridge embedded to pack instead of building one
        #[arg(long)]
        windows: Option<PathBuf>,
    },

    /// Check every Rust packet sample against vanilla codecs
    Roundtrip {
        /// Output folder under generated/oracle
        #[arg(long, default_value = "main")]
        name: String,
    },
}

// Dumps Rust samples.
fn oracle_script() -> Result<PathBuf> {
    let script = root()
        .join("java/magnetite-oracle/build/install/magnetite-oracle/bin")
        .join(if cfg!(windows) {
            "magnetite-oracle.bat"
        } else {
            "magnetite-oracle"
        });
    if !script.exists() || std::env::var_os("MAGNETITE_ORACLE_REBUILD").is_some() {
        gradle(":magnetite-oracle:installDist")?;
    }
    Ok(script)
}

// Runs a vanilla dump tool with generated as the working directory.
fn oracle_tool(args: &[&str]) -> Result<()> {
    run(Command::new(oracle_script()?)
        .arg("tool")
        .args(args)
        .current_dir(root().join("generated")))
}

fn roundtrip(name: &str) -> Result<()> {
    let script = oracle_script()?;
    let dir = root().join("generated/oracle").join(name);
    fs::create_dir_all(&dir)?;
    let samples = dir.join("samples.json");
    let result = dir.join("result.json");
    run(Command::new("cargo")
        .args([
            "test",
            "-p",
            "magnetite-protocol",
            "--test",
            "roundtrip",
            "dump_samples",
            "--",
            "--exact",
        ])
        .env("MAGNETITE_SAMPLES_OUT", &samples)
        .current_dir(root()))?;
    let mut cmd = Command::new(&script);
    run(cmd
        .arg("roundtrip")
        .arg(&samples)
        .arg(&result)
        .env("JAVA_OPTS", "-Xmx2g")
        .current_dir(root().join("generated")))
}

const START_SH: &str = "#!/usr/bin/env bash
# Starts Magnetite from this folder. Extra arguments such as --port go to the server.
cd \"$(dirname \"$0\")\" || exit 1
chmod +x ./magnetite 2>/dev/null
exec ./magnetite \"$@\"
";

const START_BAT: &str = "@echo off
rem Starts Magnetite from this folder. Extra arguments such as --port go to the server.
cd /d \"%~dp0\"
magnetite.exe %*
";

// One release platform with its archive name, binary and start script.
struct Platform {
    name: &'static str,
    binary: &'static str,
    script: &'static str,
    script_text: &'static str,
}

const WINDOWS: Platform = Platform {
    name: "windows-x86_64",
    binary: "magnetite.exe",
    script: "start.bat",
    script_text: START_BAT,
};

const LINUX: Platform = Platform {
    name: "linux-x86_64",
    binary: "magnetite",
    script: "start.sh",
    script_text: START_SH,
};

// Hosting sites refuse files from 100 MB.
const MAX_RELEASE_FILE: u64 = 100_000_000;

// Linux builds link against glibc 2.28 through zig so older distributions run them too.
const LINUX_TARGET: &str = "x86_64-unknown-linux-gnu";

impl Platform {
    // The platform of the machine running xtask.
    fn host() -> Result<&'static Platform> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("windows", "x86_64") => Ok(&WINDOWS),
            ("linux", "x86_64") => Ok(&LINUX),
            (os, arch) => bail!("releases are built on x86_64 Windows or Linux, not {os} {arch}"),
        }
    }

    // Packs only the binary and the start script into magnetite-<platform>.zip.
    fn pack(&self, binary: &Path, out: &Path) -> Result<PathBuf> {
        let data = fs::read(binary).with_context(|| format!("reading {}", binary.display()))?;
        fs::create_dir_all(out)?;
        let path = out.join(format!("magnetite-{}.zip", self.name));
        let mut zip = zip::ZipWriter::new(fs::File::create(&path)?);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o755);
        zip.start_file(self.binary, opts)?;
        zip.write_all(&data)?;
        // Batch files keep Windows line endings.
        let script = if self.script.ends_with(".bat") {
            self.script_text.replace('\n', "\r\n")
        } else {
            self.script_text.to_owned()
        };
        zip.start_file(self.script, opts)?;
        zip.write_all(script.as_bytes())?;
        zip.finish()?;
        let size = fs::metadata(&path)?.len();
        if size >= MAX_RELEASE_FILE {
            bail!(
                "{} is {size} bytes, release files must stay below 100 MB",
                path.display()
            );
        }
        eprintln!("{:>8.1} MB  {}", size as f64 / 1e6, path.display());
        Ok(path)
    }
}

// Builds the plugin bridge bundle that release binaries embed and unpack on first start.
fn bridge_bundle() -> Result<PathBuf> {
    gradle(":magnetite-bridge:bundle")?;
    Ok(root().join("java/magnetite-bridge/build/bundle"))
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root().join("target"), |d| root().join(d))
}

fn has_zigbuild() -> bool {
    Command::new("cargo")
        .args(["zigbuild", "--help"])
        .output()
        .is_ok_and(|o| o.status.success())
}

// Builds the release server for this host with the bridge embedded and returns the binary.
fn build_host(bundle: &Path) -> Result<PathBuf> {
    // Release builds use mimalloc.
    let args = [
        "--locked",
        "--release",
        "-p",
        "magnetite",
        "--features",
        "mimalloc",
    ];
    let mut cmd = Command::new("cargo");
    cmd.env("MAGNETITE_EMBED_LIBRARIES", bundle)
        .current_dir(root());
    let dir = if cfg!(target_os = "linux") {
        // Line tables stay out of the Linux binary to keep the archive small.
        cmd.env("CARGO_PROFILE_RELEASE_STRIP", "debuginfo");
        if has_zigbuild() {
            let target = format!("{LINUX_TARGET}.2.28");
            cmd.arg("zigbuild").args(args).args(["--target", &target]);
            target_dir().join(LINUX_TARGET).join("release")
        } else if std::env::var_os("CI").is_some() {
            bail!("published Linux builds need cargo-zigbuild with zig for an old glibc");
        } else {
            eprintln!(
                "cargo-zigbuild with zig is missing, so the binary needs the glibc of this machine or newer"
            );
            cmd.arg("build").args(args);
            target_dir().join("release")
        }
    } else {
        cmd.arg("build").args(args);
        target_dir().join("release")
    };
    run(&mut cmd)?;
    Ok(dir.join(format!("magnetite{}", std::env::consts::EXE_SUFFIX)))
}

fn dist() -> Result<()> {
    let platform = Platform::host()?;
    let binary = build_host(&bridge_bundle()?)?;
    platform.pack(&binary, &root().join("release"))?;
    Ok(())
}

// Builds the Linux binary inside WSL. Paths reach WSL through WSLENV.
const WSL_LINUX_BUILD: &str = r#"set -euo pipefail
cd "$MAGNETITE_REPO"
cargo="$HOME/.cargo/bin/cargo"
[ -x "$cargo" ] || cargo=cargo
export CARGO_TARGET_DIR="$HOME/.cache/magnetite-target"
export CARGO_PROFILE_RELEASE_STRIP=debuginfo
target=x86_64-unknown-linux-gnu
if "$cargo" zigbuild --help >/dev/null 2>&1 && { command -v zig >/dev/null || python3 -c "import ziglang" 2>/dev/null; }; then
  "$cargo" zigbuild --locked --release -p magnetite --features mimalloc --target "$target.2.28"
else
  echo "cargo-zigbuild with zig is not in WSL, so the Linux binary needs the glibc of this distro or newer" >&2
  "$cargo" build --locked --release -p magnetite --features mimalloc --target "$target"
fi
mkdir -p "$MAGNETITE_LINUX_OUT"
cp "$CARGO_TARGET_DIR/$target/release/magnetite" "$MAGNETITE_LINUX_OUT/magnetite"
"#;

// The Linux server binary built in WSL.
fn build_linux_in_wsl(bundle: &Path) -> Result<PathBuf> {
    let out = root().join("target/linux-x86_64");
    fs::create_dir_all(&out)?;
    let bin = out.join("magnetite");
    if bin.exists() {
        fs::remove_file(&bin)?;
    }
    let mut wslenv = std::env::var("WSLENV").unwrap_or_default();
    for var in [
        "MAGNETITE_REPO/p",
        "MAGNETITE_EMBED_LIBRARIES/p",
        "MAGNETITE_LINUX_OUT/p",
        "CARGO_BUILD_JOBS",
    ] {
        if !wslenv.is_empty() {
            wslenv.push(':');
        }
        wslenv.push_str(var);
    }
    run(Command::new("wsl.exe")
        .args(["-e", "bash", "-lc", WSL_LINUX_BUILD])
        .env("MAGNETITE_REPO", root())
        .env("MAGNETITE_EMBED_LIBRARIES", bundle)
        .env("MAGNETITE_LINUX_OUT", &out)
        .env("WSLENV", wslenv))
    .context("the Linux build needs WSL with Rust, or pass --linux with a prebuilt binary")?;
    if !bin.is_file() {
        bail!("the WSL build left no binary at {}", bin.display());
    }
    Ok(bin)
}

fn build_release(linux: Option<PathBuf>, windows: Option<PathBuf>) -> Result<()> {
    Platform::host()?;
    let bundle = bridge_bundle()?;
    let host = build_host(&bundle)?;
    // Every release has both platforms.
    let (win, lin) = if cfg!(windows) {
        let lin = match linux {
            Some(bin) => bin,
            None => build_linux_in_wsl(&bundle)?,
        };
        (host, lin)
    } else {
        let Some(win) = windows else {
            bail!(
                "a Linux host cannot build the Windows binary, pass --windows with one built on Windows"
            );
        };
        (win, host)
    };
    let out = root().join("release");
    if out.exists() {
        fs::remove_dir_all(&out)?;
    }
    WINDOWS.pack(&win, &out)?;
    LINUX.pack(&lin, &out)?;
    Ok(())
}

fn build_java() -> Result<()> {
    gradle(":magnetite-bridge:bundle")
}

const VINEFLOWER: &str =
    "https://repo1.maven.org/maven2/org/vineflower/vineflower/1.12.0/vineflower-1.12.0.jar";
const VINEFLOWER_SHA256: &str = "1dfcfe974395734fa467ce620661c7623d05ba83670de0529b1fbd63ff548b9d";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn java() -> PathBuf {
    std::env::var_os("JAVA_HOME")
        .map_or_else(|| "java".into(), |h| Path::new(&h).join("bin").join("java"))
}

fn run(cmd: &mut Command) -> Result<()> {
    eprintln!("> {cmd:?}");
    let status = cmd
        .status()
        .with_context(|| format!("failed to start {:?}", cmd.get_program()))?;
    if !status.success() {
        bail!("{:?} exited with {status}", cmd.get_program());
    }
    Ok(())
}

fn gradle(task: &str) -> Result<()> {
    let program = if cfg!(windows) {
        "gradle.bat"
    } else {
        "gradle"
    };
    run(Command::new(program)
        .arg(task)
        .arg("--console=plain")
        .current_dir(root().join("java")))
}

// Copies the server jar nested inside the bundler jar to generated/lib/server.jar.
fn unpack_structures(server_jar: &Path, out: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(server_jar)?)?;
    let mut count = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name()?.into_owned();
        let dest = if name.starts_with("data/minecraft/structure/") && name.ends_with(".nbt") {
            out.join(&name)
        } else if name == "assets/minecraft/lang/en_us.json" {
            out.join("lang/en_us.json")
        } else {
            continue;
        };
        fs::create_dir_all(dest.parent().unwrap())?;
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        fs::write(dest, buf)?;
        count += 1;
    }
    eprintln!("unpacked {count} structure templates and language files");
    Ok(())
}

fn unpack_inner_jar(jar: &Path, out: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(jar)?)?;
    let mut list = String::new();
    zip.by_name("META-INF/versions.list")
        .context("not a bundler jar")?
        .read_to_string(&mut list)?;
    let inner = list
        .lines()
        .next()
        .and_then(|l| l.split('\t').nth(2))
        .context("empty versions list")?;
    let mut entry = zip.by_name(&format!("META-INF/versions/{inner}"))?;
    fs::create_dir_all(out.parent().unwrap())?;
    let mut buf = Vec::new();
    entry.read_to_end(&mut buf)?;
    fs::File::create(out)?.write_all(&buf)?;
    eprintln!("unpacked {inner} to {}", out.display());
    Ok(())
}

fn extract(jar: &Path) -> Result<()> {
    let jar = fs::canonicalize(jar).with_context(|| format!("jar not found {}", jar.display()))?;
    let generated = root().join("generated");
    let bundler = generated.join("bundler");
    fs::create_dir_all(&bundler)?;
    // The data generator also unpacks libraries next to its working directory.
    run(Command::new(java())
        .arg("-DbundlerMainClass=net.minecraft.data.Main")
        .arg("-jar")
        .arg(&jar)
        .args(["--reports", "--server", "--output", "../vanilla"])
        .current_dir(&bundler))?;
    unpack_inner_jar(&jar, &generated.join("lib/server.jar"))?;
    unpack_structures(
        &generated.join("lib/server.jar"),
        &generated.join("vanilla"),
    )?;
    gradle(":magnetite-extractor:run")?;
    oracle_tool(&["CommandTrees", "extracted/commands"])?;
    let version = fs::read_to_string(generated.join("extracted/version.json"))?;
    eprintln!("extracted {version}");
    Ok(())
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn decompile() -> Result<()> {
    let generated = root().join("generated");
    let tool = generated.join("tools/vineflower.jar");
    if !tool.exists() {
        fs::create_dir_all(tool.parent().unwrap())?;
        run(Command::new("curl")
            .args(["-fsSLo"])
            .arg(&tool)
            .arg(VINEFLOWER))?;
    }
    if sha256_hex(&fs::read(&tool)?) != VINEFLOWER_SHA256 {
        bail!(
            "{} has the wrong SHA-256, delete it and try again",
            tool.display()
        );
    }
    let server = generated.join("lib/server.jar");
    if !server.exists() {
        bail!("run cargo xtask extract first");
    }
    let out = root().join("reference/src");
    fs::create_dir_all(&out)?;
    let mut cmd = Command::new(java());
    cmd.args(["-Xmx6g", "-jar"])
        .arg(&tool)
        .args(["-dgs=1", "-rsy=1", "-rbr=1", "-lit=1", "-mpm=60"]);
    for lib in jars(&generated.join("bundler/libraries"))? {
        cmd.arg(format!("-e={}", lib.display()));
    }
    run(cmd.arg(&server).arg(&out))
}

fn jars(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if dir.is_dir() {
        for e in fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() {
                out.extend(jars(&p)?);
            } else if p.extension().is_some_and(|x| x == "jar") {
                out.push(p);
            }
        }
    }
    Ok(out)
}

fn docs() -> Result<()> {
    run(Command::new("cargo")
        .args(["doc", "--workspace", "--no-deps"])
        .env("RUSTDOCFLAGS", "-D warnings")
        .current_dir(root()))?;
    gradle("javadoc")?;
    run(Command::new("mdbook")
        .args(["build", "docs"])
        .current_dir(root()))
}

fn main() -> Result<()> {
    match Cli::parse().task {
        Task::Extract { jar } => extract(&jar),
        Task::Oracle => gradle(":magnetite-oracle:run"),
        Task::Fixtures { jobs } => fixtures::write(jobs),
        Task::Decompile => decompile(),
        Task::Docs => docs(),
        Task::Java => build_java(),
        Task::Dist => dist(),
        Task::Release { linux, windows } => build_release(linux, windows),
        Task::Roundtrip { name } => roundtrip(&name),
    }
}
