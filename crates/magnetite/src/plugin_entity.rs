// Entity data the Java bridge reads and writes. Reads are live in the main window only.

use crate::game::{Game, GameEntity};
use crate::host::GameHost;
use crate::kept::Held;
use crate::world_access;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::own::method;
use magnetite_entity::{DamageSource, EffectSpec, Modifier, Vec3, hit_cause};
use magnetite_inventory::PluginRecipe;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use std::collections::HashMap;

/// Sub operations of the entity host call.
pub(crate) mod sub {
    pub const EFFECTS: i32 = 0;
    pub const EFFECT_ADD: i32 = 1;
    pub const EFFECT_REMOVE: i32 = 2;
    pub const ATTRIBUTE: i32 = 3;
    pub const ATTRIBUTE_BASE: i32 = 4;
    pub const MODIFIER_ADD: i32 = 5;
    pub const MODIFIER_REMOVE: i32 = 6;
    pub const DAMAGE: i32 = 7;
    pub const VELOCITY: i32 = 8;
    pub const TAGS: i32 = 9;
    pub const TAG_ADD: i32 = 10;
    pub const TAG_REMOVE: i32 = 11;
    pub const VELOCITY_GET: i32 = 12;
    pub const MOVEMENT: i32 = 13;
}

/// Sub operations of the player data host call.
pub(crate) mod data {
    pub const PDC_GET: i32 = 0;
    pub const PDC_SET: i32 = 1;
    pub const RECIPES_ADD: i32 = 2;
    pub const RECIPES_REMOVE: i32 = 3;
    pub const RECIPES: i32 = 4;
    pub const ADVANCEMENT: i32 = 5;
    pub const AWARD: i32 = 6;
    pub const REVOKE: i32 = 7;
    pub const ADVANCEMENTS: i32 = 8;
    pub const ADVANCEMENT_INFO: i32 = 9;
}

// Lists every advancement id.
fn advancement_info(op: i32, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    let reg = magnetite_command::advancement::registry();
    if op == data::ADVANCEMENTS {
        // The generation changes when a data pack reload replaced the advancements.
        w.long(magnetite_command::advancement::generation() as i64);
        w.int(reg.map.len() as i32);
        for id in reg.map.keys() {
            w.str(id);
        }
        return Ok(());
    }
    let id = text(r)?;
    let a = reg.map.get(&id).ok_or(-1)?;
    w.str(a.parent.as_deref().unwrap_or(""));
    w.int(a.criteria.len() as i32);
    for c in &a.criteria {
        w.str(&c.name);
    }
    w.int(a.requirements.len() as i32);
    for group in &a.requirements {
        w.int(group.len() as i32);
        for c in group {
            w.str(c);
        }
    }
    match &a.display {
        Some(d) => {
            let (x, y) = reg.positions.get(&id).copied().unwrap_or((0.0, 0.0));
            w.int(1)
                .str(&d.title.to_json().to_string())
                .str(&d.description.to_json().to_string())
                .str(&d.icon)
                .int(d.frame)
                .int(
                    i32::from(d.show_toast)
                        | i32::from(d.announce_to_chat) << 1
                        | i32::from(d.hidden) << 2,
                )
                .double(f64::from(x))
                .double(f64::from(y))
                .str(d.background.as_deref().unwrap_or(""));
        }
        None => {
            w.int(0);
        }
    }
    Ok(())
}

/// Ticks a mirror stays fresh after the last plugin read.
const MIRROR_TICKS: u64 = 200;

/// Vanilla caps an entity at this many scoreboard tags.
const MAX_TAGS: usize = 1024;

/// One running effect as plugins see it.
#[derive(Clone, Debug, PartialEq)]
struct EffectRec {
    id: i32,
    amplifier: i32,
    duration: i32,
    flags: i32,
}

impl EffectRec {
    fn of(f: &EffectSpec) -> Self {
        Self {
            id: f.effect,
            amplifier: f.amplifier,
            duration: f.duration,
            flags: effect_flags(f.ambient, f.visible, f.icon),
        }
    }

    // Combines a new effect into this one. False when nothing showed.
    fn take(&mut self, new: &EffectSpec) -> bool {
        let mut spec = EffectSpec {
            effect: self.id,
            amplifier: self.amplifier,
            duration: self.duration,
            ambient: self.flags & 1 != 0,
            visible: self.flags & 2 != 0,
            icon: self.flags & 4 != 0,
            hidden: None,
        };
        let changed = spec.update(new);
        *self = Self::of(&spec);
        changed
    }
}

/// What a plugin may read about an entity.
#[derive(Clone, Debug, Default)]
pub(crate) struct EntityMirror {
    effects: Vec<EffectRec>,
    attrs: Vec<(magnetite_entity::Attribute, f64)>,
    tags: Vec<String>,
    vel: [f64; 3],
}

/// Mirrors and queued writes of the entity host call.
#[derive(Default)]
pub(crate) struct EntityOps {
    mirrors: HashMap<i32, EntityMirror>,
    /// Entity id to the tick of the last read that needed a mirror.
    wanted: HashMap<i32, u64>,
    writes: Vec<(i32, EntityWrite)>,
    player: Vec<(i32, PlayerWrite)>,
    /// Whether the last effect a plugin gave changed anything.
    took: Option<bool>,
}

impl EntityOps {
    /// True when changes wait for the main window.
    pub(crate) fn waits(&self, held: &Held) -> bool {
        !self.player.is_empty() || self.writes.iter().any(|(id, w)| !held.stops(*id, w.acts()))
    }

    /// Moves the tags of an entity to the one that took its place.
    pub(crate) fn hand_over(&mut self, old: i32, new: i32) {
        for (id, w) in &mut self.writes {
            if *id == old && !w.acts() {
                *id = new;
            }
        }
    }

    /// Gives an entity command tags once it is there.
    pub(crate) fn add_tags(&mut self, id: i32, names: impl IntoIterator<Item = String>) {
        let tags = names.into_iter().map(|n| (id, EntityWrite::TagAdd(n)));
        self.writes.extend(tags);
    }

    /// Drops the changes of an entity.
    pub(crate) fn forget(&mut self, id: i32) {
        self.writes.retain(|(of, _)| *of != id);
    }

