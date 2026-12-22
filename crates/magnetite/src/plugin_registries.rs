// Registry entries, tags and data packs that bootstrappers of plugins add.

use crate::game::Game;
use crate::host::GameHost;
use crate::plugin_gen::Helper;
use magnetite_command::cond::{PluginTags, data_tag_names, tag_lines};
use magnetite_command::datapack::{PluginPack, edit_plugin_packs};
use magnetite_data::network::SyncedEntry;
use magnetite_data::{files, network};
use magnetite_entity::gameevent::{self, GameEvent};
use magnetite_jvm::wire::{WireReader, WireWriter};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// What a bootstrap call asks for.
mod ask {
    pub const ENTRIES: i32 = 0;
    pub const DEFINE: i32 = 1;
    pub const LOAD: i32 = 2;
    pub const TAG_LINES: i32 = 3;
    pub const SET_TAGS: i32 = 4;
    pub const CLEAR_PACKS: i32 = 5;
    pub const ADD_PACK: i32 = 6;
    pub const REMOVE_PACK: i32 = 7;
    pub const USE_PACKS: i32 = 8;
}

const VANILLA: &str = "minecraft:";
const GAME_EVENT: &str = "minecraft:game_event";
// Blocks from which a game event is heard.
const RANGE: &str = "notification_radius";

fn short(id: &str) -> &str {
    id.strip_prefix(VANILLA).unwrap_or(id)
}

// The data file of an entry.
fn path_of(registry: &str, key: &str) -> String {
    format!("{}/{}.json", short(registry), short(key))
}

/// An entry as data packs write it.
fn definition(registry: &str, key: &str) -> Option<Value> {
    network::pack_json(registry, key)
        .cloned()
        .or_else(|| files::data_json(&path_of(registry, key)))
}

/// Every entry of a registry as data packs write it.
fn definitions(registry: &str) -> Option<Vec<(String, Value)>> {
    if registry == GAME_EVENT {
        let range = |e: GameEvent| json!({ RANGE: e.radius() });
        let all = gameevent::all_events().into_iter();
        return Some(all.map(|e| (e.name(), range(e))).collect());
    }
    let known = network::registry(registry)?.entries.iter();
    let read = |e: &SyncedEntry| Some((e.id.clone(), definition(registry, &e.id)?));
    Some(known.filter_map(read).collect())
}

// Puts an entry of a plugin into a registry the clients know.
fn define(registry: &str, key: &str, json: Value) -> Result<(), String> {
    if registry == GAME_EVENT {
        let range = json[RANGE].as_i64().ok_or("the range is missing")?;
        gameevent::define(key, range as i32);
        return Ok(());
    }
    if network::registry(registry).is_none() {
        return Err(format!("{registry} takes no new entries"));
    }
    if registry == "minecraft:enchantment" {
        crate::worlds::check_enchantment(&json)?;
    }
    files::set_entry(&path_of(registry, key), json.to_string().into_bytes());
    let mut shown = json.clone();
    if let Some(fields) = shown.as_object_mut() {
        // Clients never learn where a variant spawns.
        fields.remove("spawn_conditions");
    }
    let nbt = crate::worlds::type_nbt(&shown);
    network::add_pack_entry(registry, key, json, &nbt)
        .map(|_| ())
        .ok_or_else(|| format!("{registry} is unknown"))
}

// The lines of every tag of a registry.
fn write_tags(registry: &str, w: &mut WireWriter) {
    let kind = short(registry);
    let mut names = crate::snapshots::listed(&format!("tags/{kind}"));
    names.extend(data_tag_names(kind));
    names.sort();
    names.dedup();
    w.int(names.len() as i32);
    for name in names {
        let lines = tag_lines(kind, &name);
        w.str(&name).int(lines.len() as i32);
        for line in lines {
            let flags = i32::from(line.tag) | (i32::from(line.required) << 1);
            w.str(&line.id).int(flags);
        }
    }
}

fn read_tags(r: &mut WireReader<'_>) -> Option<PluginTags> {
    let mut out = PluginTags::new();
    for _ in 0..r.int()? {
        let (registry, tag) = (short(r.str()?).to_owned(), r.str()?.to_owned());
        let count = r.int()?;
        let ids: Option<Vec<String>> = (0..count).map(|_| r.str().map(str::to_owned)).collect();
        out.entry(registry).or_default().insert(tag, ids?);
    }
    Some(out)
}

fn read_pack(r: &mut WireReader<'_>) -> Option<PluginPack> {
    let (id, title) = (r.str()?, r.str()?);
    let (always, first) = (r.int()? != 0, r.int()? != 0);
    let meta = r.bytes()?;
    let mut files = BTreeMap::new();
    for _ in 0..r.int()? {
        files.insert(r.str()?.to_owned(), r.bytes()?.to_vec());
    }
    let mut out = PluginPack::new(id, title, meta, files);
    out.first = first;
    out.pack.always = always;
    Some(out)
}

