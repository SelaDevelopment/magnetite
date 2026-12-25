// Vehicles, hanging entities, potions and fireworks.

use crate::Gone;
use crate::boat::BoatData;
use crate::cart::CartData;
use crate::entity::{Body, DamageSource, Effect, Entity, Level};
use crate::firework::FireworkData;
use crate::hanging::{FrameData, PaintingData};
use crate::math::{Rng, Vec3};
use crate::potion::{CloudData, PotionData};
use crate::thing::{Thing, ThingKind};
use magnetite_data::entities;
use std::convert::Infallible;

/// Kind specific state of the entities in this module.
#[derive(Debug, Clone)]
pub enum Ext {
    /// Boat, chest boat or raft.
    Boat(Box<BoatData>),
    /// Any minecart.
    Cart(Box<CartData>),
    /// Item frame or glow item frame.
    Frame(Box<FrameData>),
    Painting(Box<PaintingData>),
    /// Leash knot on a fence.
    Knot,
    /// Splash or lingering potion in flight.
    Potion(Box<PotionData>),
    /// Area effect cloud.
    Cloud(Box<CloudData>),
    /// Firework rocket.
    Firework(Box<FireworkData>),
    /// Armor stand with its equipment.
    Stand(Box<crate::stand::StandData>),
    /// Eye of ender flying to a stronghold.
    Eye(Box<crate::eye::EyeData>),
    /// Ominous item spawner of a trial spawner.
    ItemSpawner(Box<crate::item_spawner::ItemSpawnerData>),
    /// Wind charge, llama spit, shulker bullet or evoker fangs.
    Missile(Box<crate::missile::Missile>),
    /// Placeholder while the real value is borrowed for a tick.
    Taken,
}

impl Ext {
    /// Gravity of the entity kind.
    pub fn gravity(&self) -> f64 {
        match self {
            Ext::Boat(_) => 0.04,
            Ext::Cart(_) => 0.04,
            Ext::Potion(_) => 0.05,
            Ext::Missile(m) => m.gravity(),
            _ => 0.0,
        }
    }
}

/// Entity of a type holding the given state.
pub(crate) fn make(name: &str, id: i32, pos: Vec3, rng: Rng, ext: Ext) -> Entity<Infallible> {
    let info = entities::by_name(name).unwrap_or_else(|| panic!("entity type {name}"));
    let mut e = Entity::new(
        info,
        id,
        pos,
        rng,
        Body::Thing(Box::new(Thing {
            owner: None,
            owner_is_player: false,
            owner_uuid: None,
            age: 0,
            kind: ThingKind::Ext(Box::new(ext)),
            api: Default::default(),
        })),
    );
    if matches!(
        e.thing().map(|t| &t.kind),
        Some(ThingKind::Ext(x)) if matches!(**x, Ext::Frame(_) | Ext::Painting(_) | Ext::Knot | Ext::Cloud(_) | Ext::Stand(_))
    ) {
        e.no_gravity = true;
    }
    e
}

/// Block property value of a state.
pub(crate) fn prop(state: u32, key: &str) -> Option<&'static str> {
    let b = magnetite_data::blocks::block_of_state(state)?;
    let mut idx = state - b.first_state;
    for (name, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        if *name == key {
            return Some(vals[(idx % n) as usize]);
        }
        idx /= n;
    }
    None
}

/// True if the entity type is in an entity type tag.
pub(crate) fn in_entity_tag(kind: u32, tag: &str) -> bool {
    magnetite_data::network::tags()
        .get("minecraft:entity_type")
        .and_then(|t| t.get(tag))
        .is_some_and(|v| v.contains(&(kind as i32)))
}

impl<P> Entity<P> {
    /// State of this module.
    pub fn ext(&self) -> Option<&Ext> {
        match &self.thing()?.kind {
            ThingKind::Ext(x) => Some(x),
            _ => None,
        }
    }

    /// Mutable state of this module.
    pub fn ext_mut(&mut self) -> Option<&mut Ext> {
        match &mut self.thing_mut()?.kind {
            ThingKind::Ext(x) => Some(x),
            _ => None,
        }
    }

    /// Runs a closure with the state taken out of the entity.
    pub(crate) fn with_ext<R>(&mut self, f: impl FnOnce(&mut Self, &mut Ext) -> R) -> Option<R> {
        let slot = self.ext_mut()?;
        let mut x = std::mem::replace(slot, Ext::Taken);
        let r = f(self, &mut x);
        if let Some(slot) = self.ext_mut() {
            *slot = x;
        }
        Some(r)
    }

