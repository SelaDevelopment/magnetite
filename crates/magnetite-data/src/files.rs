use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

static ARCHIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vanilla_data.zip"));

fn archive() -> &'static Mutex<zip::ZipArchive<Cursor<&'static [u8]>>> {
    static A: OnceLock<Mutex<zip::ZipArchive<Cursor<&'static [u8]>>>> = OnceLock::new();
    A.get_or_init(|| {
        Mutex::new(zip::ZipArchive::new(Cursor::new(ARCHIVE)).expect("embedded archive"))
    })
}

// Data pack files by path under data.
type Files = Arc<HashMap<String, Vec<u8>>>;

// Data pack files that replace or add to the embedded data.
static OVERLAY: RwLock<Option<Files>> = RwLock::new(None);

// Registry entries plugins added or changed by path under data.
static ENTRIES: RwLock<Option<Files>> = RwLock::new(None);

/// Lays the file of one registry entry over everything else.
pub fn set_entry(path: &str, json: Vec<u8>) {
    let mut entries = ENTRIES.write().unwrap_or_else(|e| e.into_inner());
    let mut all = entries.as_deref().cloned().unwrap_or_default();
    all.insert(path.to_owned(), json);
    *entries = Some(Arc::new(all));
}

/// Sets the data pack files laid over the embedded data.
pub fn set_overlay(files: HashMap<String, Vec<u8>>) {
    let v = (!files.is_empty()).then(|| Arc::new(files));
    *OVERLAY.write().unwrap_or_else(|e| e.into_inner()) = v;
}

fn overlay() -> Option<Files> {
    OVERLAY.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn entries() -> Option<Files> {
    ENTRIES.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn read(name: &str) -> Option<Vec<u8>> {
    if let Some(rest) = name.strip_prefix("data/")
        && let Some(b) = entries()
            .and_then(|o| o.get(rest).cloned())
            .or_else(|| overlay().and_then(|o| o.get(rest).cloned()))
    {
        return Some(b);
    }
    let mut zip = archive().lock().unwrap_or_else(|e| e.into_inner());
    let mut file = zip.by_name(name).ok()?;
    let mut out = Vec::with_capacity(file.size() as usize);
    file.read_to_end(&mut out).ok()?;
    Some(out)
}

/// A file under data/minecraft.
pub fn data(path: &str) -> Option<Vec<u8>> {
    read(&format!("data/{path}"))
}

/// A file under data/minecraft from the embedded vanilla data.
pub fn vanilla_data(path: &str) -> Option<Vec<u8>> {
    let mut zip = archive().lock().unwrap_or_else(|e| e.into_inner());
    let mut file = zip.by_name(&format!("data/{path}")).ok()?;
    let mut out = Vec::with_capacity(file.size() as usize);
    file.read_to_end(&mut out).ok()?;
    Some(out)
}

/// A data file parsed as JSON.
pub fn data_json(path: &str) -> Option<serde_json::Value> {
    serde_json::from_slice(&data(path)?).ok()
}

/// A report file.
pub fn report(path: &str) -> Option<Vec<u8>> {
    read(&format!("reports/{path}"))
}

/// Paths under data/minecraft that start with a prefix.
pub fn list(prefix: &str) -> Vec<String> {
    let zip = archive().lock().unwrap_or_else(|e| e.into_inner());
    let full = format!("data/{prefix}");
    let mut out: Vec<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| n.starts_with(&full))
        .map(|n| n["data/".len()..].to_owned())
        .collect();
    for o in [overlay(), entries()].into_iter().flatten() {
        out.extend(o.keys().filter(|k| k.starts_with(prefix)).cloned());
    }
    out.sort();
    out.dedup();
    out
}
