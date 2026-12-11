// Op 139 of the ABI 4 host call, entity bytes for unsafe values, combat tracker and post effects.

use crate::game::{Game, GameEntity};
use crate::host::GameHost;
use crate::host_ops::NOT_NOW;
use crate::survival::CombatEntry;
use crate::world_access;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};

/// Kinds of op 139.
mod kind {
    pub const SERIALIZE: i32 = 0;
    pub const COMBAT: i32 = 1;
    pub const COMBAT_SET: i32 = 2;
    pub const COMBAT_ADD: i32 = 3;
    pub const COMBAT_RESET: i32 = 4;
    pub const POST_GET: i32 = 5;
    pub const POST_SET: i32 = 6;
    pub const POST_SEND: i32 = 7;
    pub const SNBT: i32 = 8;
}

/// Flag bits of a serialize request, like EntitySerializationFlag.
mod flag {
    pub const PASSENGERS: i32 = 1;
    pub const FORCE: i32 = 2;
    pub const MISC: i32 = 4;
    pub const PLAYER: i32 = 8;
}

/// Why an entity could not be serialized, zero for success.
mod refuse {
    pub const NOT_PERSISTENT: i32 = 1;
    pub const PLAYER: i32 = 2;
    pub const MISC: i32 = 3;
    pub const FAILED: i32 = 4;
}

// Entity types vanilla never saves, like the noSave builder flag.
const NO_SAVE: &[&str] = &[
    "minecraft:leash_knot",
    "minecraft:lightning_bolt",
    "minecraft:player",
    "minecraft:fishing_bobber",
];

// Fall locations in the order of the Paper FallLocationType constants.
const FALL_LOCATIONS: &[&str] = &[
    "generic",
    "ladder",
    "vines",
    "weeping_vines",
    "twisting_vines",
    "scaffolding",
    "other_climbable",
    "water",
];

fn fall_location(name: &str) -> Option<&'static str> {
    FALL_LOCATIONS.iter().copied().find(|f| *f == name)
}

fn damage_key(kind: i32) -> String {
    let name = crate::survival::info::damage_info(kind).name;
    if name.contains(':') {
        name
    } else {
        format!("minecraft:{name}")
    }
}

/// A combat entry as Java sends it.
struct EntryIn {
    kind: String,
    attacker: i32,
    damage: f32,
    fall_location: String,
    fall_distance: f32,
}

impl EntryIn {
    fn read(r: &mut WireReader<'_>) -> Result<EntryIn, i32> {
        Ok(EntryIn {
            kind: r.str().ok_or(-1)?.to_owned(),
            attacker: r.int().ok_or(-1)?,
            damage: f32::from_bits(r.int().ok_or(-1)? as u32),
            fall_location: r.str().ok_or(-1)?.to_owned(),
            fall_distance: f32::from_bits(r.int().ok_or(-1)? as u32),
        })
    }
}

