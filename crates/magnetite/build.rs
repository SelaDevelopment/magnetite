// Packs the plugin bridge libraries into release binaries when MAGNETITE_EMBED_LIBRARIES is set.

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

// The zstd level and window of the archive. The server unpacks it with the default window limit.
const LEVEL: i32 = 19;
const WINDOW_LOG: u32 = 27;
// Bumped when the archive format changes, so an older archive is never taken as current.
const FORMAT: &[u8] = b"zstd-stored-1";

fn collect(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("reading {}: {e}", dir.display()))
        .map(|e| e.expect("directory entry").path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect(&p, base, out);
        } else {
            let name = p
                .strip_prefix(base)
                .expect("inside the bundle")
                .to_string_lossy()
                .replace('\\', "/");
            out.push((name, p));
        }
    }
}

// The jar again with every entry stored, none when it cannot be rewritten as it is.
fn stored(jar: &[u8]) -> Option<Vec<u8>> {
    let mut src = zip::ZipArchive::new(Cursor::new(jar)).ok()?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::with_capacity(jar.len() * 3)));
    for i in 0..src.len() {
        let mut e = src.by_index(i).ok()?;
        let mut opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(e.size() > u64::from(u32::MAX));
        if let Some(t) = e.last_modified() {
            opts = opts.last_modified_time(t);
        }
        if let Some(m) = e.unix_mode() {
            opts = opts.unix_permissions(m);
        }
        let name = e.name().ok()?.into_owned();
        if e.is_dir() {
            out.add_directory(name, opts).ok()?;
        } else {
            out.start_file(name, opts).ok()?;
            std::io::copy(&mut e, &mut out).ok()?;
        }
    }
    Some(out.finish().ok()?.into_inner())
}

fn main() {
    println!("cargo:rerun-if-env-changed=MAGNETITE_EMBED_LIBRARIES");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let bin = out_dir.join("libraries.bin");
    let stamp_file = out_dir.join("libraries.stamp");
    let Some(dir) = std::env::var_os("MAGNETITE_EMBED_LIBRARIES").map(PathBuf::from) else {
        fs::write(&bin, []).expect("writing the archive");
        fs::write(&stamp_file, "").expect("writing the stamp");
        return;
    };
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files = Vec::new();
    collect(&dir, &dir, &mut files);
    assert!(!files.is_empty(), "no libraries in {}", dir.display());
    // FNV-1a over the format, names and contents, so a changed bundle gets a new stamp.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut fnv = |bytes: &[u8]| {
        for &b in bytes {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    };
    fnv(FORMAT);
    let mut contents = Vec::with_capacity(files.len());
    for (name, path) in files {
        // Mojang authlib is downloaded by each server and must never be shipped.
        let file = name.rsplit('/').next().unwrap_or(&name);
        assert!(
            !file.starts_with("authlib-") && !name.contains("com/mojang/authlib"),
            "Mojang authlib must not be embedded, found {name}"
        );
        println!("cargo:rerun-if-changed={}", path.display());
        let data = fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        // Mojang server jar and libraries are downloaded by each server too, with plain jar names.
        for mark in [
            &b"net/minecraft/server/Bootstrap.class"[..],
            b"com/mojang/datafixers/",
        ] {
            assert!(
                !data.windows(mark.len()).any(|w| w == mark),
                "Mojang's server jar or its libraries must not be embedded, found {name}"
            );
        }
        fnv(name.as_bytes());
        fnv(&data);
        contents.push((name, data));
    }
    let stamp = format!("{hash:016x}");
    // The slow compression only runs again when the bundle changed.
    if fs::read_to_string(&stamp_file).is_ok_and(|s| s == stamp)
        && fs::metadata(&bin).is_ok_and(|m| m.len() > 0)
    {
        return;
    }
    let mut archive = Vec::new();
    for (name, data) in contents {
        let data = if name.ends_with(".jar") {
            stored(&data).unwrap_or(data)
        } else {
            data
        };
        archive.extend_from_slice(&u16::try_from(name.len()).expect("short name").to_le_bytes());
        archive.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(&u32::try_from(data.len()).expect("small file").to_le_bytes());
        archive.extend_from_slice(&data);
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4)) as u32;
    let mut enc = zstd::stream::Encoder::new(Vec::new(), LEVEL).expect("zstd encoder");
    enc.long_distance_matching(true)
        .expect("zstd long matching");
    enc.window_log(WINDOW_LOG).expect("zstd window");
    enc.include_checksum(true).expect("zstd checksum");
    enc.multithread(threads).expect("zstd threads");
    enc.write_all(&archive).expect("compressing the archive");
    let packed = enc.finish().expect("compressing the archive");
    // The stamp goes last, so a cut build never pairs it with an older archive.
    fs::write(&bin, packed).expect("writing the archive");
    fs::write(&stamp_file, stamp).expect("writing the stamp");
}