impl Game {
    fn pack_folder(&self) -> PathBuf {
        self.store.root.join("datapacks")
    }

    // Adds the worlds of plugin packs and starts the main world again with their data.
    fn use_pack_worlds(&mut self) {
        let defs = crate::worlds::load_packs(
            &self.store.root,
            self.world.cmd.pack_choice.as_ref(),
            &self.config.level_name,
            self.world.seed,
            self.config.generate_structures,
        );
        magnetite_chunkgen::forget_generators();
        for d in defs {
            if self.worlds.contains(d.id) {
                continue;
            }
            tracing::info!("data pack dimension {} is ready", d.key);
            if self.store.existed {
                let (files, root) = (&self.store.files, &self.store.root);
                crate::world_rules::load(files, root, &d.key, true, &mut self.world);
                crate::skies::load(files, root, &d.key, true, &mut self.world);
            }
            self.worlds.insert(d);
        }
        self.follow_respawn();
        self.publish_worlds();
        let main = crate::worldgen::main_world(&self.config, &self.worlds, &self.store);
        if !self.store.existed {
            self.world.spawn = match &main.chunkgen {
                Some(cg) => main.spawn(&mut Helper::new(self, cg)),
                None => main.spawn(&mut ()),
            };
            self.spawn = crate::worlds::middle(self.world.spawn);
            self.store.save_level(&self.world);
        }
        self.chunkgen = main.chunkgen;
        self.generator = main.generator;
        let mut maps = self.host.maps.get().expect("the maps are set").lock();
        maps.atlas
            .extend(main.atlas.map(|a| (crate::dimension::OVERWORLD, a)));
        if let Some(w) = main.water {
            maps.set_water(w);
        }
    }

    // The packs of plugins join the ones of the world.
    fn use_plugin_packs(&mut self) {
        if crate::worlds::join_packs(&self.store.root, self.world.cmd.pack_choice.as_ref()) {
            self.use_pack_worlds();
        }
        self.world.cmd.loaded = false;
    }
}

impl GameHost {
    /// Handles the host call of bootstrappers. It needs the main window.
    pub(crate) fn bootstrap_data(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        use crate::world_access::{game, game_mut};
        match r.int().ok_or(-1)? {
            ask::ENTRIES => {
                let registry = r.str().ok_or(-1)?;
                let all = definitions(registry).ok_or(-1)?;
                w.int(all.len() as i32);
                for (key, json) in all {
                    w.str(&key).str(&json.to_string());
                }
            }
            ask::DEFINE => {
                let (registry, key) = (r.str().ok_or(-1)?, r.str().ok_or(-1)?);
                let json = if r.int().ok_or(-1)? == 0 {
                    serde_json::from_str(r.str().ok_or(-1)?).map_err(|_| -1)?
                } else {
                    let mut bytes = r.bytes().ok_or(-1)?;
                    let tag = magnetite_nbt::read_network(&mut bytes).map_err(|_| -1)?;
                    magnetite_command::util::nbt_to_json(&tag.ok_or(-1)?)
                };
                w.str(&define(registry, key, json).err().unwrap_or_default());
            }
            ask::LOAD => game_mut(Game::load_data_packs).ok_or(-2)?,
            ask::TAG_LINES => write_tags(r.str().ok_or(-1)?, w),
            ask::SET_TAGS => {
                let tags = read_tags(r).ok_or(-1)?;
                game_mut(|g| g.use_plugin_tags(tags)).ok_or(-2)?;
            }
            ask::CLEAR_PACKS => {
                let dir = game(Game::pack_folder).ok_or(-2)?;
                edit_plugin_packs(&dir, std::mem::take);
            }
            ask::ADD_PACK => {
                let pack = read_pack(r).ok_or(-1)?;
                let dir = game(Game::pack_folder).ok_or(-2)?;
                w.int(crate::plugin_datapacks::compatibility(Some(&pack.meta)));
                edit_plugin_packs(&dir, |p| {
                    p.packs.retain(|o| o.pack.id != pack.pack.id);
                    p.packs.push(pack);
                });
            }
            ask::REMOVE_PACK => {
                let id = r.str().ok_or(-1)?;
                let dir = game(Game::pack_folder).ok_or(-2)?;
                edit_plugin_packs(&dir, |p| {
                    let before = p.packs.len();
                    p.packs.retain(|o| o.pack.id != id);
                    if p.packs.len() == before {
                        p.hidden.push(id.to_owned());
                    }
                });
            }
            ask::USE_PACKS => game_mut(Game::use_plugin_packs).ok_or(-2)?,
            _ => return Err(-1),
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "plugin_registries_tests.rs"]
mod tests;