impl GameHost {
    /// Op 139, entity bytes, combat trackers and post effects.
    pub(crate) fn entity_state(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let kind = r.int().ok_or(-1)?;
        let id = r.int().ok_or(-1)?;
        match kind {
            kind::SERIALIZE => {
                let flags = r.int().ok_or(-1)?;
                let (status, tag) = world_access::game_mut(|g| serialize(g, id, flags))
                    .ok_or(NOT_NOW)?
                    .ok_or(-1)?;
                w.int(status);
                if let Some(tag) = tag {
                    let mut bytes = Vec::new();
                    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(tag)));
                    w.bytes(&bytes);
                }
            }
            kind::COMBAT => world_access::game_mut(|g| g.write_tracker(id, w))
                .ok_or(NOT_NOW)?
                .ok_or(-1)?,
            kind::COMBAT_SET | kind::COMBAT_ADD => {
                let n = if kind == kind::COMBAT_ADD {
                    1
                } else {
                    r.int().ok_or(-1)?
                };
                let mut list = Vec::new();
                for _ in 0..n.clamp(0, 4096) {
                    list.push(EntryIn::read(r)?);
                }
                world_access::game_mut(|g| g.set_tracker(id, list, kind == kind::COMBAT_ADD))
                    .ok_or(NOT_NOW)?
                    .ok_or(-1)?;
            }
            kind::COMBAT_RESET => world_access::game_mut(|g| {
                let e = g.entities.get_mut(id)?;
                let age = e.age;
                let st = crate::survival::state(e)?;
                // Like resetCombatState, the start and the last damage stay.
                st.combat.clear();
                st.tracker.taking_damage = false;
                st.tracker.in_combat = false;
                st.tracker.end = age;
                Some(())
            })
            .ok_or(NOT_NOW)?
            .ok_or(-1)?,
            kind::POST_GET => {
                let list = world_access::game_mut(|g| g.post_effects(id))
                    .ok_or(NOT_NOW)?
                    .ok_or(-1)?;
                w.int(list.len() as i32);
                for k in list {
                    w.str(&k);
                }
            }
            kind::POST_SET => {
                let n = r.int().ok_or(-1)?;
                let mut list: Vec<String> = Vec::new();
                for _ in 0..n.clamp(0, 4096) {
                    let k = r.str().ok_or(-1)?;
                    let k = if k.contains(':') {
                        k.to_owned()
                    } else {
                        format!("minecraft:{k}")
                    };
                    if !list.contains(&k) {
                        list.push(k);
                    }
                }
                let changed = world_access::game_mut(|g| g.set_post_effects(id, list))
                    .ok_or(NOT_NOW)?
                    .ok_or(-1)?;
                w.int(i32::from(changed));
            }
            kind::POST_SEND => world_access::game_mut(|g| g.send_post_effects(id))
                .ok_or(NOT_NOW)?
                .ok_or(-1)?,
            kind::SNBT => {
                // Like TagParser parseCompoundFully, the whole text must be one compound.
                let text = r.str().ok_or(-1)?;
                let tag = magnetite_command::snbt::parse_compound(text).map_err(|_| -1)?;
                let mut bytes = Vec::new();
                magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(tag)));
                w.bytes(&bytes);
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

// Checks one entity of a serialize request, like the Paper preconditions.
fn refusal(e: &GameEntity, flags: i32) -> i32 {
    let persistent = e.plugin_state().is_none_or(|p| p.persist);
    let valid = !e.removed && !e.dead && e.is_alive();
    if !(valid && persistent) && flags & flag::FORCE == 0 {
        return refuse::NOT_PERSISTENT;
    }
    if e.is_player() {
        if flags & flag::PLAYER == 0 {
            return refuse::PLAYER;
        }
    } else if NO_SAVE.contains(&e.kind.name) && flags & flag::MISC == 0 {
        return refuse::MISC;
    }
    0
}

// The saved form of an entity a plugin spawned in this window, still in the queue.
fn serialize_queued(g: &Game, id: i32, flags: i32) -> Option<(i32, Option<Compound>)> {
    let ops = g.host.ops.lock();
    let e = ops.pending.iter().find_map(|p| match p {
        crate::host_ops::Pending::Spawn(_, e) if e.id == id => Some(e),
        _ => None,
    })?;
    let why = refusal(e, flags);
    if why != 0 {
        return Some((why, None));
    }
    let Some(mut tag) = magnetite_entity::nbt::entity_to_nbt(e) else {
        return Some((refuse::FAILED, None));
    };
    crate::storage::put_tags(&mut tag, g.world.cmd.tags_of(&e.uuid));
    let mut out = Compound::new();
    out.insert("id".into(), Tag::String(e.kind.name.to_owned()));
    for (k, v) in tag {
        if k != "id" && k != "Passengers" {
            out.insert(k, v);
        }
    }
    Some((0, Some(out)))
}