    /// Shows the changes that wait in the saved form of an entity.
    pub(crate) fn show_saved(&self, id: i32, tag: &mut Compound) {
        let named = |t: &Tag, name: &str| {
            let of = t.as_compound().and_then(|c| c.get("id")?.as_str());
            of.map(short) == Some(short(name))
        };
        for (_, w) in self.writes.iter().filter(|(of, _)| *of == id) {
            match w {
                EntityWrite::EffectAdd(spec) => edit_list(tag, "active_effects", |list| {
                    let new = spec.to_nbt();
                    let name = new.get("id").and_then(Tag::as_str).unwrap_or("");
                    list.retain(|t| !named(t, name));
                    list.push(Tag::Compound(new));
                }),
                EntityWrite::EffectRemove(name) => edit_list(tag, "active_effects", |list| {
                    list.retain(|t| !name.is_empty() && !named(t, name));
                }),
                EntityWrite::TagAdd(name) => edit_list(tag, "Tags", |list| {
                    if !list.iter().any(|t| t.as_str() == Some(name)) {
                        list.push(Tag::from(name.as_str()));
                    }
                }),
                EntityWrite::TagRemove(name) => edit_list(tag, "Tags", |list| {
                    list.retain(|t| t.as_str() != Some(name));
                }),
                EntityWrite::Velocity(v) => {
                    tag.insert("Motion".into(), Tag::List(v.map(Tag::Double).into()));
                }
                _ => {}
            }
        }
    }
}

/// One queued entity change.
#[derive(Debug)]
enum EntityWrite {
    EffectAdd(EffectSpec),
    EffectRemove(String),
    Base(String, f64),
    /// Attribute, modifier and whether it is transient.
    ModifierAdd(String, Modifier, bool),
    ModifierRemove(String, String),
    Damage {
        amount: f32,
        attacker: i32,
        kind: String,
        /// Ends the life without a hit.
        kill: bool,
        /// The plugin class of the entity knows of it.
        asked: bool,
        /// Bukkit cause the plugin gave.
        cause: Option<&'static str>,
        /// Entity that deals the hit for the attacker.
        direct: i32,
    },
    Velocity([f64; 3]),
    TagAdd(String),
    TagRemove(String),
}

/// One queued player data change.
#[derive(Debug)]
enum PlayerWrite {
    Recipes(bool, Vec<String>),
    Advancement(bool, String, String),
}

// Changes a list of saved data. An empty one leaves.
fn edit_list(tag: &mut Compound, key: &str, change: impl FnOnce(&mut Vec<Tag>)) {
    let mut list = match tag.shift_remove(key) {
        Some(Tag::List(list)) => list,
        _ => Vec::new(),
    };
    change(&mut list);
    if !list.is_empty() {
        tag.insert(key.into(), Tag::List(list));
    }
}

fn text(r: &mut WireReader<'_>) -> Result<String, i32> {
    r.str().map(str::to_owned).ok_or(-1)
}

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn effect_flags(ambient: bool, visible: bool, icon: bool) -> i32 {
    i32::from(ambient) | i32::from(visible) << 1 | i32::from(icon) << 2
}

// Final value of one attribute.
fn value_of(a: &magnetite_entity::Attribute) -> f64 {
    let mut one = magnetite_entity::Attributes::of_defaults(&[(a.name, a.base)]);
    for m in &a.modifiers {
        one.add_modifier(a.name, m.clone());
    }
    one.value(a.name)
}

/// The part of an entity a read needs.
#[derive(Clone, Copy)]
enum Want<'a> {
    All,
    Effects,
    Attribute(&'a str),
    Tags,
    Velocity,
}

// Builds what a read needs from the live entity.
fn mirror_of(g: Option<&Game>, e: &GameEntity, want: Want<'_>) -> EntityMirror {
    let mut m = EntityMirror {
        vel: e.vel.to_array(),
        ..Default::default()
    };
    if let Some(g) = g
        && matches!(want, Want::All | Want::Tags)
    {
        m.tags = g.world.cmd.tags_of(&e.uuid);
    }
    if matches!(want, Want::All | Want::Effects) {
        m.effects = match e.player() {
            Some(p) => p.survival.effects.iter().map(EffectRec::of).collect(),
            None => e.mob_effects.iter().map(EffectRec::of).collect(),
        };
    }
    let one = match want {
        Want::All => None,
        Want::Attribute(n) => Some(short(n)),
        _ => return m,
    };
    if let Some(p) = e.player() {
        let st = &p.survival.attrs;
        m.attrs = st
            .all()
            .iter()
            .filter(|a| one.is_none_or(|n| a.name == n))
            .map(|a| (a.clone(), st.value(a.name)))
            .collect();
    } else if e.mob().is_some() || e.stand_health().is_some() {
        m.attrs = match one {
            Some(n) => e.mob_attribute(n).into_iter().collect(),
            None => e
                .kind
                .attributes
                .iter()
                .filter_map(|(n, _)| e.mob_attribute(n))
                .collect(),
        };
    }
    m
}

// Changes one attribute of a mirror and works out its value again.
fn edit_attr(m: &mut EntityMirror, name: &str, f: impl FnOnce(&mut magnetite_entity::Attribute)) {
    if let Some((a, v)) = m.attrs.iter_mut().find(|(a, _)| a.name == short(name)) {
        f(a);
        *v = value_of(a);
    }
}

// Shows the writes plugins queued for this entity.
fn overlay(m: &mut EntityMirror, id: i32, writes: &[(i32, EntityWrite)]) {
    for (_, w) in writes.iter().filter(|(e, _)| *e == id) {
        match w {
            EntityWrite::EffectAdd(spec) => {
                match m.effects.iter_mut().find(|f| f.id == spec.effect) {
                    Some(old) => {
                        old.take(spec);
                    }
                    None => m.effects.push(EffectRec::of(spec)),
                }
            }
            EntityWrite::EffectRemove(name) if name.is_empty() => m.effects.clear(),
            EntityWrite::EffectRemove(name) => {
                if let Some(eid) = MOB_EFFECT.id(name) {
                    m.effects.retain(|f| f.id != eid as i32);
                }
            }
            EntityWrite::Base(name, v) => edit_attr(m, name, |a| a.base = *v),
            EntityWrite::ModifierAdd(name, md, _) => edit_attr(m, name, |a| {
                a.modifiers.retain(|x| x.id != md.id);
                a.modifiers.push(md.clone());
            }),
            EntityWrite::ModifierRemove(name, mid) => {
                edit_attr(m, name, |a| a.modifiers.retain(|x| x.id != *mid))
            }
            EntityWrite::TagAdd(t) if m.tags.len() < MAX_TAGS && !m.tags.contains(t) => {
                m.tags.push(t.clone());
            }
            EntityWrite::TagRemove(t) => m.tags.retain(|x| x != t),
            EntityWrite::Velocity(v) => m.vel = *v,
            _ => {}
        }
    }
}