    /// One tick of an entity of this module.
    pub fn tick_ext(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        // Boats and minecarts report where they went.
        let from = (matches!(self.ext(), Some(Ext::Boat(_) | Ext::Cart(_)))
            && crate::vehicle_events::moves_listened())
        .then(|| crate::vehicle_events::spot(self));
        let vehicle = matches!(self.ext(), Some(Ext::Boat(_) | Ext::Cart(_)));
        self.tick_ext_inner(level, fx);
        if vehicle && !self.removed {
            crate::work_hooks::vehicle_update(self);
        }
        if let Some(from) = from
            && !self.removed
        {
            let to = crate::vehicle_events::spot(self);
            crate::vehicle_events::moved(crate::vehicle_events::Ref::of(self), from, to);
        }
    }

    fn tick_ext_inner(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        // A stand keeps its data in place.
        if matches!(self.ext(), Some(Ext::Stand(_))) {
            self.telling_moves(fx, |e, fx| e.tick_stand(level, fx));
            return;
        }
        self.with_ext(|e, x| match x {
            Ext::Boat(b) => e.tick_boat(level, b, fx),
            Ext::Cart(c) => e.tick_cart(level, c, fx),
            Ext::Frame(f) => e.tick_frame(level, f, fx),
            Ext::Painting(p) => e.tick_painting(level, p, fx),
            Ext::Knot => e.tick_knot(level, fx),
            Ext::Stand(_) => {}
            Ext::Potion(p) => e.tick_potion(level, p, fx),
            Ext::Cloud(c) => e.tick_cloud(level, c, fx),
            Ext::Firework(f) => e.tick_firework(level, f, fx),
            Ext::Eye(d) => e.tick_eye(level, d, fx),
            Ext::ItemSpawner(d) => e.tick_item_spawner(level, d, fx),
            Ext::Missile(m) => e.tick_missile(level, m, fx),
            Ext::Taken => {}
        });
    }

    /// Damage to an entity of this module.
    pub(crate) fn hurt_ext(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        // A stand keeps its data in place for plugins.
        if self.stand().is_some() {
            return self.hurt_stand(src, fx);
        }
        self.with_ext(|e, x| match x {
            Ext::Boat(b) => e.hurt_boat(b, src, amount, fx),
            Ext::Cart(c) => e.hurt_cart(c, src, amount, tick, fx),
            Ext::Frame(f) => e.hurt_frame(f, src, fx),
            Ext::Painting(_) | Ext::Knot => e.hurt_hanging(src, fx),
            Ext::Stand(_) | Ext::Cloud(_) | Ext::Taken => false,
            Ext::Missile(m) => e.hurt_missile(m, src, fx),
            Ext::Potion(_) | Ext::Firework(_) | Ext::Eye(_) | Ext::ItemSpawner(_) => false,
        })
        .unwrap_or(false)
    }

    /// Removes a vehicle or fixture without drops.
    pub fn discard(&mut self, why: Gone, fx: &mut Vec<Effect>) {
        if !self.removed {
            self.removed = true;
            fx.push(Effect::Remove(self.id, why));
        }
    }
}

fn items_to_nbt(items: &[magnetite_protocol::types::ItemStack]) -> magnetite_nbt::Tag {
    use magnetite_nbt::Tag;
    let mut list = Vec::new();
    for (i, s) in items.iter().enumerate() {
        if s.is_empty() {
            continue;
        }
        let mut c = crate::item_nbt::item_to_nbt(s);
        c.insert("Slot".into(), Tag::Byte(i as i8));
        list.push(Tag::Compound(c));
    }
    Tag::List(list)
}

fn items_from_nbt(
    tag: &magnetite_nbt::Compound,
    items: &mut [magnetite_protocol::types::ItemStack],
) {
    let Some(magnetite_nbt::Tag::List(l)) = tag.get("Items") else {
        return;
    };
    for t in l {
        let Some(c) = t.as_compound() else { continue };
        let slot = c.get("Slot").and_then(|s| s.as_i64()).unwrap_or(-1);
        if let Some(stack) = crate::item_nbt::item_from_nbt(c)
            && slot >= 0
            && (slot as usize) < items.len()
        {
            items[slot as usize] = stack;
        }
    }
}

