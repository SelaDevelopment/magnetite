use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// One data pack read from the datapacks folder.
#[derive(Debug, Clone, Default)]
pub struct Pack {
    /// Pack id such as file/name.
    pub id: String,
    /// Description from pack.mcmeta.
    pub description: String,
    /// Files under data by path such as example/function/a.mcfunction.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Features it needs that no world has.
    pub missing: Vec<String>,
    /// Nobody can turn it off.
    pub always: bool,
}

/// A data pack a plugin brings.
#[derive(Debug, Clone, Default)]
pub struct PluginPack {
    /// The pack.
    pub pack: Pack,
    /// Its pack.mcmeta.
    pub meta: serde_json::Value,
    /// Title as a JSON text.
    pub title: String,
    /// It loads before the other packs.
    pub first: bool,
}

impl PluginPack {
    /// A pack from its pack.mcmeta and its files under data.
    pub fn new(id: &str, title: &str, mcmeta: &[u8], files: BTreeMap<String, Vec<u8>>) -> Self {
        let mut pack = Pack {
            id: id.to_owned(),
            files,
            ..Pack::default()
        };
        pack.files.retain(|path, _| wanted(path));
        read_mcmeta(&mut pack, mcmeta);
        Self {
            pack,
            meta: serde_json::from_slice(mcmeta).unwrap_or_default(),
            title: title.to_owned(),
            first: false,
        }
    }
}

/// What plugins did to the packs of one datapacks folder.
#[derive(Debug, Clone, Default)]
pub struct PluginPacks {
    /// Packs they brought.
    pub packs: Vec<PluginPack>,
    /// Ids of packs they took out.
    pub hidden: Vec<String>,
}

// Plugin packs by datapacks folder.
static PLUGINS: RwLock<BTreeMap<PathBuf, PluginPacks>> = RwLock::new(BTreeMap::new());

/// The plugin packs of a datapacks folder.
pub fn plugin_packs(dir: &Path) -> PluginPacks {
    let all = PLUGINS.read().unwrap_or_else(|e| e.into_inner());
    all.get(dir).cloned().unwrap_or_default()
}

/// Changes the plugin packs of a datapacks folder.
pub fn edit_plugin_packs<R>(dir: &Path, edit: impl FnOnce(&mut PluginPacks) -> R) -> R {
    let mut all = PLUGINS.write().unwrap_or_else(|e| e.into_inner());
    edit(all.entry(dir.to_owned()).or_default())
}

/// The packs a world turned on and off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackChoice {
    /// Enabled packs in order.
    pub on: Vec<String>,
    /// Disabled packs. None when nobody wrote them down.
    pub off: Option<Vec<String>>,
}

impl PackChoice {
    /// Turns these packs on and every other known one off.
    pub fn new(on: Vec<String>, known: &[String]) -> Self {
        let off = known.iter().filter(|id| !on.contains(id)).cloned();
        Self {
            off: Some(off.collect()),
            on,
        }
    }

    /// The packs to load in order. New packs come last.
    pub fn order(&self, known: &[String]) -> Vec<String> {
        let mut out = self.on.clone();
        out.retain(|id| known.contains(id));
        if let Some(off) = &self.off {
            let new = |id: &&String| !off.contains(id) && !self.on.contains(id);
            out.extend(known.iter().filter(new).cloned());
        }
        out
    }
}