// The saved form of an entity with its id and passengers if asked, like Paper serializeEntity.
fn serialize(g: &Game, id: i32, flags: i32) -> Option<(i32, Option<Compound>)> {
    let Some(e) = g.ent(id) else {
        return serialize_queued(g, id, flags);
    };
    let mut check = vec![id];
    if flags & flag::PASSENGERS != 0 {
        let mut i = 0;
        while i < check.len() {
            if let Some(x) = g.ent(check[i]) {
                check.extend(x.passengers.iter().copied());
            }
            i += 1;
        }
    }
    for &c in &check {
        if let Some(x) = g.ent(c) {
            let why = refusal(x, flags);
            if why != 0 {
                return Some((why, None));
            }
        }
    }
    let mut tag = if e.is_player() {
        let mut t = crate::storage::player_to_nbt(e)?;
        t.shift_remove("DataVersion");
        if flags & flag::PASSENGERS != 0 {
            let riders: Vec<Tag> = e
                .passengers
                .iter()
                .filter_map(|&p| g.entity_tree_nbt(p))
                .map(Tag::Compound)
                .collect();
            if !riders.is_empty() {
                t.insert("Passengers".into(), Tag::List(riders));
            }
        }
        t
    } else {
        match g.entity_tree_nbt(id) {
            Some(t) => t,
            None => return Some((refuse::FAILED, None)),
        }
    };
    if flags & flag::PASSENGERS == 0 {
        tag.shift_remove("Passengers");
    }
    // The type id leads like a vanilla passenger save.
    let mut out = Compound::new();
    out.insert("id".into(), Tag::String(e.kind.name.to_owned()));
    for (k, v) in tag {
        if k != "id" {
            out.insert(k, v);
        }
    }
    Some((0, Some(out)))
}

impl Game {
    // The combat tracker of a player, its status, its entries and the death message.
    fn write_tracker(&mut self, id: i32, w: &mut WireWriter) -> Option<()> {
        let e = self.entities.get_mut(id)?;
        let age = e.age;
        let water = e.in_water;
        let alive = e.is_alive() && !e.dead;
        let st = crate::survival::state(e)?;
        let t = st.tracker;
        let duration = if t.in_combat {
            age.saturating_sub(t.start)
        } else {
            t.end.saturating_sub(t.start)
        };
        w.int(i32::from(t.in_combat))
            .int(i32::from(t.taking_damage))
            .int(duration as i32)
            .int(t.last_damage as i32);
        let entries = st.combat.clone();
        let name = st.name.clone();
        w.int(entries.len() as i32);
        for c in &entries {
            w.str(&damage_key(c.src.kind))
                .int(c.src.attacker.unwrap_or(-1))
                .int(c.damage.to_bits() as i32)
                .str(c.fall_location.unwrap_or(""))
                .int(c.fall_distance.to_bits() as i32);
        }
        let fall = crate::survival::death::most_significant_fall(&entries).map_or(-1, |i| i as i32);
        w.int(fall);
        // Like calculateFallLocationType, the place the player stands in now.
        w.str(if water && alive { "water" } else { "" });
        let message = crate::survival::death::death_message(&name, &entries);
        w.str(&message.to_json().to_string());
        Some(())
    }