/// Saved fields of an entity of this module at an age in ticks.
pub(crate) fn save(x: &Ext, age: i32, tag: &mut magnetite_nbt::Compound) -> bool {
    use magnetite_nbt::Tag;
    match x {
        Ext::Boat(b) => {
            if b.chest {
                tag.insert("Items".into(), items_to_nbt(&b.items));
            }
        }
        Ext::Cart(c) => {
            if c.has_inventory() {
                tag.insert("Items".into(), items_to_nbt(&c.items));
            }
            tag.insert("FlippedRotation".into(), Tag::from(c.flipped));
            // Vanilla saves its first tick flag here.
            tag.insert("HasTicked".into(), Tag::from(false));
            match c.kind {
                crate::CartKind::Furnace => {
                    tag.insert("Fuel".into(), Tag::Short(c.fuel as i16));
                    tag.insert("PushX".into(), Tag::Double(c.push.x));
                    tag.insert("PushZ".into(), Tag::Double(c.push.z));
                }
                crate::CartKind::Tnt => {
                    tag.insert("fuse".into(), Tag::Int(c.fuse));
                    if c.power != 4.0 {
                        tag.insert("explosion_power".into(), Tag::Float(c.power));
                    }
                    if c.api.speed_factor != 1.0 {
                        tag.insert(
                            "explosion_speed_factor".into(),
                            Tag::Float(c.api.speed_factor),
                        );
                    }
                }
                crate::CartKind::Hopper => {
                    tag.insert("Enabled".into(), Tag::from(c.enabled));
                }
                crate::CartKind::CommandBlock => {
                    for (k, v) in &c.command_block {
                        tag.insert(k.clone(), v.clone());
                    }
                }
                crate::CartKind::Spawner => {
                    for (k, v) in &c.spawner {
                        tag.insert(k.clone(), v.clone());
                    }
                }
                _ => {}
            }
        }
        Ext::Frame(f) => {
            if !f.item.is_empty() {
                tag.insert(
                    "Item".into(),
                    Tag::Compound(crate::item_nbt::item_to_nbt(&f.item)),
                );
            }
            tag.insert("ItemRotation".into(), Tag::Byte(f.rotation as i8));
            tag.insert("ItemDropChance".into(), Tag::Float(f.drop_chance));
            tag.insert("Facing".into(), Tag::Byte(f.dir as i8));
            tag.insert("Invisible".into(), Tag::from(f.invisible));
            tag.insert("Fixed".into(), Tag::from(f.fixed));
            tag.insert("block_pos".into(), Tag::IntArray(f.block.to_vec()));
        }
        Ext::Painting(p) => {
            let facing = match p.dir {
                3 => 0,
                4 => 1,
                2 => 2,
                _ => 3,
            };
            tag.insert("facing".into(), Tag::Byte(facing));
            tag.insert("block_pos".into(), Tag::IntArray(p.block.to_vec()));
            let name = magnetite_data::network::registry("minecraft:painting_variant")
                .and_then(|r| r.entries.get(p.variant as usize).map(|e| e.id.clone()));
            if let Some(n) = name {
                tag.insert("variant".into(), Tag::from(n.as_str()));
            }
        }
        // Knots are made again from the leads that use them.
        Ext::Knot => return false,
        Ext::Stand(_) => {}
        Ext::Potion(p) => {
            tag.insert(
                "Item".into(),
                Tag::Compound(crate::item_nbt::item_to_nbt(&p.item)),
            );
        }
        Ext::Cloud(c) => {
            tag.insert("Age".into(), Tag::Int(age));
            let effect = magnetite_data::registries::PARTICLE_TYPE.id("entity_effect");
            if Some(c.particle as u32) != effect
                && let Some(name) =
                    magnetite_data::registries::PARTICLE_TYPE.name(c.particle as u32)
            {
                let mut p = magnetite_nbt::Compound::new();
                p.insert("type".into(), Tag::from(name));
                tag.insert("custom_particle".into(), Tag::Compound(p));
            }
            tag.insert("Radius".into(), Tag::Float(c.radius));
            tag.insert("Duration".into(), Tag::Int(c.duration));
            tag.insert("WaitTime".into(), Tag::Int(c.wait_time));
            tag.insert("ReapplicationDelay".into(), Tag::Int(c.reapply_delay));
            tag.insert("DurationOnUse".into(), Tag::Int(c.duration_on_use));
            tag.insert("RadiusOnUse".into(), Tag::Float(c.radius_on_use));
            tag.insert("RadiusPerTick".into(), Tag::Float(c.radius_per_tick));
            if c.scale != 1.0 {
                tag.insert("potion_duration_scale".into(), Tag::Float(c.scale));
            }
            let effects: Vec<Tag> = c
                .effects
                .iter()
                .skip(c.base)
                .filter_map(|e| {
                    let name = magnetite_data::registries::MOB_EFFECT.name(e.effect as u32)?;
                    let mut t = magnetite_nbt::Compound::new();
                    t.insert("id".into(), Tag::from(name));
                    t.insert("amplifier".into(), Tag::Byte(e.amplifier as i8));
                    t.insert("duration".into(), Tag::Int(e.duration));
                    t.insert("ambient".into(), Tag::from(e.ambient));
                    t.insert("show_particles".into(), Tag::from(e.visible));
                    t.insert("show_icon".into(), Tag::from(e.icon));
                    Some(Tag::Compound(t))
                })
                .collect();
            let mut contents = magnetite_nbt::Compound::new();
            if let Some(p) = &c.potion {
                contents.insert("potion".into(), Tag::from(p.as_str()));
            }
            contents.insert("custom_color".into(), Tag::Int(c.color));
            if !effects.is_empty() {
                contents.insert("custom_effects".into(), Tag::List(effects));
            }
            tag.insert("potion_contents".into(), Tag::Compound(contents));
        }
        Ext::Firework(f) => {
            tag.insert("Life".into(), Tag::Int(f.life));
            tag.insert("LifeTime".into(), Tag::Int(f.lifetime));
            tag.insert(
                "FireworksItem".into(),
                Tag::Compound(crate::item_nbt::item_to_nbt(&f.item)),
            );
            tag.insert("ShotAtAngle".into(), Tag::from(f.shot_at_angle));
        }
        Ext::ItemSpawner(d) => crate::item_spawner::save(d, tag),
        Ext::Missile(m) => crate::missile::save(m, tag),
        Ext::Eye(d) => {
            tag.insert(
                "Item".into(),
                Tag::Compound(crate::item_nbt::item_to_nbt(&d.item)),
            );
        }
        Ext::Taken => return false,
    }
    true
}