/// The packs a world loads in order.
pub fn chosen(all: &[Pack], choice: Option<&PackChoice>) -> Vec<Pack> {
    let known: Vec<String> = all.iter().map(|p| p.id.clone()).collect();
    let mut order = choice.map_or_else(|| known.clone(), |c| c.order(&known));
    let forced = all.iter().filter(|p| p.always);
    for id in forced.map(|p| &p.id) {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    let find = |id: &String| all.iter().find(|p| &p.id == id);
    let fits = |p: &&Pack| p.missing.is_empty();
    order
        .iter()
        .filter_map(find)
        .filter(fits)
        .cloned()
        .collect()
}

/// Features a pack needs that no world has.
pub fn missing_features(meta: &serde_json::Value) -> Vec<String> {
    let all = meta
        .pointer("/features/enabled")
        .and_then(serde_json::Value::as_array);
    let named = all.into_iter().flatten().map(|f| {
        let name = f.as_str().unwrap_or("");
        match name.split_once(':') {
            Some(_) => name.to_owned(),
            None => format!("minecraft:{name}"),
        }
    });
    let named: Vec<String> = named.collect();
    let known = |f: &String| f == VANILLA || EXPERIMENTS.contains(&f.as_str());
    // One unknown name voids the whole list.
    if !named.iter().all(known) {
        return Vec::new();
    }
    named.into_iter().filter(|f| f != VANILLA).collect()
}

const VANILLA: &str = "minecraft:vanilla";
const EXPERIMENTS: [&str; 3] = [
    "minecraft:trade_rebalance",
    "minecraft:redstone_experiments",
    "minecraft:minecart_improvements",
];

// True for the template of a structure.
fn is_template(path: &str) -> bool {
    let rest = path.split_once('/').map_or("", |(_, rest)| rest);
    rest.starts_with("structure/") && rest.ends_with(".nbt")
}

fn wanted(path: &str) -> bool {
    path.ends_with(".mcfunction") || path.ends_with(".json") || is_template(path)
}

// Reads the description and the features of a pack.
fn read_mcmeta(pack: &mut Pack, mcmeta: &[u8]) {
    let v: serde_json::Value = serde_json::from_slice(mcmeta).unwrap_or_default();
    pack.description = match v.pointer("/pack/description") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(d) => magnetite_text::Component::from_json(d).plain_text(),
        None => String::new(),
    };
    pack.missing = missing_features(&v);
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
            read_mcmeta(&mut pack, &b);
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

/// The pack.mcmeta of one datapack by id. None if unreadable.
pub fn read_meta(dir: &Path, id: &str) -> Option<serde_json::Value> {
    let plugins = plugin_packs(dir);
    if let Some(p) = plugins.packs.iter().find(|p| p.pack.id == id) {
        return Some(p.meta.clone());
    }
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

/// Reads the packs of plugins and every pack in the datapacks folder of a world.
pub fn load_packs(dir: &Path) -> Vec<Pack> {
    let plugins = plugin_packs(dir);
    let (first, last): (Vec<_>, Vec<_>) = plugins.packs.into_iter().partition(|p| p.first);
    let mut out: Vec<Pack> = first.into_iter().map(|p| p.pack).collect();
    out.extend(read_folder(dir));
    out.extend(last.into_iter().map(|p| p.pack));
    out.retain(|p| !plugins.hidden.contains(&p.id));
    out
}

fn read_folder(dir: &Path) -> Vec<Pack> {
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
                ..Pack::default()
            };
            read_mcmeta(&mut pack, &meta);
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

    #[test]
    fn plugins_bring_and_hide_packs() {
        let dir =
            std::env::temp_dir().join(format!("magnetite-plugin-packs-{}", std::process::id()));
        let meta = br#"{"pack":{"description":"Hi"}}"#;
        let files = |path: &str| BTreeMap::from([(path.to_owned(), b"{}".to_vec())]);
        edit_plugin_packs(&dir, |p| {
            let low = PluginPack::new("a/low", "low", meta, files("ex/recipe/a.json"));
            let high = PluginPack::new("a/high", "high", meta, files("ex/texture.png"));
            p.packs = vec![high, PluginPack { first: true, ..low }];
        });
        let ids = |packs: Vec<Pack>| packs.into_iter().map(|p| p.id).collect::<Vec<_>>();
        let all = load_packs(&dir);
        assert_eq!(all[0].files.len(), 1);
        assert!(all[1].files.is_empty(), "no data of the game");
        assert_eq!(ids(all), ["a/low", "a/high"]);
        assert!(read_meta(&dir, "a/low").is_some() && read_meta(&dir, "a/no").is_none());
        let off = PackChoice::new(Vec::new(), &["a/low".to_owned(), "a/high".to_owned()]);
        assert!(chosen(&load_packs(&dir), Some(&off)).is_empty());
        edit_plugin_packs(&dir, |p| {
            p.packs[0].pack.always = true;
            p.hidden.push("a/low".to_owned());
        });
        assert_eq!(ids(load_packs(&dir)), ["a/high"]);
        assert_eq!(ids(chosen(&load_packs(&dir), Some(&off))), ["a/high"]);
    }

    #[test]
    fn packs_that_need_other_features_stay_off() {
        let features = |names: &[&str]| {
            missing_features(&serde_json::json!({ "features": { "enabled": names } }))
        };
        assert!(features(&["minecraft:vanilla"]).is_empty());
        assert_eq!(features(&["vanilla", "trade_rebalance"]), [EXPERIMENTS[0]]);
        assert!(features(&["trade_rebalance", "nothing"]).is_empty());
        let pack = |id: &str, missing: &[&str]| Pack {
            id: id.to_owned(),
            missing: missing.iter().map(|f| (*f).to_owned()).collect(),
            ..Pack::default()
        };
        let all = [pack("a", &[]), pack("b", &EXPERIMENTS[..1]), pack("c", &[])];
        let ids = |choice: Option<&PackChoice>| -> Vec<String> {
            chosen(&all, choice).into_iter().map(|p| p.id).collect()
        };
        assert_eq!(ids(None), ["a", "c"]);
        let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let old = PackChoice {
            on: names(&["c", "b"]),
            off: None,
        };
        assert_eq!(ids(Some(&old)), ["c"]);
        let some = PackChoice::new(names(&["c"]), &names(&["b", "c"]));
        assert_eq!(some.off, Some(names(&["b"])));
        assert_eq!(
            ids(Some(&some)),
            ["c", "a"],
            "a new pack turns on by itself"
        );
    }
}