fn write_read(
    m: &EntityMirror,
    op: i32,
    attr: Option<&str>,
    w: &mut WireWriter,
) -> Result<(), i32> {
    match op {
        sub::EFFECTS => {
            w.int(m.effects.len() as i32);
            for f in &m.effects {
                w.str(MOB_EFFECT.name(f.id as u32).unwrap_or("minecraft:luck"));
                w.int(f.amplifier).int(f.duration).int(f.flags);
            }
        }
        sub::ATTRIBUTE => {
            let name = short(attr.unwrap_or(""));
            match m.attrs.iter().find(|(a, _)| a.name == name) {
                Some((a, value)) => {
                    w.int(1)
                        .double(a.base)
                        .double(*value)
                        .int(a.modifiers.len() as i32);
                    for md in &a.modifiers {
                        w.str(&md.id).double(md.amount).int(i32::from(md.op));
                    }
                }
                None => {
                    w.int(0);
                }
            }
        }
        sub::TAGS => {
            w.int(m.tags.len() as i32);
            for t in &m.tags {
                w.str(t);
            }
        }
        sub::VELOCITY_GET => {
            for v in m.vel {
                w.double(v);
            }
        }
        _ => return Err(-1),
    }
    Ok(())
}

impl GameHost {
    /// Handles the entity host call.
    pub(crate) fn plugin_entity(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let op = r.int().ok_or(-1)?;
        if op == sub::MOVEMENT {
            let moved = world_access::entity(id, |_, e| crate::deeds::movement(e));
            for v in moved.flatten().ok_or(-1)?.to_array() {
                w.double(v);
            }
            return Ok(());
        }
        if matches!(
            op,
            sub::EFFECTS | sub::ATTRIBUTE | sub::TAGS | sub::VELOCITY_GET
        ) {
            let name = if op == sub::ATTRIBUTE {
                Some(text(r)?)
            } else {
                None
            };
            let want = match (op, name.as_deref()) {
                (sub::EFFECTS, _) => Want::Effects,
                (sub::TAGS, _) => Want::Tags,
                (sub::VELOCITY_GET, _) => Want::Velocity,
                (_, n) => Want::Attribute(n.unwrap_or("")),
            };
            return write_read(&self.shown_entity(id, want)?, op, name.as_deref(), w);
        }
        let write = match op {
            sub::EFFECT_ADD => {
                let name = text(r)?;
                let effect = MOB_EFFECT.id(&name).ok_or(-1)? as i32;
                let amplifier = r.int().ok_or(-1)?;
                let duration = r.int().ok_or(-1)?;
                let flags = r.int().ok_or(-1)?;
                return self.add_effect(
                    id,
                    w,
                    EffectSpec {
                        effect,
                        amplifier: amplifier.clamp(0, 255),
                        duration,
                        ambient: flags & 1 != 0,
                        visible: flags & 2 != 0,
                        icon: flags & 4 != 0,
                        hidden: None,
                    },
                );
            }
            sub::EFFECT_REMOVE => EntityWrite::EffectRemove(text(r)?),
            sub::ATTRIBUTE_BASE => EntityWrite::Base(text(r)?, r.double().ok_or(-1)?),
            sub::MODIFIER_ADD => {
                let name = text(r)?;
                let id = text(r)?;
                let amount = r.double().ok_or(-1)?;
                let op = u8::try_from(r.int().ok_or(-1)?)
                    .ok()
                    .filter(|o| *o <= 2)
                    .ok_or(-1)?;
                // A trailing one marks a transient modifier.
                let transient = r.int() == Some(1);
                EntityWrite::ModifierAdd(name, Modifier { id, amount, op }, transient)
            }
            sub::MODIFIER_REMOVE => EntityWrite::ModifierRemove(text(r)?, text(r)?),
            sub::DAMAGE => {
                let amount = r.double().ok_or(-1)? as f32;
                let attacker = r.int().ok_or(-1)?;
                let kind = text(r)?;
                // Bit one kills and bit two marks a hit its plugin class knows of.
                let bits = r.int().unwrap_or(0);
                EntityWrite::Damage {
                    amount,
                    attacker,
                    kind,
                    kill: bits & 1 != 0,
                    asked: bits & 2 != 0,
                    cause: r.str().and_then(hit_cause::named),
                    direct: r.int().unwrap_or(-1),
                }
            }
            sub::VELOCITY => {
                let v = [
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                ];
                if !v.iter().all(|n| n.is_finite()) {
                    return Err(-1);
                }
                EntityWrite::Velocity(v)
            }
            sub::TAG_ADD => EntityWrite::TagAdd(text(r)?),
            sub::TAG_REMOVE => EntityWrite::TagRemove(text(r)?),
            _ => return Err(-1),
        };
        if let EntityWrite::EffectRemove(name) = &write {
            let why = EffectCause::of(cause::PLUGIN);
            let fresh = self.change_queued(id, |_, e| {
                if name.is_empty() {
                    e.clear_mob_effects_by(why);
                } else {
                    e.remove_mob_effect_by(name, why);
                }
            });
            if fresh.is_some() {
                return Ok(());
            }
        }
        if !write.is_attribute() {
            self.entity_ops.lock().writes.push((id, write));
            return Ok(());
        }
        let health = matches!(&write, EntityWrite::Base(n, _) | EntityWrite::ModifierAdd(n, ..)
            | EntityWrite::ModifierRemove(n, _) if short(n) == "max_health");
        // An entity that still waits to spawn takes the write at once.
        let mut write = Some(write);
        self.edit_queued(id, |_, e| {
            if let Some(w) = write.take() {
                write_attribute(e, w);
            }
        });
        if let Some(w) = write {
            self.entity_ops.lock().writes.push((id, w));
        }
        if health {
            self.show_max_health(id);
        }
        Ok(())
    }