/// Entity of this module from saved data.
pub(crate) fn load(
    kind: &str,
    pos: Vec3,
    tag: &magnetite_nbt::Compound,
    id: i32,
) -> Option<Entity<Infallible>> {
    use magnetite_nbt::Tag;
    let short = kind.strip_prefix("minecraft:").unwrap_or(kind);
    let number = |k: &str| tag.get(k).and_then(crate::nbt::finite);
    let yaw = match tag.get("Rotation") {
        Some(Tag::List(l)) => l.first().and_then(crate::nbt::finite32).unwrap_or(0.0),
        _ => 0.0,
    };
    let num = |k: &str| tag.get(k).and_then(Tag::as_i64);
    if short.ends_with("_boat") || short.ends_with("_raft") {
        let mut e = crate::new_boat(id, kind, pos, yaw, crate::entity_rng());
        if let Some(Ext::Boat(b)) = e.ext_mut() {
            items_from_nbt(tag, &mut b.items);
        }
        return Some(e);
    }
    if short.ends_with("minecart") {
        let mut e = crate::new_minecart(id, kind, pos, yaw, crate::entity_rng())?;
        if let Some(Ext::Cart(c)) = e.ext_mut() {
            items_from_nbt(tag, &mut c.items);
            c.flipped = num("FlippedRotation").is_some_and(|v| v != 0);
            if let Some(v) = num("Fuel") {
                c.fuel = v as i32;
            }
            if let Some(v) = num("fuse") {
                c.fuse = v as i32;
            }
            let flt = |k: &str| number(k).map(|f| (f as f32).clamp(0.0, 128.0));
            if let Some(p) = flt("explosion_power") {
                c.power = p;
            }
            if let Some(f) = flt("explosion_speed_factor") {
                c.api.speed_factor = f;
            }
            if let Some(v) = num("Enabled") {
                c.enabled = v != 0;
            }
            if let Some(x) = number("PushX") {
                c.push.x = x;
            }
            if let Some(z) = number("PushZ") {
                c.push.z = z;
            }
            let (command, spawner) = (
                c.kind == crate::CartKind::CommandBlock,
                c.kind == crate::CartKind::Spawner,
            );
            for k in crate::cart::COMMAND_KEYS {
                if let (true, Some(v)) = (command, tag.get(k)) {
                    c.command_block.insert(k.into(), v.clone());
                }
            }
            for k in crate::cart::SPAWNER_KEYS {
                if let (true, Some(v)) = (spawner, tag.get(k)) {
                    c.spawner.insert(k.into(), v.clone());
                }
            }
        }
        e.sync_command_cart();
        return Some(e);
    }
    let block = || -> Option<[i32; 3]> {
        match tag.get("block_pos")? {
            Tag::IntArray(a) if a.len() == 3 => Some([a[0], a[1], a[2]]),
            _ => None,
        }
    };
    let here = [
        pos.x.floor() as i32,
        pos.y.floor() as i32,
        pos.z.floor() as i32,
    ];
    let stack = |key: &str| {
        tag.get(key)
            .and_then(|t| t.as_compound())
            .and_then(crate::item_nbt::item_from_nbt)
    };
    let plain = |name: &str| {
        let item = magnetite_data::registries::ITEM.id(name);
        magnetite_protocol::types::ItemStack::new(item.unwrap_or(0) as i32, 1)
    };
    if let Some(e) = crate::missile::load(short, pos, tag, id) {
        return Some(e);
    }
    match short {
        "splash_potion" | "lingering_potion" => {
            let item = stack("Item").unwrap_or_else(|| plain(short));
            Some(crate::potion::throw_potion(
                id,
                item,
                short == "lingering_potion",
                pos,
                Vec3::new(0.0, 0.0, 1.0),
                None,
                false,
                crate::entity_rng(),
            ))
        }
        "eye_of_ender" => Some(crate::eye::load_eye(id, pos, stack("Item"))),
        "ominous_item_spawner" => Some(crate::item_spawner::load(id, pos, tag)),
        "firework_rocket" => {
            let item = stack("FireworksItem").unwrap_or_else(|| plain(short));
            let angled = num("ShotAtAngle").is_some_and(|v| v != 0);
            let mut e = crate::firework::new_firework(
                id,
                item,
                pos,
                None,
                false,
                None,
                None,
                crate::entity_rng(),
            );
            if let Some(Ext::Firework(f)) = e.ext_mut() {
                f.life = num("Life").unwrap_or(0) as i32;
                f.lifetime = num("LifeTime").unwrap_or(0) as i32;
                f.shot_at_angle = angled;
            }
            e.meta.init(
                crate::firework::SHOT_AT_ANGLE,
                magnetite_protocol::types::MetaValue::Boolean(angled),
            );
            Some(e)
        }
        "area_effect_cloud" => {
            let mut data = CloudData {
                radius: 3.0,
                duration: 600,
                wait_time: 20,
                reapply_delay: 20,
                duration_on_use: 0,
                radius_on_use: 0.0,
                radius_per_tick: 0.0,
                effects: Vec::new(),
                potion: None,
                base: 0,
                scale: 1.0,
                color: 0,
                owner: None,
                victims: Vec::new(),
                particle: 0,
            };
            let flt = |k: &str, d: f32| tag.get(k).and_then(crate::nbt::finite32).unwrap_or(d);
            data.radius = flt("Radius", 3.0).clamp(0.0, crate::potion::WIDEST_CLOUD);
            data.duration = num("Duration").map_or(600, |v| v as i32);
            data.wait_time = num("WaitTime").map_or(20, |v| v as i32);
            data.reapply_delay = num("ReapplicationDelay").map_or(20, |v| v as i32);
            data.duration_on_use = num("DurationOnUse").unwrap_or(0) as i32;
            data.radius_on_use = flt("RadiusOnUse", 0.0);
            data.radius_per_tick = flt("RadiusPerTick", 0.0);
            data.scale = flt("potion_duration_scale", 1.0);
            if let Some(Tag::Compound(pc)) = tag.get("potion_contents") {
                data.color = pc.get("custom_color").and_then(Tag::as_i64).unwrap_or(0) as i32;
                // The base potion comes first.
                if let Some(p) = pc.get("potion").and_then(Tag::as_str) {
                    data.effects = crate::potion::base_potion_effects(p);
                    data.base = data.effects.len();
                    data.potion = Some(p.to_owned());
                }
                if let Some(Tag::List(list)) = pc.get("custom_effects") {
                    for e in list.iter().filter_map(Tag::as_compound) {
                        let Some(eid) = e
                            .get("id")
                            .and_then(Tag::as_str)
                            .and_then(|n| magnetite_data::registries::MOB_EFFECT.id(n))
                        else {
                            continue;
                        };
                        let g = |k: &str| e.get(k).and_then(Tag::as_i64);
                        data.effects.push(crate::potion::EffectSpec {
                            effect: eid as i32,
                            amplifier: g("amplifier").unwrap_or(0) as i32,
                            duration: g("duration").unwrap_or(0) as i32,
                            ambient: g("ambient").is_some_and(|v| v != 0),
                            visible: g("show_particles").is_none_or(|v| v != 0),
                            icon: g("show_icon").is_none_or(|v| v != 0),
                            hidden: None,
                        });
                    }
                }
            }
            if let Some(name) = tag
                .get("custom_particle")
                .and_then(Tag::as_compound)
                .and_then(|p| p.get("type"))
                .and_then(Tag::as_str)
                && let Some(p) = magnetite_data::registries::PARTICLE_TYPE.id(name)
            {
                data.particle = p as i32;
            } else if let Some(p) = magnetite_data::registries::PARTICLE_TYPE.id("entity_effect") {
                data.particle = p as i32;
            }
            let mut e = crate::potion::new_cloud(id, pos, data, crate::entity_rng());
            if let Some(t) = e.thing_mut() {
                t.age = num("Age").unwrap_or(0) as i32;
            }
            Some(e)
        }
        "item_frame" | "glow_item_frame" => {
            let dir = num("Facing").map_or(3, |v| v.clamp(0, 5) as u8);
            let at = block().unwrap_or(here);
            let mut e =
                crate::new_frame(id, short == "glow_item_frame", at, dir, crate::entity_rng());
            let mut item = None;
            let mut invisible = false;
            if let Some(Ext::Frame(f)) = e.ext_mut() {
                if let Some(c) = tag.get("Item").and_then(|t| t.as_compound())
                    && let Some(s) = crate::item_nbt::item_from_nbt(c)
                {
                    f.item = s;
                }
                f.rotation = num("ItemRotation").unwrap_or(0).rem_euclid(8) as i32;
                f.invisible = num("Invisible").is_some_and(|v| v != 0);
                f.fixed = num("Fixed").is_some_and(|v| v != 0);
                if let Some(d) = number("ItemDropChance") {
                    f.drop_chance = d as f32;
                }
                item = Some((f.item.clone(), f.rotation));
                if f.invisible {
                    invisible = true;
                }
            }
            if let Some((item, rot)) = item {
                e.meta
                    .init(9, magnetite_protocol::types::MetaValue::ItemStack(item));
                e.meta
                    .init(10, magnetite_protocol::types::MetaValue::Int(rot));
            }
            // An invisible frame hides through the shared flags.
            if invisible {
                e.meta
                    .init(0, magnetite_protocol::types::MetaValue::Byte(0x20));
            }
            Some(e)
        }
        "painting" => {
            let dir = match num("facing") {
                Some(1) => 4,
                Some(2) => 2,
                Some(3) => 5,
                _ => 3,
            };
            let at = block().unwrap_or(here);
            let reg = magnetite_data::network::registry("minecraft:painting_variant")?;
            let name = tag
                .get("variant")
                .and_then(Tag::as_str)
                .unwrap_or("minecraft:kebab");
            let vid = reg.id_of(name).unwrap_or(0) as i32;
            let short_name = name.strip_prefix("minecraft:").unwrap_or(name);
            let d =
                magnetite_data::files::data_json(&format!("painting_variant/{short_name}.json"));
            let size = d.map_or([1, 1], |d| {
                [
                    d["width"].as_i64().unwrap_or(1) as i32,
                    d["height"].as_i64().unwrap_or(1) as i32,
                ]
            });
            Some(crate::new_painting(
                id,
                at,
                dir,
                vid,
                size,
                crate::entity_rng(),
            ))
        }
        "leash_knot" => Some(crate::new_knot(
            id,
            block().unwrap_or(here),
            crate::entity_rng(),
        )),
        _ => None,
    }
}
