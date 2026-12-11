use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

/// One data pack read from the datapacks folder.
#[derive(Debug, Clone, Default)]
pub struct Pack {
    /// Pack id such as file/name.
    pub id: String,
    /// Description from pack.mcmeta.
    pub description: String,
    /// Files under data by path such as example/function/a.mcfunction.
    pub files: BTreeMap<String, Vec<u8>>,
}

fn wanted(path: &str) -> bool {
    path.ends_with(".mcfunction") || path.ends_with(".json")
}

fn description(mcmeta: &[u8]) -> String {
    let v: serde_json::Value = serde_json::from_slice(mcmeta).unwrap_or_default();
    match v.pointer("/pack/description") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(d) => magnetite_text::Component::from_json(d).plain_text(),
        None => String::new(),
    }
}

fn read_dir(root: &Path, dir: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            read_dir(root, &p, files);
        } else if let Ok(rel) = p.strip_prefix(root) {
            let rel = rel.to_string_lossy().replace('\\', "/");
            if wanted(&rel)
                && let Ok(b) = std::fs::read(&p)
            {
                files.insert(rel, b);
            }
        }
    }
}

fn read_zip(path: &Path) -> Option<Pack> {
    let f = std::fs::File::open(path).ok()?;
    let mut zip = zip::ZipArchive::new(f).ok()?;
    let mut pack = Pack::default();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).ok()?;
        let name = file.name().ok()?.into_owned();
        if name == "pack.mcmeta" {
            let mut b = Vec::new();
            file.read_to_end(&mut b).ok()?;
            pack.description = description(&b);
        } else if let Some(rest) = name.strip_prefix("data/")
            && wanted(rest)
        {
            let mut b = Vec::new();
            file.read_to_end(&mut b).ok()?;
            pack.files.insert(rest.to_owned(), b);
        }
    }
    Some(pack)
}

/// The pack.mcmeta of one datapack by id, read without the data files. None if unreadable.
pub fn read_meta(dir: &Path, id: &str) -> Option<serde_json::Value> {
    let name = id.strip_prefix("file/")?;
    if name.is_empty() || name.contains(['/', '\u{5c}']) || name == ".." {
        return None;
    }
    let p = dir.join(name);
    let bytes = if p.is_dir() {
        std::fs::read(p.join("pack.mcmeta")).ok()?
    } else {
        let f = std::fs::File::open(&p).ok()?;
        let mut zip = zip::ZipArchive::new(f).ok()?;
        let mut file = zip.by_name("pack.mcmeta").ok()?;
        let mut b = Vec::new();
        file.read_to_end(&mut b).ok()?;
        b
    };
    serde_json::from_slice(&bytes).ok()
}

/// Reads every data pack folder and zip under the world datapacks directory, sorted by name.
pub fn load_packs(dir: &Path) -> Vec<Pack> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    let mut out = Vec::new();
    for e in entries {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            let Ok(meta) = std::fs::read(p.join("pack.mcmeta")) else {
                continue;
            };
            let mut pack = Pack {
                id: format!("file/{name}"),
                description: description(&meta),
                files: BTreeMap::new(),
            };
            read_dir(&p.join("data"), &p.join("data"), &mut pack.files);
            out.push(pack);
        } else if name.ends_with(".zip")
            && let Some(mut pack) = read_zip(&p)
        {
            pack.id = format!("file/{name}");
            out.push(pack);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_folder_packs() {
        let dir = std::env::temp_dir().join(format!("magnetite-packs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pack = dir.join("demo");
        std::fs::create_dir_all(pack.join("data/ex/function")).unwrap();
        std::fs::write(
            pack.join("pack.mcmeta"),
            r#"{"pack":{"description":"Hi","pack_format":1}}"#,
        )
        .unwrap();
        std::fs::write(pack.join("data/ex/function/a.mcfunction"), "say hi").unwrap();
        let packs = load_packs(&dir);
        assert_eq!(packs.len(), 1);
        assert_eq!(packs[0].id, "file/demo");
        assert_eq!(packs[0].description, "Hi");
        assert!(packs[0].files.contains_key("ex/function/a.mcfunction"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