    // Gives an effect and answers whether it changed anything.
    fn add_effect(&self, id: i32, w: &mut WireWriter, spec: EffectSpec) -> Result<(), i32> {
        let may = world_access::entity(id, |_, e| e.can_be_affected(spec.effect));
        let why = EffectCause::of(cause::PLUGIN);
        // One that is in no world yet takes it at once.
        let fresh = self.change_queued(id, |_, e| {
            let mob = e.mob().is_some();
            mob.then(|| e.add_mob_effect_by(spec.clone(), why))
        });
        if let Some(took) = fresh.flatten() {
            w.int(i32::from(took));
            return Ok(());
        }
        let mut changed = may.flatten() != Some(false);
        if let Ok(m) = self.shown_entity(id, Want::Effects)
            && let Some(old) = m.effects.iter().find(|f| f.id == spec.effect)
        {
            changed &= old.clone().take(&spec);
        }
        {
            let mut ops = self.entity_ops.lock();
            ops.took = None;
            ops.writes.push((id, EntityWrite::EffectAdd(spec)));
        }
        self.settle();
        let took = self.entity_ops.lock().took.take();
        w.int(i32::from(took.unwrap_or(changed)));
        Ok(())
    }

    // Lets plugins see a new max health before the next tick.
    fn show_max_health(&self, id: i32) {
        let Ok(m) = self.shown_entity(id, Want::Attribute("max_health")) else {
            return;
        };
        let Some((_, max)) = m.attrs.first() else {
            return;
        };
        if let Some(p) = self.player(id) {
            p.state.lock()[crate::host::field::MAX_HEALTH] = max.to_bits() as i64;
        } else if let Some(rec) = self.ops.lock().mobs.get_mut(id) {
            rec.max_health = *max as f32;
        }
    }

    // An entity with every queued write on top.
    fn shown_entity(&self, id: i32, want: Want<'_>) -> Result<EntityMirror, i32> {
        // The Server thread reads the live entity.
        let live = crate::world_access::entity(id, |g, e| mirror_of(Some(g), e, want));
        // An entity a plugin spawned this tick waits in the host queue.
        let queued = || self.queued_spawn(id, want);
        let mut m = match live {
            Some(Some(m)) => m,
            Some(None) => queued().ok_or(-1)?,
            None => {
                let tick = self.tick.load(std::sync::atomic::Ordering::Relaxed) as u64;
                let mut ops = self.entity_ops.lock();
                ops.wanted.insert(id, tick);
                match ops.mirrors.get(&id).cloned() {
                    Some(m) => m,
                    None => {
                        drop(ops);
                        queued().ok_or(-2)?
                    }
                }
            }
        };
        overlay(&mut m, id, &self.entity_ops.lock().writes);
        Ok(m)
    }

    // Reads an entity a plugin spawned that the main window has not added yet.
    fn queued_spawn(&self, id: i32, want: Want<'_>) -> Option<EntityMirror> {
        let ops = self.ops.lock();
        ops.pending.iter().find_map(|p| match p {
            crate::host_ops::Pending::Spawn(_, e) if e.id == id => Some(mirror_of(None, e, want)),
            _ => None,
        })
    }

    /// Handles the player data host call.
    pub(crate) fn plugin_player_data(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let op = r.int().ok_or(-1)?;
        if matches!(op, data::ADVANCEMENTS | data::ADVANCEMENT_INFO) {
            return advancement_info(op, r, w);
        }
        let player = self.player(id).ok_or(-1)?;
        let uuid = player.link.uuid();
        match op {
            data::PDC_GET => {
                let pdc = self.pdc.lock();
                w.bytes(pdc.get(&uuid).map_or(&[][..], Vec::as_slice));
            }
            data::PDC_SET => {
                let bytes = r.bytes().ok_or(-1)?;
                // Only a compound is valid.
                let mut b = bytes;
                if !matches!(
                    magnetite_nbt::read_network(&mut b),
                    Ok(Some(Tag::Compound(_)))
                ) {
                    return Err(-1);
                }
                self.pdc.lock().insert(uuid, bytes.to_vec());
            }
            data::RECIPES_ADD | data::RECIPES_REMOVE => {
                let n = r.int().ok_or(-1)?.max(0);
                let mut keys = Vec::new();
                for _ in 0..n {
                    keys.push(text(r)?);
                }
                let add = op == data::RECIPES_ADD;
                // How many would change.
                let changes = crate::world_access::game(|g| {
                    // Safe because the main window runs no stage that writes entities.
                    let e = unsafe { g.entities.get_shared(id) }?;
                    let known = crate::containers::recipe_book_in(e, self.book_recipes()).known;
                    let all = magnetite_inventory::recipes();
                    let mut seen = std::collections::HashSet::new();
                    let n = keys
                        .iter()
                        .filter(|k| all.get(k).is_some() && seen.insert(k.as_str()))
                        .filter(|k| known.contains(k) != add)
                        .count();
                    Some(n as i32)
                })
                .flatten()
                .unwrap_or(-1);
                w.int(changes);
                // An empty list would mean every recipe to the recipe command code.
                if !keys.is_empty() && changes != 0 {
                    self.entity_ops
                        .lock()
                        .player
                        .push((id, PlayerWrite::Recipes(add, keys)));
                }
            }
            data::RECIPES | data::ADVANCEMENT => {
                let adv = if op == data::ADVANCEMENT {
                    text(r)?
                } else {
                    String::new()
                };
                // Both live in the player entity.
                crate::world_access::entity(id, |_, e| {
                    if op == data::RECIPES {
                        let ids = crate::containers::recipe_book_in(e, self.book_recipes()).known;
                        w.int(ids.len() as i32);
                        for k in &ids {
                            w.str(k);
                        }
                        return Ok(());
                    }
                    crate::advancements::progress_of(e, &adv, w)
                })
                .ok_or(-2)?
                .ok_or(-1)??;
            }
            data::AWARD | data::REVOKE => {
                let adv = text(r)?;
                let crit = text(r)?;
                self.entity_ops
                    .lock()
                    .player
                    .push((id, PlayerWrite::Advancement(op == data::AWARD, adv, crit)));
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    // The recipe list the player recipe books point into.
    fn book_recipes(&self) -> &'static magnetite_inventory::Recipes {
        self.recipes_before
            .lock()
            .unwrap_or_else(magnetite_inventory::recipes)
    }

    /// Keeps the persistent data of a joining player from its saved BukkitValues.
    pub(crate) fn load_pdc(&self, uuid: uuid::Uuid, saved: Option<&Compound>) {
        let mut pdc = self.pdc.lock();
        match saved.and_then(|t| t.get("BukkitValues")) {
            Some(Tag::Compound(c)) => {
                let mut bytes = Vec::new();
                magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(c.clone())));
                pdc.insert(uuid, bytes);
            }
            _ => {
                pdc.remove(&uuid);
            }
        }
    }

