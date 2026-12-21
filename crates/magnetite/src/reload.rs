// Data pack tags and recipes after a load or reload.

use crate::containers::{Book, recipe_book};
use crate::game::Game;
use magnetite_command::cond::{
    PackTags, PluginTags, has_plugin_tags, pack_tag_names, set_pack_tags, set_plugin_tags,
    tag_values,
};
use magnetite_command::function::FunctionLibrary;
use magnetite_data::network::{self, Tags};
use magnetite_net::Link;
use magnetite_protocol::packets::play::UpdateTagsPlay;
use magnetite_protocol::types::VarInt;

// Network id of an entry of a registry the client gets tags for.
fn reg_id(reg: &str, name: &str) -> Option<i32> {
    use magnetite_data::registries as r;
    let fixed = match reg {
        "minecraft:block" => Some(&r::BLOCK),
        "minecraft:item" => Some(&r::ITEM),
        "minecraft:entity_type" => Some(&r::ENTITY_TYPE),
        "minecraft:fluid" => Some(&r::FLUID),
        "minecraft:game_event" => {
            return magnetite_entity::gameevent::GameEvent::from_name(name).map(|e| e.id() as i32);
        }
        "minecraft:point_of_interest_type" => Some(&r::POINT_OF_INTEREST_TYPE),
        "minecraft:potion" => Some(&r::POTION),
        _ => None,
    };
    let id = match fixed {
        Some(f) => f.id(name)?,
        None if reg == "minecraft:worldgen/biome" => magnetite_data::biomes::id_of(name)?,
        None => network::registry(reg)?.id_of(name)?,
    };
    Some(id as i32)
}

/// The network tags with data pack tags merged in.
fn merged_tags(pack: &PackTags) -> Option<Tags> {
    let vanilla = network::vanilla_tags();
    let mut out = vanilla.clone();
    let mut any = false;
    for (reg, tags) in &mut out {
        let kind = reg.strip_prefix("minecraft:").unwrap_or(reg);
        if !pack.contains_key(kind) && !has_plugin_tags(kind) {
            continue;
        }
        any = true;
        // Any vanilla tag may nest a changed one.
        let mut names: Vec<String> = tags.keys().cloned().collect();
        names.extend(pack_tag_names(kind));
        names.sort();
        names.dedup();
        tags.clear();
        for name in names {
            let ids = tag_values(kind, &name)
                .iter()
                .filter_map(|m| reg_id(reg, m))
                .collect();
            tags.insert(name, ids);
        }
    }
    any.then_some(out)
}

fn tags_packet() -> UpdateTagsPlay {
    UpdateTagsPlay {
        registries: network::tags()
            .iter()
            .map(|(reg, tags)| {
                (
                    reg.clone(),
                    tags.iter()
                        .map(|(t, ids)| (t.clone(), ids.iter().map(|&i| VarInt(i)).collect()))
                        .collect(),
                )
            })
            .collect(),
    }
}

impl Game {
    /// Lets loot tables that name a random sequence roll with the sequences of this server.
    pub(crate) fn install_loot_sequences(&self) {
        use magnetite_command::sequences::Xoroshiro;
        use magnetite_entity::Rng;
        let seqs = self.world.cmd.sequences.clone();
        let seed = self.world.seed;
        let hook = move |id: &str, roll: &mut dyn FnMut(&mut Rng)| {
            let mut all = seqs.lock().unwrap_or_else(|e| e.into_inner());
            let x = all.get(id, seed);
            let [lo, hi] = x.state();
            let mut rng = Rng::from_state(lo as u64, hi as u64);
            roll(&mut rng);
            let (a, b) = rng.state();
            *x = Xoroshiro::from_state(a as i64, b as i64);
            true
        };
        magnetite_entity::set_sequence_hook(Some(std::sync::Arc::new(hook)));
    }

    /// Puts the tags and recipes of freshly loaded data packs in use and tells every player.
    pub(crate) fn apply_pack_data(&mut self, lib: &FunctionLibrary) {
        let packs = |l: &FunctionLibrary| !l.pack_tags.is_empty() || l.json.contains_key("recipe");
        // Without pack tags or recipes before or now the vanilla data stays as it is.
        if !packs(lib) && !packs(&self.world.cmd.library) {
            return;
        }
        let ids: Vec<i32> = self.views.keys().copied().collect();
        let books: Vec<(i32, Book)> = ids
            .iter()
            .filter_map(|&id| Some((id, recipe_book(self.ent(id)?))))
            .collect();
        set_pack_tags(lib.pack_tags.clone());
        network::set_pack_tags(merged_tags(&lib.pack_tags));
        let recipes = lib
            .json
            .get("recipe")
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        magnetite_inventory::set_pack_recipes(recipes);
        if ids.is_empty() {
            return;
        }
        let tags = std::sync::Arc::new(magnetite_protocol::Packet::to_bytes(&tags_packet()));
        for v in self.views.values() {
            v.link.send_raw(tags.clone());
        }
        for (id, book) in books {
            if let Some(e) = self.entities.get_mut(id) {
                crate::containers::reload_recipe_book(e, &book);
            }
        }
    }

    /// Puts the tags plugins filled over the data packs and tells every player.
    pub(crate) fn use_plugin_tags(&mut self, tags: PluginTags) {
        set_plugin_tags(tags);
        network::set_pack_tags(merged_tags(&self.world.cmd.library.pack_tags));
        if self.views.is_empty() {
            return;
        }
        let tags = std::sync::Arc::new(magnetite_protocol::Packet::to_bytes(&tags_packet()));
        for v in self.views.values() {
            v.link.send_raw(tags.clone());
        }
    }

    /// Data pack tags for a joining player.
    pub(crate) fn send_pack_tags(&self, link: &Link) {
        if !std::ptr::eq(network::tags(), network::vanilla_tags()) {
            link.send(&tags_packet());
        }
    }
}