    // Replaces the entries, or records one like recordDamage.
    fn set_tracker(&mut self, id: i32, list: Vec<EntryIn>, record: bool) -> Option<()> {
        let tick = self.tick;
        let names: Vec<Option<magnetite_text::Component>> = list
            .iter()
            .map(|en| {
                (en.attacker >= 0)
                    .then(|| self.ent(en.attacker).map(|a| self.display_name_of(a)))
                    .flatten()
            })
            .collect();
        let e = self.entities.get_mut(id)?;
        let (age, alive) = (e.age, e.is_alive() && !e.dead);
        let st = crate::survival::state(e)?;
        let entries: Vec<CombatEntry> = list
            .into_iter()
            .zip(names)
            .map(|(en, attacker)| {
                let mut src = magnetite_entity::DamageSource::named(
                    en.kind.strip_prefix("minecraft:").unwrap_or(&en.kind),
                );
                src.attacker = (en.attacker >= 0).then_some(en.attacker);
                CombatEntry {
                    src,
                    attacker,
                    fall_distance: en.fall_distance,
                    tick,
                    damage: en.damage,
                    fall_location: fall_location(&en.fall_location),
                }
            })
            .collect();
        if !record {
            st.combat = entries;
            return Some(());
        }
        crate::survival::recheck_combat(st, age, alive);
        for c in entries {
            let by_entity = c.src.attacker.is_some();
            st.combat.push(c);
            let t = &mut st.tracker;
            t.last_damage = age;
            t.taking_damage = true;
            if !t.in_combat && alive && by_entity {
                t.in_combat = true;
                t.start = age;
                t.end = age;
            }
        }
        Some(())
    }

    // The name an attacker shows in a death message.
    fn display_name_of(&self, e: &GameEntity) -> magnetite_text::Component {
        if let Some(p) = e.player() {
            return magnetite_text::Component::text(p.link.profile.name.clone());
        }
        match e
            .meta
            .get(magnetite_data::entity_data::entity::DATA_CUSTOM_NAME.index)
        {
            Some(magnetite_protocol::types::MetaValue::OptionalComponent(Some(c))) => c.clone(),
            _ => magnetite_text::Component::translate(
                format!(
                    "entity.minecraft.{}",
                    e.kind
                        .name
                        .strip_prefix("minecraft:")
                        .unwrap_or(e.kind.name)
                ),
                Vec::new(),
            ),
        }
    }

    fn post_effects(&mut self, id: i32) -> Option<Vec<String>> {
        let uuid = self.ent(id).filter(|e| e.is_player())?.uuid;
        Some(
            self.world
                .cmd
                .post_effects
                .get(&uuid)
                .cloned()
                .unwrap_or_default(),
        )
    }

    // Replaces the post effects of a player and sends them, true when they changed.
    fn set_post_effects(&mut self, id: i32, list: Vec<String>) -> Option<bool> {
        let uuid = self.ent(id).filter(|e| e.is_player())?.uuid;
        let old = self
            .world
            .cmd
            .post_effects
            .get(&uuid)
            .cloned()
            .unwrap_or_default();
        if old == list {
            return Some(false);
        }
        if list.is_empty() {
            self.world.cmd.post_effects.remove(&uuid);
        } else {
            self.world.cmd.post_effects.insert(uuid, list);
        }
        self.send_post_effects(id);
        Some(true)
    }