    /// Writes the persistent data of a player into its save as BukkitValues.
    pub(crate) fn put_pdc(&self, uuid: &uuid::Uuid, tag: &mut Compound) {
        let pdc = self.pdc.lock();
        let Some(bytes) = pdc.get(uuid) else {
            return;
        };
        let mut b = bytes.as_slice();
        if let Ok(Some(Tag::Compound(c))) = magnetite_nbt::read_network(&mut b)
            && !c.is_empty()
        {
            tag.insert("BukkitValues".into(), Tag::Compound(c));
        }
    }
}

// A lower max health or absorption cuts what the player has.
fn clamp_health(st: &mut crate::survival::PlayerState) {
    let (max, maxa) = (st.max_health(), st.max_absorption());
    st.health = st.health.min(max);
    st.absorption = st.absorption.min(maxa);
}

// Changes one attribute of a mob or player.
fn write_attribute(e: &mut GameEntity, w: EntityWrite) {
    if !e.is_player() {
        match w {
            EntityWrite::Base(name, value) => {
                e.set_mob_attribute_base(&name, value);
            }
            EntityWrite::ModifierAdd(name, m, true) => {
                e.add_mob_modifier(&name, m);
            }
            // AddModifier is permanent and the save keeps it.
            EntityWrite::ModifierAdd(name, m, false) => {
                e.add_mob_permanent_modifier(&name, m);
            }
            EntityWrite::ModifierRemove(name, id) => {
                e.remove_mob_modifier(&name, &id);
            }
            _ => {}
        }
        return;
    }
    let Some(st) = crate::survival::state(e) else {
        return;
    };
    match w {
        EntityWrite::Base(name, value) => {
            st.attrs.set_base(short(&name), value);
        }
        EntityWrite::ModifierAdd(name, m, true) => {
            st.attrs.add_modifier(short(&name), m);
        }
        // AddModifier is permanent and the player data keeps it.
        EntityWrite::ModifierAdd(name, m, false) => {
            st.attrs.add_permanent_modifier(short(&name), m);
        }
        EntityWrite::ModifierRemove(name, id) => {
            st.attrs.remove_modifier(short(&name), &id);
        }
        _ => {}
    }
    clamp_health(st);
}

impl EntityWrite {
    // Tags wait until the entity is in a world.
    fn acts(&self) -> bool {
        !matches!(self, Self::TagAdd(_) | Self::TagRemove(_))
    }

    fn is_attribute(&self) -> bool {
        matches!(
            self,
            Self::Base(..) | Self::ModifierAdd(..) | Self::ModifierRemove(..)
        )
    }
}

impl Game {
    /// Applies queued attribute changes before the health that depends on them.
    pub(crate) fn apply_attribute_writes(&mut self) {
        if self.host.entity_ops.lock().writes.is_empty() {
            return;
        }
        let held = self.host.held();
        let now: Vec<(i32, EntityWrite)> = {
            let mut ops = self.host.entity_ops.lock();
            let ready =
                |(id, w): &mut (i32, EntityWrite)| w.is_attribute() && !held.stops(*id, true);
            ops.writes.extract_if(.., ready).collect()
        };
        for (id, w) in now {
            self.visiting(&[id], |g| {
                if let Some(e) = g.entities.get_mut(id) {
                    write_attribute(e, w);
                }
            });
        }
    }

    /// Rebuilds the mirrors plugins read outside the main window.
    pub(crate) fn refresh_entity_mirrors(&self) {
        let mut ops = self.host.entity_ops.lock();
        if ops.wanted.is_empty() && ops.mirrors.is_empty() {
            return;
        }
        let tick = self.tick;
        ops.wanted
            .retain(|_, t| tick.saturating_sub(*t) < MIRROR_TICKS);
        let wanted: Vec<i32> = ops.wanted.keys().copied().collect();
        let mut fresh = HashMap::with_capacity(wanted.len());
        for id in wanted {
            // Safe because the commit phase runs no stage that writes entities.
            if let Some(e) = unsafe { self.entities.get_shared(id) } {
                fresh.insert(id, mirror_of(Some(self), e, Want::All));
            }
        }
        ops.mirrors = fresh;
    }

    /// Applies the entity and player data writes plugins queued.
    pub(crate) fn apply_entity_writes(&mut self) {
        // Recipe book writes name recipes of the new list.
        self.resend_recipes();
        self.apply_attribute_writes();
        let held = self.host.held();
        let (writes, player) = {
            let mut ops = self.host.entity_ops.lock();
            if ops.writes.is_empty() && ops.player.is_empty() {
                return;
            }
            let player = std::mem::take(&mut ops.player);
            let ready = |(id, w): &mut (i32, EntityWrite)| !held.stops(*id, w.acts());
            let writes: Vec<_> = ops.writes.extract_if(.., ready).collect();
            (writes, player)
        };
        for (id, w) in writes {
            match w {
                EntityWrite::Damage {
                    attacker, direct, ..
                } => {
                    self.on_entities(&[id, attacker, direct], |g| g.apply_entity_write(id, w));
                }
                EntityWrite::EffectAdd(_) => {
                    self.on_entities(&[id], |g| g.apply_entity_write(id, w));
                }
                w => self.visiting(&[id], |g| g.apply_entity_write(id, w)),
            }
        }
        for (id, w) in player {
            match w {
                PlayerWrite::Recipes(add, keys) => {
                    if let Some(e) = self.entities.get_mut(id) {
                        crate::containers::set_recipes(e, add, &keys);
                    }
                }
                PlayerWrite::Advancement(award, adv, crit) => {
                    let crit = (!crit.is_empty()).then_some(crit.as_str());
                    if award {
                        self.adv_award(id, &adv, crit);
                    } else {
                        self.adv_revoke(id, &adv, crit);
                    }
                }
            }
        }
    }

