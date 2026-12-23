// What clients tell about themselves in plugin messages.

use anyhow::{Result, bail, ensure};
use magnetite_protocol::{read_string, read_varint};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};

/// Channel on which a client lists the plugin channels it hears.
pub(crate) const REGISTER: &str = "minecraft:register";
/// Channel on which a client stops hearing plugin channels.
pub(crate) const UNREGISTER: &str = "minecraft:unregister";
const BRAND: &str = "minecraft:brand";
const MODS: &str = "minecraft:mod_list";

// Most plugin channels one client lists.
const MAX_CHANNELS: usize = 128;
// The longest name of a plugin channel.
const MAX_CHANNEL: usize = i16::MAX as usize;
const MAX_BRAND: usize = 256;
const MAX_MODS: usize = 8192;
const MAX_MOD_ID: usize = 256;
// Properties of one mod.
const MAX_MOD_PROPERTIES: usize = 32;
const MAX_PROPERTY_ID: usize = 64;
const MAX_PROPERTY_VALUE: usize = 128;
// Properties of all mods of one client.
const MAX_PROPERTIES: usize = 65_536;
// Characters all properties of one client may take.
const MAX_PROPERTY_TEXT: usize = 8_388_608;

// Namespace and path of an identifier.
type Id = (String, String);

/// What one client told about itself.
#[derive(Default)]
pub(crate) struct About {
    brand: Option<String>,
    channels: BTreeSet<String>,
    // Hashes of the mod properties the client listed.
    properties: HashSet<u64>,
    property_text: usize,
    hasher: RandomState,
}

impl About {
    /// The brand or an empty text.
    pub fn brand(&self) -> &str {
        self.brand.as_deref().unwrap_or_default()
    }

    /// Plugin channels the client hears.
    pub fn channels(&self) -> &BTreeSet<String> {
        &self.channels
    }

    /// Reads a plugin message. An error ends the connection.
    pub fn read(&mut self, channel: &str, data: &[u8]) -> Result<()> {
        match channel {
            REGISTER => self.list(data, true),
            UNREGISTER => self.list(data, false),
            BRAND => self.read_brand(data),
            MODS => self.read_mods(data),
            _ => Ok(()),
        }
    }

    fn read_brand(&mut self, mut data: &[u8]) -> Result<()> {
        let brand = read_string(&mut data, MAX_BRAND)?;
        ensure!(data.is_empty(), "the brand has bytes left over");
        if let Some(known) = &self.brand {
            bail!("the brand is already {known}");
        }
        self.brand = Some(brand);
        Ok(())
    }

    // Notes the channels a client lists.
    fn list(&mut self, data: &[u8], on: bool) -> Result<()> {
        let names = data.split(|&b| b == 0).filter(|n| !n.is_empty());
        for name in names {
            let name = String::from_utf8_lossy(name);
            ensure!(
                !on || self.channels.len() < MAX_CHANNELS,
                "too many channels"
            );
            let name = channel_name(&name)?;
            if on {
                self.channels.insert(name.to_owned());
            } else {
                self.channels.remove(name);
            }
        }
        Ok(())
    }

    fn read_mods(&mut self, mut data: &[u8]) -> Result<()> {
        let r = &mut data;
        let mut mods = HashMap::new();
        for _ in 0..count(r, MAX_MODS)? {
            let id = read_id(r, MAX_MOD_ID)?;
            let mut properties = HashMap::new();
            for _ in 0..count(r, MAX_MOD_PROPERTIES)? {
                let key = read_id(r, MAX_PROPERTY_ID)?;
                properties.insert(key, read_string(r, MAX_PROPERTY_VALUE)?);
            }
            mods.insert(id, properties);
        }
        ensure!(r.is_empty(), "the mod list has bytes left over");
        for (id, properties) in mods {
            for (key, value) in properties {
                ensure!(self.properties.len() < MAX_PROPERTIES, "too many mods");
                self.property_text += length(&id) + length(&key) + value.encode_utf16().count();
                ensure!(
                    self.property_text <= MAX_PROPERTY_TEXT,
                    "the mods take too much space"
                );
                let hash = self.hasher.hash_one((&id, &key));
                ensure!(self.properties.insert(hash), "a mod lists a property again");
            }
        }
        Ok(())
    }
}

// The proxy channel goes by an old name in the plugin API.
fn channel_name(name: &str) -> Result<&str> {
    Ok(match name {
        "BungeeCord" => "bungeecord:main",
        "bungeecord:main" => "BungeeCord",
        _ => {
            ensure!(
                name.encode_utf16().count() <= MAX_CHANNEL,
                "a channel name is too long"
            );
            ensure!(name.contains(':'), "a channel has no namespace");
            name
        }
    })
}

fn count(r: &mut &[u8], most: usize) -> Result<usize> {
    let n = usize::try_from(read_varint(r)?)?;
    ensure!(n <= most, "{n} elements exceeded max size of: {most}");
    Ok(n)
}