    // Sends the post effects of a player now, like sendPostEffects.
    fn send_post_effects(&mut self, id: i32) -> Option<()> {
        let uuid = self.ent(id)?.uuid;
        let effects = self
            .world
            .cmd
            .post_effects
            .get(&uuid)
            .cloned()
            .unwrap_or_default();
        self.views
            .get(&id)?
            .link
            .send(&magnetite_protocol::packets::play::PostEffectsPlay { effects });
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::test_server::TestServer;

    // Runs one op 139 call with the game bound like the main window.
    fn call(s: &mut TestServer, build: impl FnOnce(&mut WireWriter)) -> Result<Vec<u8>, i32> {
        let mut input = WireWriter::new();
        build(&mut input);
        let input = input.finish();
        let host = s.game.host.clone();
        crate::world_access::open(&s.game.chunks);
        crate::world_access::set_active(s.game.dims.active);
        crate::world_access::bind(&s.game);
        let mut out = WireWriter::new();
        let r = host.entity_state(&mut WireReader::new(&input), &mut out);
        crate::world_access::unbind();
        crate::world_access::close();
        r.map(|_| out.finish())
    }

    fn f(v: f32) -> i32 {
        v.to_bits() as i32
    }

    #[test]
    fn trackers_post_effects_and_snbt_follow_vanilla() {
        let mut s = TestServer::new("entity-state");
        s.join(0, 1, false);
        for _ in 0..3 {
            s.tick();
        }
        let id = *s.game.views.keys().next().expect("p0");
        // Like parseCompoundFully, trailing text fails the whole parse.
        let out = call(&mut s, |w| {
            w.int(kind::SNBT)
                .int(-1)
                .str("{id:\"minecraft:cow\",Age:-200}");
        })
        .unwrap();
        let mut b = WireReader::new(&out).bytes().unwrap();
        let Ok(Some(Tag::Compound(c))) = magnetite_nbt::read_network(&mut b) else {
            panic!("compound");
        };
        assert_eq!(c.get("id").and_then(Tag::as_str), Some("minecraft:cow"));
        assert!(
            call(&mut s, |w| {
                w.int(kind::SNBT).int(-1).str("{id:1} x");
            })
            .is_err()
        );
        // A long fall in a ladder names the ladder, a reset keeps the start time.
        call(&mut s, |w| {
            w.int(kind::COMBAT_ADD)
                .int(id)
                .str("minecraft:fall")
                .int(-1)
                .int(f(3.0))
                .str("ladder")
                .int(f(10.0));
        })
        .unwrap();
        let out = call(&mut s, |w| {
            w.int(kind::COMBAT).int(id);
        })
        .unwrap();
        let mut r = WireReader::new(&out);
        let head: Vec<i32> = (0..5).map(|_| r.int().unwrap()).collect();
        assert_eq!((head[1], head[4]), (1, 1), "taking damage with one entry");
        assert_eq!(r.str(), Some("minecraft:fall"));
        assert_eq!((r.int(), r.int()), (Some(-1), Some(f(3.0))));
        assert_eq!((r.str(), r.int()), (Some("ladder"), Some(f(10.0))));
        let fall = r.int();
        let _ = r.str();
        let message = r.str().unwrap().to_owned();
        assert_eq!(fall, Some(0));
        assert!(message.contains("death.fell.accident.ladder"), "{message}");
        call(&mut s, |w| {
            w.int(kind::COMBAT_RESET).int(id);
        })
        .unwrap();
        let out = call(&mut s, |w| {
            w.int(kind::COMBAT).int(id);
        })
        .unwrap();
        let mut r = WireReader::new(&out);
        let head: Vec<i32> = (0..5).map(|_| r.int().unwrap()).collect();
        assert_eq!((head[0], head[1], head[4]), (0, 0, 0));
        // Post effects change once, then read back with their namespace.
        let set = |s: &mut TestServer| {
            let out = call(s, |w| {
                w.int(kind::POST_SET).int(id).int(1).str("creeper");
            })
            .unwrap();
            WireReader::new(&out).int()
        };
        assert_eq!(set(&mut s), Some(1));
        assert_eq!(set(&mut s), Some(0));
        let out = call(&mut s, |w| {
            w.int(kind::POST_GET).int(id);
        })
        .unwrap();
        let mut r = WireReader::new(&out);
        assert_eq!((r.int(), r.str()), (Some(1), Some("minecraft:creeper")));
        // A player needs the player flag.
        let out = call(&mut s, |w| {
            w.int(kind::SERIALIZE).int(id).int(0);
        })
        .unwrap();
        assert_eq!(WireReader::new(&out).int(), Some(refuse::PLAYER));
        let out = call(&mut s, |w| {
            w.int(kind::SERIALIZE).int(id).int(flag::PLAYER);
        })
        .unwrap();
        assert_eq!(WireReader::new(&out).int(), Some(0));
    }

    #[test]
    fn fall_locations_match_the_paper_constants() {
        assert_eq!(fall_location("water"), Some("water"));
        assert_eq!(fall_location("nowhere"), None);
        assert_eq!(FALL_LOCATIONS.len(), 8);
        assert!(NO_SAVE.contains(&"minecraft:player"));
    }
}