    fn apply_entity_write(&mut self, id: i32, w: EntityWrite) {
        let tick = self.tick;
        let mut fx = Vec::new();
        match w {
            EntityWrite::EffectAdd(spec) => {
                let took = crate::vehicles::potions::apply_effect(
                    self,
                    magnetite_entity::EffectApply {
                        target: id,
                        spec,
                        scale: 1.0,
                        source: None,
                        origin: None,
                        cause: magnetite_entity::entity_events::cause::PLUGIN,
                    },
                );
                self.host.entity_ops.lock().took = Some(took);
            }
            EntityWrite::EffectRemove(name) => {
                let Some(e) = self.entities.get_mut(id) else {
                    return;
                };
                let names: Vec<String> = if name.is_empty() {
                    match e.player() {
                        Some(p) => p
                            .survival
                            .effects
                            .iter()
                            .map(|f| f.name().to_owned())
                            .collect(),
                        None => e
                            .mob_effects
                            .iter()
                            .filter_map(|f| MOB_EFFECT.name(f.effect as u32).map(str::to_owned))
                            .collect(),
                    }
                } else {
                    vec![name]
                };
                for n in names {
                    if e.is_player() {
                        let short = n.strip_prefix("minecraft:").unwrap_or(&n);
                        let why = magnetite_entity::entity_events::EffectCause::of(
                            magnetite_entity::entity_events::cause::PLUGIN,
                        );
                        crate::survival::effects::remove_effect(e, short, why);
                    } else {
                        let why = magnetite_entity::entity_events::EffectCause::of(
                            magnetite_entity::entity_events::cause::PLUGIN,
                        );
                        e.remove_mob_effect_by(&n, why);
                    }
                }
            }
            EntityWrite::Base(..)
            | EntityWrite::ModifierAdd(..)
            | EntityWrite::ModifierRemove(..) => {
                if let Some(e) = self.entities.get_mut(id) {
                    write_attribute(e, w);
                }
            }
            EntityWrite::Damage {
                amount,
                attacker,
                kind,
                kill,
                asked,
                cause,
                direct,
            } => {
                let by = (attacker >= 0)
                    .then(|| self.entities.get(attacker).map(|a| (a.pos, a.is_player())))
                    .flatten();
                let mut src = DamageSource::named(&kind);
                if let Some((pos, player)) = by {
                    src = src.caused_by(attacker, pos, player);
                }
                if direct != attacker && self.entities.get(direct).is_some() {
                    src = src.dealt_by(direct);
                }
                src.note.cause = cause;
                let src = crate::kills::with_tamer(&mut self.entities, src);
                if kill {
                    let quiet = asked && self.hush(id, method::DIE, true);
                    self.die_by(id, &src);
                    if quiet {
                        self.hush(id, method::DIE, false);
                    }
                    return;
                }
                let scoreboard = &self.world.cmd.scoreboard;
                if !crate::combat::player_hit_allowed(scoreboard, &self.entities, id, &src) {
                    return;
                }
                // Death messages name the attacker like a vanilla hit.
                let name = crate::survival::Striker::behind(scoreboard, &mut self.entities, &src);
                let Some(e) = self.entities.get_mut(id) else {
                    return;
                };
                if e.is_player() {
                    let hit = crate::survival::damage::Hit {
                        src,
                        amount,
                        attacker: name,
                        tick,
                    };
                    crate::survival::damage::hurt(e, hit, &mut fx);
                } else if asked {
                    e.hurt_now(&src, amount, tick, &mut fx);
                } else {
                    e.hurt(&src, amount, tick, &mut fx);
                }
            }
            EntityWrite::Velocity(v) => {
                let Some(e) = self.entities.get_mut(id) else {
                    return;
                };
                e.vel = Vec3::new(v[0], v[1], v[2]);
                e.needs_sync = true;
                e.sync_velocity = true;
                // The client moves its own player.
                crate::player_events::motion_due(e);
            }
            EntityWrite::TagAdd(t) => self.edit_tag(id, t, true),
            EntityWrite::TagRemove(t) => self.edit_tag(id, t, false),
        }
        self.apply_effects(fx);
    }

    // Keeps the plugin class of an entity from being asked. False when it is not asked anyway.
    pub(crate) fn hush(&mut self, id: i32, what: i32, on: bool) -> bool {
        let asked = |e: &&mut GameEntity| !on || e.answers(what);
        let Some(e) = self.entities.get_mut(id).filter(asked) else {
            return false;
        };
        let own = &mut e.plugin_state_mut().own;
        if on {
            own.answers &= !what;
        } else {
            own.answers |= what;
        }
        true
    }

    fn edit_tag(&mut self, id: i32, tag: String, add: bool) {
        let Some(uuid) = self.entities.get(id).map(|e| e.uuid) else {
            return;
        };
        let mut set: std::collections::BTreeSet<String> =
            self.world.cmd.tags_of(&uuid).into_iter().collect();
        let changed = if add {
            set.len() < MAX_TAGS && set.insert(tag)
        } else {
            set.remove(&tag)
        };
        if changed {
            self.world.cmd.set_tags(uuid, set);
        }
    }
}

/// Sub operations of the recipe host call.
pub(crate) mod recipe {
    pub const ADD: i32 = 0;
    pub const REMOVE: i32 = 1;
    pub const GET: i32 = 2;
    pub const LIST: i32 = 3;
    pub const CLEAR: i32 = 4;
    pub const RESET: i32 = 5;
    pub const CHANGES: i32 = 6;
}

/// Marks a predicate choice in recipe descriptions.
const PREDICATE: i32 = i32::MIN;

/// Marks a choice of an item tag in recipe descriptions.
const TAG: i32 = i32::MIN + 1;

/// Tests a stack against a plugin predicate recipe choice.
pub(crate) fn predicate_choice(id: i32, s: &magnetite_protocol::types::ItemStack) -> bool {
    crate::plugin_events::fire(magnetite_jvm::events::RECIPE_CHOICE, |w| {
        w.int(id);
        crate::plugin_events::item(w, s);
    })
    .is_some_and(|v| v.has(2))
}

// Item ids.
pub(crate) fn ingredient(w: &mut WireWriter, i: &magnetite_inventory::Ingredient) {
    if let Some(id) = i.predicate {
        w.int(PREDICATE).int(id);
        match i.exact.first() {
            Some(s) => crate::plugin_events::item(w, s),
            None => {
                w.int(0);
            }
        }
        return;
    }
    if !i.exact.is_empty() {
        w.int(-(i.exact.len() as i32));
        for s in &i.exact {
            crate::plugin_events::item(w, s);
        }
        return;
    }
    if let Some(tag) = &i.tag {
        w.int(TAG).str(tag);
    }
    w.int(i.listed.len() as i32);
    for id in &i.listed {
        w.int(*id);
    }
}