fn length(id: &Id) -> usize {
    id.0.len() + id.1.len()
}

fn read_id(r: &mut &[u8], most: usize) -> Result<Id> {
    let raw = read_string(r, most)?;
    let (space, path) = match raw.split_once(':') {
        Some((space, path)) if !space.is_empty() => (space, path),
        Some((_, path)) => ("minecraft", path),
        None => ("minecraft", raw.as_str()),
    };
    let plain = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '_' | '.' | '-');
    ensure!(
        space.chars().all(plain) && path.chars().all(|c| plain(c) || c == '/'),
        "{raw} is not an identifier"
    );
    Ok((space.to_owned(), path.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_protocol::{write_string, write_varint};

    type Mods<'a> = &'a [(&'a str, &'a [(&'a str, &'a str)])];

    fn mods(list: Mods<'_>) -> Vec<u8> {
        let mut w = Vec::new();
        write_varint(&mut w, list.len() as i32);
        for (id, properties) in list {
            write_string(&mut w, id);
            write_varint(&mut w, properties.len() as i32);
            for (key, value) in *properties {
                write_string(&mut w, key);
                write_string(&mut w, value);
            }
        }
        w
    }

    #[test]
    fn clients_list_the_channels_they_hear() {
        let mut about = About::default();
        about
            .read(REGISTER, b"shop:main\0shop:other\0bungeecord:main")
            .unwrap();
        about.read(UNREGISTER, b"shop:other").unwrap();
        assert!(about.channels().iter().eq(["BungeeCord", "shop:main"]));
        assert!(about.read(REGISTER, b"nonsense").is_err());
        for i in 2..MAX_CHANNELS {
            about.read(REGISTER, format!("a:{i}").as_bytes()).unwrap();
        }
        assert!(about.read(REGISTER, b"a:last").is_err());
        assert_eq!(about.channels().len(), MAX_CHANNELS);
    }

    #[test]
    fn a_client_names_its_brand_once() {
        let mut brand = Vec::new();
        write_string(&mut brand, "vanilla");
        let mut about = About::default();
        assert_eq!(about.brand(), "");
        about.read(BRAND, &brand).unwrap();
        assert_eq!(about.brand(), "vanilla");
        assert!(about.read(BRAND, &brand).is_err());
        let mut long = Vec::new();
        write_string(&mut long, &"a".repeat(MAX_BRAND + 1));
        assert!(About::default().read(BRAND, &long).is_err());
    }

    #[test]
    fn mod_lists_stay_within_their_limits() {
        let mut about = About::default();
        about
            .read(MODS, &mods(&[("shop", &[("version", "1.0"), ("a:b", "")])]))
            .unwrap();
        assert_eq!(about.properties.len(), 2);
        let text = "minecraftshopminecraftversion1.0minecraftshopab";
        assert_eq!(about.property_text, text.len());
        let again = mods(&[("minecraft:shop", &[("version", "2")])]);
        assert!(about.read(MODS, &again).is_err());

        let refused = |data: &[u8]| About::default().read(MODS, data).is_err();
        let value = "v".repeat(MAX_PROPERTY_VALUE);
        assert!(!refused(&mods(&[("a", &[("b", &value)])])));
        assert!(refused(&mods(&[("a", &[("b", &(value + "v"))])])));
        assert!(refused(&mods(&[("A", &[])])));
        assert!(refused(&mods(&[(&"a".repeat(MAX_MOD_ID + 1), &[])])));
        assert!(refused(&mods(&[(
            "a",
            &[(&"b".repeat(MAX_PROPERTY_ID + 1), "")]
        )])));
        let keys: Vec<String> = (0..=MAX_MOD_PROPERTIES).map(|i| i.to_string()).collect();
        let full: Vec<(&str, &str)> = keys.iter().map(|k| (k.as_str(), "")).collect();
        assert!(!refused(&mods(&[("a", &full[1..])])));
        assert!(refused(&mods(&[("a", &full)])));
        let mut many = Vec::new();
        write_varint(&mut many, MAX_MODS as i32 + 1);
        assert!(refused(&many));
    }

    #[test]
    fn the_text_of_all_mods_is_capped() {
        let mut about = About::default();
        let value = "v".repeat(MAX_PROPERTY_VALUE);
        let keys: Vec<String> = (0..MAX_MOD_PROPERTIES).map(|i| i.to_string()).collect();
        let full: Vec<(&str, &str)> = keys.iter().map(|k| (k.as_str(), &*value)).collect();
        let mut ended = None;
        for i in 0..1000 {
            let names: Vec<String> = (0..16).map(|k| format!("m{i}:{k}")).collect();
            let list: Vec<_> = names.iter().map(|n| (n.as_str(), &full[..])).collect();
            if about.read(MODS, &mods(&list)).is_err() {
                ended = Some(about.properties.len());
                break;
            }
        }
        let per_property = MAX_PROPERTY_TEXT / ended.expect("the cap holds");
        assert!((140..150).contains(&per_property), "{per_property}");
    }
}