// Describes a recipe, its kind, result, group and category.
fn describe(r: &magnetite_inventory::Recipe, w: &mut WireWriter) {
    use magnetite_inventory::recipe::{Kind, Special};
    let kind = match &r.kind {
        Kind::Shaped(_) => 0,
        Kind::Shapeless(_) => 1,
        Kind::Cooking { .. } => 2,
        Kind::Stonecutting(_) => 3,
        Kind::SmithTransform { .. } => 4,
        Kind::Transmute { .. } => 5,
        Kind::SmithTrim { .. } => 6,
        Kind::Special(..) => 7,
    };
    w.int(kind);
    // Most special recipes make their result from the grid.
    let made = match &r.kind {
        Kind::Special(s, _) => !matches!(s, Special::Dye | Special::Imbue),
        _ => false,
    };
    if made {
        crate::plugin_events::item(w, &magnetite_protocol::types::ItemStack::empty());
    } else {
        crate::plugin_events::item(w, &r.result);
    }
    w.str(&r.group).str(&r.category);
    match &r.kind {
        Kind::Shaped(s) => {
            w.int(s.w as i32).int(s.h as i32);
            for cell in &s.cells {
                match cell {
                    Some(i) => ingredient(w, i),
                    None => {
                        w.int(0);
                    }
                }
            }
        }
        Kind::Shapeless(list) => {
            w.int(list.len() as i32);
            for i in list {
                ingredient(w, i);
            }
        }
        Kind::Cooking {
            station,
            ingredient: i,
            xp,
            time,
        } => {
            use magnetite_inventory::Cook;
            let s = match station {
                Cook::Smelting => 0,
                Cook::Blasting => 1,
                Cook::Smoking => 2,
                Cook::Campfire => 3,
            };
            w.int(s);
            ingredient(w, i);
            w.double(f64::from(*xp)).int(*time);
        }
        Kind::Stonecutting(i) => ingredient(w, i),
        Kind::SmithTransform {
            template,
            base,
            addition,
        } => {
            ingredient(w, template);
            ingredient(w, base);
            ingredient(w, addition);
            w.int(i32::from(r.copy_components));
        }
        Kind::SmithTrim {
            template,
            base,
            addition,
            pattern,
        } => {
            ingredient(w, template);
            ingredient(w, base);
            ingredient(w, addition);
            w.str(pattern);
            w.int(i32::from(r.copy_components));
        }
        Kind::Transmute { input, material } => {
            ingredient(w, input);
            ingredient(w, material);
        }
        Kind::Special(..) => {}
    }
}

impl GameHost {
    /// Handles the recipe host call. The next main window resends the recipe list and book.
    pub(crate) fn plugin_recipe(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let op = r.int().ok_or(-1)?;
        let change = match op {
            recipe::ADD => {
                let id = text(r)?;
                let json: serde_json::Value =
                    serde_json::from_str(r.str().ok_or(-1)?).map_err(|_| -1)?;
                if !json.is_object() {
                    return Err(-1);
                }
                // A recipe id that exists is refused.
                if magnetite_inventory::recipe_exists(&id) {
                    w.int(0);
                    return Ok(());
                }
                w.int(1);
                PluginRecipe::Set(id, json)
            }
            recipe::REMOVE => {
                let id = text(r)?;
                let known = magnetite_inventory::recipe_exists(&id);
                w.int(i32::from(known));
                if !known {
                    return Ok(());
                }
                PluginRecipe::Remove(id)
            }
            recipe::GET => {
                let id = text(r)?;
                let all = magnetite_inventory::recipes();
                match all.get(&id) {
                    Some(rec) => describe(rec, w),
                    None => crate::plugin_brewing::describe(all.brew_by_id(&id).ok_or(-1)?, w),
                }
                return Ok(());
            }
            recipe::LIST => {
                // A trailing one asks for each recipe described after its id.
                let full = r.int() == Some(1);
                let all = magnetite_inventory::recipes();
                w.int((all.all.len() + all.brewing.len()) as i32);
                for rec in &all.all {
                    w.str(&rec.id);
                    if full {
                        describe(rec, w);
                    }
                }
                for brew in &all.brewing {
                    w.str(&brew.id);
                    if full {
                        crate::plugin_brewing::describe(brew, w);
                    }
                }
                return Ok(());
            }
            recipe::CHANGES => {
                let since = r.long().ok_or(-1)?;
                let generation = magnetite_inventory::recipe::recipes_generation() as i64;
                if since == generation {
                    w.long(generation);
                    return Ok(());
                }
                let changed = magnetite_inventory::recipe::changed_recipes();
                w.long(changed.generation as i64);
                w.int(i32::from(changed.cleared));
                w.int(changed.recipes.len() as i32);
                for (id, json) in &changed.recipes {
                    w.str(id);
                    if json.is_null() {
                        w.str("");
                    } else {
                        w.str(&json.to_string());
                    }
                }
                return Ok(());
            }
            recipe::CLEAR => PluginRecipe::Clear,
            recipe::RESET => PluginRecipe::Reset,
            _ => return Err(-1),
        };
        // Players know recipes by their place in the list they got.
        self.recipes_before
            .lock()
            .get_or_insert_with(magnetite_inventory::recipes);
        magnetite_inventory::change_plugin_recipes(change);
        Ok(())
    }
}

impl Game {
    /// Sends every player the recipe list and book again after plugins changed recipes.
    pub(crate) fn resend_recipes(&mut self) {
        let Some(before) = self.host.recipes_before.lock().take() else {
            return;
        };
        let ids: Vec<i32> = self.views.keys().copied().collect();
        for id in ids {
            if let Some(e) = self.entities.get_mut(id) {
                let book = crate::containers::recipe_book_in(e, before);
                crate::containers::reload_recipe_book(e, &book);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::sub;
    use crate::game::test_server::TestServer;
    use magnetite_jvm::wire::{WireReader, WireWriter};
    use magnetite_nbt::{Compound, Tag};

    // Sends one entity host call the way the bridge does.
    fn call(s: &TestServer, w: WireWriter) {
        let bytes = w.finish();
        let mut out = WireWriter::new();
        s.game
            .host
            .plugin_entity(&mut WireReader::new(&bytes), &mut out)
            .expect("host call");
    }

    fn request(id: i32, op: i32) -> WireWriter {
        let mut w = WireWriter::new();
        w.int(id).int(op);
        w
    }

    fn modifier(id: i32, attr: &str, key: &str, amount: f64, flag: Option<i32>) -> WireWriter {
        let mut w = request(id, sub::MODIFIER_ADD);
        w.str(attr).str(key).double(amount).int(0);
        if let Some(f) = flag {
            w.int(f);
        }
        w
    }

    fn saved<'a>(tag: &'a Compound, attr: &str) -> Option<&'a Compound> {
        let Some(Tag::List(list)) = tag.get("attributes") else {
            return None;
        };
        list.iter()
            .filter_map(Tag::as_compound)
            .find(|c| c.get("id").and_then(Tag::as_str) == Some(attr))
    }

    #[test]
    fn health_follows_a_max_health_raised_before_it() {
        let mut s = TestServer::new("attr-health");
        s.join(0, 1, false);
        s.ingest();
        let id = *s.game.views.keys().next().expect("player");
        let mut base = request(id, sub::ATTRIBUTE_BASE);
        base.str("minecraft:max_health").double(40.0f64);
        crate::world_access::bind(&s.game);
        call(&s, base);
        crate::world_access::unbind();
        let shown = s.game.host.player(id).expect("host").record()[crate::host::field::MAX_HEALTH];
        assert_eq!(f64::from_bits(shown as u64), 40.0);

        // A spawned armor stand and cow still wait for their world.
        for kind in ["minecraft:cow", "minecraft:armor_stand"] {
            let at = s.game.entities.get(id).expect("player").pos;
            let mut spawn = WireWriter::new();
            spawn.str(kind).double(at.x).double(at.y).double(at.z);
            spawn
                .bytes(&[])
                .str("CUSTOM")
                .int(0)
                .double(0.0)
                .double(0.0);
            let mut out = WireWriter::new();
            s.game
                .host
                .mob_spawn(0, &mut WireReader::new(&spawn.finish()), &mut out)
                .expect("spawn");
            let mob = match s.game.host.ops.lock().pending.last() {
                Some(crate::host_ops::Pending::Spawn(_, e)) => e.id,
                _ => panic!("no spawn"),
            };
            let mut base = request(mob, sub::ATTRIBUTE_BASE);
            base.str("minecraft:max_health").double(60.0f64);
            call(&s, base);
            s.game.host.edit_queued(mob, |_, e| e.set_health(55.0));
            s.game.apply_host_ops();
            let rec = crate::host_mobs::MobRec::of(s.game.entities.get(mob).expect("mob"));
            assert_eq!((rec.health, rec.max_health), (55.0, 60.0), "{kind}");
        }
    }

    #[test]
    fn plugin_modifiers_and_bases_survive_a_rejoin_but_transient_ones_do_not() {
        let mut s = TestServer::new("attr-save");
        s.join(0, 1, false);
        s.ingest();
        let id = *s.game.views.keys().next().expect("player");
        // An old bridge sends no flag.
        call(
            &s,
            modifier(id, "minecraft:max_health", "plugin:boost", 4.0, None),
        );
        call(
            &s,
            modifier(id, "minecraft:armor", "plugin:plate", 2.0, Some(0)),
        );
        call(
            &s,
            modifier(id, "minecraft:luck", "plugin:charm", 1.0, Some(1)),
        );
        let mut base = request(id, sub::ATTRIBUTE_BASE);
        base.str("minecraft:attack_damage").double(3.0f64);
        call(&s, base);
        let mut speed = request(id, sub::EFFECT_ADD);
        speed.str("minecraft:speed").int(1).int(600).int(6);
        call(&s, speed);
        s.game.apply_entity_writes();

        let e = s.game.entities.get(id).expect("player");
        let attrs = &e.player().expect("player").survival.attrs;
        assert_eq!(attrs.value("max_health"), 24.0);
        assert_eq!(attrs.value("luck"), 1.0);
        assert!(
            attrs
                .modifier("movement_speed", "minecraft:effect.speed")
                .is_some()
        );
        let tag = crate::storage::player_to_nbt(e).expect("player data");
        let health = saved(&tag, "minecraft:max_health").expect("max health saved");
        assert_eq!(health.get("base"), Some(&Tag::Double(20.0)));
        let Some(Tag::List(mods)) = health.get("modifiers") else {
            panic!("modifiers saved");
        };
        let m = mods[0].as_compound().expect("modifier");
        assert_eq!(m.get("id").and_then(Tag::as_str), Some("plugin:boost"));
        assert_eq!(m.get("amount"), Some(&Tag::Double(4.0)));
        assert_eq!(m.get("operation").and_then(Tag::as_str), Some("add_value"));
        assert!(saved(&tag, "minecraft:armor").is_some());
        let damage = saved(&tag, "minecraft:attack_damage").expect("base saved");
        assert_eq!(damage.get("base"), Some(&Tag::Double(3.0)));
        assert!(damage.get("modifiers").is_none());
        // Transient plugin modifiers and effect modifiers stay out.
        assert!(saved(&tag, "minecraft:luck").is_none());
        assert!(saved(&tag, "minecraft:movement_speed").is_none());

        // A rejoin builds a fresh player and reads the saved data.
        let e = s.game.entities.get_mut(id).expect("player");
        let st = crate::survival::state(e).expect("state");
        st.attrs = magnetite_entity::Attributes::player();
        st.effects.clear();
        crate::survival::load(e, &tag);
        let attrs = &e.player().expect("player").survival.attrs;
        assert_eq!(attrs.value("max_health"), 24.0);
        assert!(attrs.is_permanent("max_health", "plugin:boost"));
        assert_eq!(attrs.value("armor"), 2.0);
        assert_eq!(attrs.base("attack_damage"), 3.0);
        assert_eq!(attrs.value("luck"), 0.0);
        assert!(!attrs.is_permanent("movement_speed", "minecraft:effect.speed"));
        assert!(
            attrs
                .modifier("movement_speed", "minecraft:effect.speed")
                .is_some()
        );
        // Saving again gives the same attribute list.
        let again = crate::storage::player_to_nbt(e).expect("player data");
        assert_eq!(again.get("attributes"), tag.get("attributes"));
    }
}
