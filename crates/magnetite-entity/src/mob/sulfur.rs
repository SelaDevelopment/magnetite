// Sulfur cubes, the blocks they swallow, their archetype physics, pushing and knockback.

use super::equip::BODY;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level};
use crate::math::{Aabb, Vec3, mth};
use magnetite_data::entity_data::sulfur_cube;
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::sync::OnceLock;

/// Ticks a sheared sulfur cube waits before it swallows again.
const PICKUP_TIMER: i32 = 100;
/// Horizontal distance below which a player pushes a filled cube.
const PUSH_DISTANCE: f64 = 1.2999999523162842;
/// Tempt range of a sulfur cube.
const TEMPT_RANGE: f64 = 8.0;

/// One sulfur cube archetype, loaded from the data pack registry.
#[derive(Debug, Clone)]
struct ArcheDef {
    tag: String,
    mods: Vec<(&'static str, u8, f64)>,
    buoyant: bool,
    explosion: Option<(i32, f32, bool)>,
    contact: Option<(f32, bool, String)>,
    kb: (f32, f32),
    sounds: (String, String, f32, f32),
}

fn attr_name(s: &str) -> Option<&'static str> {
    Some(match s.strip_prefix("minecraft:").unwrap_or(s) {
        "knockback_resistance" => "knockback_resistance",
        "explosion_knockback_resistance" => "explosion_knockback_resistance",
        "bounciness" => "bounciness",
        "friction_modifier" => "friction_modifier",
        "air_drag_modifier" => "air_drag_modifier",
        _ => return None,
    })
}

fn archetypes() -> &'static [ArcheDef] {
    static ALL: OnceLock<Vec<ArcheDef>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out = Vec::new();
        for name in [
            "bouncy",
            "explosive",
            "fast_flat",
            "fast_sliding",
            "high_resistance",
            "hot",
            "light",
            "regular",
            "slow_bouncy",
            "slow_flat",
            "slow_sliding",
            "sticky",
        ] {
            let Some(j) =
                magnetite_data::files::data_json(&format!("sulfur_cube_archetype/{name}.json"))
            else {
                continue;
            };
            let mods = j["attribute_modifiers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| {
                    let op = match m["operation"].as_str()? {
                        "add_value" => crate::ADD_VALUE,
                        "add_multiplied_base" => crate::ADD_MULTIPLIED_BASE,
                        _ => crate::ADD_MULTIPLIED_TOTAL,
                    };
                    Some((
                        attr_name(m["attribute"].as_str()?)?,
                        op,
                        m["amount"].as_f64()?,
                    ))
                })
                .collect();
            let ex = &j["explosion"];
            let explosion = ex.is_object().then(|| {
                (
                    ex["fuse"].as_i64().unwrap_or(80) as i32,
                    ex["power"].as_f64().unwrap_or(4.0) as f32,
                    ex["causes_fire"].as_bool().unwrap_or(false),
                )
            });
            let c = &j["contact_damage"];
            let contact = c.is_object().then(|| {
                (
                    c["amount"].as_f64().unwrap_or(1.0) as f32,
                    c["attribute_to_source"].as_bool().unwrap_or(false),
                    c["damage_type"]
                        .as_str()
                        .unwrap_or("minecraft:generic")
                        .to_owned(),
                )
            });
            let k = &j["knockback_modifiers"];
            let s = &j["sound_settings"];
            out.push(ArcheDef {
                tag: j["items"]
                    .as_str()
                    .unwrap_or("")
                    .trim_start_matches('#')
                    .to_owned(),
                mods,
                buoyant: j["buoyant"].as_bool().unwrap_or(false),
                explosion,
                contact,
                kb: (
                    k["horizontal_power"].as_f64().unwrap_or(0.4125) as f32,
                    k["vertical_power"].as_f64().unwrap_or(0.09) as f32,
                ),
                sounds: (
                    s["hit_sound"].as_str().unwrap_or("").to_owned(),
                    s["push_sound"].as_str().unwrap_or("").to_owned(),
                    s["push_sound_cooldown"].as_f64().unwrap_or(0.5) as f32,
                    s["push_sound_impulse_threshold"].as_f64().unwrap_or(0.2) as f32,
                ),
            });
        }
        out
    })
}

/// True when an item is in an item tag.
pub(crate) fn item_in_tag(tag: &str, item: i32) -> bool {
    let tag = tag.trim_start_matches('#');
    let full = if tag.contains(':') {
        tag.to_owned()
    } else {
        format!("minecraft:{tag}")
    };
    magnetite_data::network::tags()
        .get("minecraft:item")
        .and_then(|t| t.get(&full))
        .is_some_and(|v| v.contains(&item))
}

/// True for items a sulfur cube swallows.
pub fn swallowable(item: &ItemStack) -> bool {
    !item.is_empty() && item_in_tag("minecraft:sulfur_cube_swallowable", item.item)
}

/// Physics and reactions a swallowed block gives, the merged matching archetypes.
#[derive(Debug, Clone, PartialEq)]
pub struct Archetype {
    /// Bounce off blocks, zero to one.
    pub bounciness: f64,
    /// Ground friction modifier.
    pub friction: f32,
    /// Air drag modifier.
    pub air_drag: f32,
    /// Knockback resistance, minus two to one.
    pub knockback_resistance: f64,
    /// Explosion knockback resistance, zero to one.
    pub explosion_resistance: f64,
    /// Floats in fluids.
    pub buoyant: bool,
    /// Fuse, power and fire of the explosive archetype.
    pub explosion: Option<(i32, f32, bool)>,
    /// Contact damage amount, whether the cube is the source, and the damage type.
    pub contact: Vec<(f32, bool, String)>,
    /// Horizontal and vertical knockback power of a hit.
    pub kb: (f32, f32),
    pub hit_sound: String,
    pub push_sound: String,
    /// Seconds between push sounds.
    pub push_cooldown: f32,
    /// Push speed above which the push sound plays.
    pub push_threshold: f32,
}

fn attribute(base: f64, mods: &[(f64, u8)], lo: f64, hi: f64) -> f64 {
    let mut b = base;
    for (a, _) in mods.iter().filter(|(_, op)| *op == crate::ADD_VALUE) {
        b += a;
    }
    let mut total = b;
    for (a, _) in mods
        .iter()
        .filter(|(_, op)| *op == crate::ADD_MULTIPLIED_BASE)
    {
        total += b * a;
    }
    for (a, _) in mods
        .iter()
        .filter(|(_, op)| *op == crate::ADD_MULTIPLIED_TOTAL)
    {
        total *= 1.0 + a;
    }
    total.clamp(lo, hi)
}

/// Archetype of a swallowed item, none for items no archetype lists.
pub fn archetype_of(item: &ItemStack) -> Option<Archetype> {
    if item.is_empty() {
        return None;
    }
    let matching: Vec<&ArcheDef> = archetypes()
        .iter()
        .filter(|a| item_in_tag(&a.tag, item.item))
        .collect();
    let last = matching.last()?;
    let mods = |name: &str| -> Vec<(f64, u8)> {
        matching
            .iter()
            .flat_map(|a| a.mods.iter())
            .filter(|(n, _, _)| *n == name)
            .map(|(_, op, amount)| (*amount, *op))
            .collect()
    };
    Some(Archetype {
        bounciness: attribute(0.0, &mods("bounciness"), 0.0, 1.0),
        friction: attribute(1.0, &mods("friction_modifier"), 0.0, 2048.0) as f32,
        air_drag: attribute(1.0, &mods("air_drag_modifier"), 0.0, 2048.0) as f32,
        knockback_resistance: attribute(0.0, &mods("knockback_resistance"), -2.0, 1.0),
        explosion_resistance: attribute(0.0, &mods("explosion_knockback_resistance"), 0.0, 1.0),
        buoyant: matching.iter().any(|a| a.buoyant),
        explosion: matching.iter().rev().find_map(|a| a.explosion),
        contact: matching.iter().filter_map(|a| a.contact.clone()).collect(),
        kb: last.kb,
        hit_sound: last.sounds.0.clone(),
        push_sound: last.sounds.1.clone(),
        push_cooldown: last.sounds.2,
        push_threshold: last.sounds.3,
    })
}

/// State of a sulfur cube beside the cube mob basics.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SulfurState {
    /// Ticks before it may swallow again after shearing.
    pub pickup_timer: i32,
    /// Ticks before the next push sound.
    pub push_cooldown: i32,
    /// Archetype of the swallowed block.
    pub arche: Option<Archetype>,
    /// Item id the archetype was made for.
    body: i32,
    /// Direction the cube faces and hops toward.
    want_yaw: f32,
    /// Hops quickly toward a lure.
    aggressive: bool,
    /// Speed share of a wanted move this tick, none to stand still.
    wanted: Option<f64>,
    /// Ticks until the next hop.
    jump_delay: i32,
    /// Ticks until a new random direction.
    next_turn: i32,
    /// Random direction in degrees.
    chosen: f32,
    /// Ticks the tempt goal rests after losing its player.
    calm_down: i32,
    /// The tempt goal runs.
    tempted: bool,
    /// Eye and look of the last player hit, for the aimed knockback.
    pub aim: Option<(Vec3, Vec3)>,
    /// A picked up item waits for its absorb sound.
    absorbed: bool,
}

impl<P> Entity<P> {
    fn sulfur(&mut self) -> &mut SulfurState {
        self.m()
            .x
            .sulfur
            .get_or_insert_with(|| Box::new(SulfurState::default()))
    }

    fn sulfur_ref(&self) -> Option<&SulfurState> {
        self.mob()?.x.sulfur.as_deref()
    }

    /// Archetype of the swallowed block of a sulfur cube.
    pub fn sulfur_archetype(&self) -> Option<&Archetype> {
        self.sulfur_ref()?.arche.as_ref()
    }

    /// True when a sulfur cube holds a block.
    pub fn sulfur_full(&self) -> bool {
        self.mob().is_some_and(|m| !m.x.equip.body.is_empty())
    }

    /// True when the fuse of a sulfur cube burns.
    pub fn sulfur_primed(&self) -> bool {
        matches!(
            self.meta.get(sulfur_cube::MAX_FUSE.index),
            Some(MetaValue::Int(f)) if *f >= 0
        ) && self.kind.name == "minecraft:sulfur_cube"
    }

    /// Sets up a new sulfur cube, adults are size two and babies size one.
    pub(crate) fn init_sulfur(&mut self) {
        self.meta
            .init(sulfur_cube::MAX_FUSE.index, MetaValue::Int(-1));
        let baby = self.m().x.age < 0;
        self.set_cube_size(if baby { 1 } else { 2 });
        let yaw = self.yaw;
        let s = self.sulfur();
        s.want_yaw = yaw;
    }

    // Refreshes the archetype after the body slot changed, like collectEquipmentChanges.
    fn sulfur_body_check(&mut self) {
        let body = self.m().x.equip.body.clone();
        let id = if body.is_empty() { 0 } else { body.item };
        if self.sulfur().body == id {
            return;
        }
        let arche = archetype_of(&body);
        let s = self.sulfur();
        s.body = id;
        s.arche = arche;
        if id != 0 {
            s.wanted = None;
            s.tempted = false;
            let m = self.m();
            m.speed = 0.0;
            m.zza = 0.0;
        }
    }

    /// Friction modifier, air drag modifier and omnidirectional drag of a mob.
    pub(crate) fn drag_mods(&self) -> (f32, f32, bool) {
        match self.sulfur_archetype() {
            Some(a) if self.sulfur_full() => (a.friction, a.air_drag, true),
            _ => (1.0, 1.0, false),
        }
    }

    /// Bounciness of an entity for collisions, like getEntityBounciness.
    pub(crate) fn entity_bounciness(&self) -> f64 {
        match self.sulfur_archetype() {
            Some(a) if self.sulfur_full() => a.bounciness,
            _ => 0.0,
        }
    }

    /// Air drag of a mob, like LivingEntity getAirDrag.
    pub(crate) fn mob_air_drag(&self) -> f32 {
        let (_, air, omni) = self.drag_mods();
        let base = if omni { 0.91f32 } else { 0.98 };
        (1.0 - (1.0 - base) * air).clamp(0.0, 1.0)
    }

    /// Knockback resistance with the archetype modifier.
    pub(crate) fn sulfur_knockback_resistance(&self) -> Option<f64> {
        let a = self.sulfur_archetype()?;
        self.sulfur_full().then_some(a.knockback_resistance)
    }

    /// True when a filled sulfur cube may explode, like canExplode.
    pub fn sulfur_can_explode(&self) -> bool {
        self.sulfur_full()
            && self
                .sulfur_archetype()
                .is_some_and(|a| a.explosion.is_some())
            && self.is_alive()
            && !self.sulfur_primed()
    }

    fn sulfur_prime(&self, imminent: bool, powered_only: bool, fx: &mut Vec<Effect>) {
        if self.sulfur_can_explode() {
            fx.push(Effect::Game(GameOp::PrimeSulfur {
                cube: self.id,
                imminent,
                powered_only,
            }));
        }
    }

    /// A sulfur cube swallows an item, the old one pops out, like SulfurCube equipItem.
    pub fn sulfur_swallow(&mut self, item: &ItemStack, fx: &mut Vec<Effect>) -> bool {
        if self.m().x.age < 0 {
            return false;
        }
        let old = self.m().x.equip.body.clone();
        if !old.is_empty() {
            if old.item == item.item {
                return false;
            }
            let h = self.cube_height() * 0.5;
            let it = crate::item::new_item(
                0,
                self.pos + Vec3::new(0.0, h, 0.0),
                old,
                None,
                10,
                crate::entity::entity_rng(),
            );
            fx.push(Effect::Spawn(Box::new(it)));
        }
        let mut one = item.clone();
        one.count = 1;
        self.set_equipment(BODY, one);
        self.sulfur_body_check();
        let p = self.cube_pitch();
        self.play_sound("minecraft:entity.sulfur_cube.absorb", 1.0, p, fx);
        true
    }

    /// Shears out the swallowed block, like SulfurCube shear.
    pub fn sulfur_shear(&mut self, fx: &mut Vec<Effect>) -> bool {
        let old = self.m().x.equip.body.clone();
        if old.is_empty() {
            return false;
        }
        self.set_equipment(BODY, ItemStack::empty());
        let h = self.cube_height() * 0.5;
        let it = crate::item::new_item(
            0,
            self.pos + Vec3::new(0.0, h, 0.0),
            old,
            None,
            10,
            crate::entity::entity_rng(),
        );
        fx.push(Effect::Spawn(Box::new(it)));
        let p = self.cube_pitch();
        self.play_sound("minecraft:entity.sulfur_cube.eject", 1.0, p, fx);
        self.sulfur().pickup_timer = PICKUP_TIMER;
        self.sulfur_body_check();
        true
    }

    /// True when a sulfur cube would take a dropped item, the checks of pickUpItem.
    pub fn sulfur_can_pickup(&mut self, item: &ItemStack) -> bool {
        let timer = self.sulfur().pickup_timer;
        !(self.sulfur_full() || self.m().x.age < 0 || timer > 0 || !swallowable(item))
    }

    /// A sulfur cube takes a dropped swallowable item, like pickUpItem.
    pub(crate) fn sulfur_pickup(&mut self, item: &ItemStack) -> bool {
        if !self.sulfur_can_pickup(item) {
            return false;
        }
        let mut one = item.clone();
        one.count = 1;
        self.set_equipment(BODY, one);
        self.sulfur_body_check();
        self.sulfur().absorbed = true;
        if let Some(m) = self.mob_mut() {
            m.x.persistent = true;
        }
        true
    }

    /// A baby sulfur cube eats a slime ball and grows, like the baby branch of mobInteract.
    pub fn sulfur_feed(&mut self, fx: &mut Vec<Effect>) -> bool {
        let age = self.m().x.age;
        if age >= 0 {
            return false;
        }
        let grow = (-age) / 20 * 2 / 10;
        let new_age = (age + grow * 20).min(0);
        self.apply_age(new_age);
        if new_age >= 0 {
            self.set_cube_size(2);
        }
        let pitch = self.cube_pitch();
        self.play_sound("minecraft:entity.sulfur_cube.small.eat", 1.0, pitch, fx);
        true
    }

    fn cube_height(&self) -> f64 {
        self.kind.height as f64 * self.mob().map_or(1, |m| m.x.size) as f64
    }

    fn cube_pitch(&mut self) -> f32 {
        let tiny = self.mob().is_some_and(|m| m.x.size <= 1);
        let adj = if tiny { 1.4 } else { 0.8 };
        ((self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0) * adj
    }

    /// Damage reaction of a filled sulfur cube, true when the hit only pushes it.
    pub(crate) fn sulfur_hurt(
        &mut self,
        src: &DamageSource,
        amount: f32,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.sulfur_primed() && !src.is("minecraft:bypasses_invulnerability") {
            return true;
        }
        if !self.sulfur_full() {
            return false;
        }
        if self.sulfur_can_explode() {
            if src.is("minecraft:is_fire") {
                self.sulfur_prime(false, false, fx);
            } else if src.is("minecraft:is_explosion") {
                self.sulfur_prime(true, false, fx);
            }
        }
        if src.is("minecraft:sulfur_cube_with_block_immune_to") {
            if !src.is("minecraft:no_knockback") {
                let (xd, zd) = src
                    .source_pos
                    .map_or((0.0, 0.0), |p| (p.x - self.pos.x, p.z - self.pos.z));
                self.sulfur_knockback(src, xd, zd, amount, fx);
            }
            return true;
        }
        false
    }

    /// Knockback of a filled cube shaped by the hit angle, like SulfurCube knockback.
    pub(crate) fn sulfur_knockback(
        &mut self,
        src: &DamageSource,
        xd: f64,
        zd: f64,
        damage: f32,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let Some(a) = self.sulfur_archetype().cloned() else {
            return false;
        };
        if src.attacker.is_none() || !self.sulfur_full() {
            return false;
        }
        let half = self.cube_height() * 0.5;
        let center = self.pos + Vec3::new(0.0, half, 0.0);
        let (eye, look) = match self.sulfur().aim.take() {
            Some(v) => v,
            None => {
                let from = src.source_pos.unwrap_or(center) + Vec3::new(0.0, 1.62, 0.0);
                (from, (center - from).normalize())
            }
        };
        let attacker_feet = Vec3::new(eye.x, eye.y - 1.62, eye.z);
        let (oh, ov) = a.kb;
        // Horizontal angle scale.
        let to_target = (center - eye).normalize();
        let diff = (look.x * to_target.z - look.z * to_target.x)
            .atan2(look.x * to_target.x + look.z * to_target.z) as f32;
        let (nx, nz) = rotate2(xd as f32, zd as f32, diff * 1.6);
        // Vertical hit angle power transfer.
        let height = self.cube_height();
        let top = (center + Vec3::new(0.0, height * 0.5, 0.0) - eye).normalize();
        let bottom = (center - Vec3::new(0.0, height * 0.5, 0.0) - eye).normalize();
        let factor = clamped_map(look.y, top.y, bottom.y, -1.0, 1.0) as f32;
        let mut ratio = (factor * 0.5).abs();
        if factor < 0.0 {
            ratio = -ratio;
        }
        let (h, v) = (oh * (1.0 - ratio), ov * (1.0 + ratio));
        // Vertical position angle rotation.
        let d = self.pos - attacker_feet;
        let angle = (-d.y).atan2(d.horizontal_distance_sqr().sqrt()) as f32;
        let (mut rh, mut rv) = rotate2(h, v, -angle * 0.8);
        let hr = if oh > 0.0 { rh.abs() / oh } else { 0.0 };
        let vr = if ov > 0.0 { rv.abs() / ov } else { 0.0 };
        let max = hr.max(vr);
        if max > 1.0 {
            rh /= max;
            rv /= max;
        }
        let mult = damage.sqrt();
        let kr = a.knockback_resistance as f32;
        let mut h = rh * mult * (1.0 - kr);
        let v = (rv * mult * (1.0 - kr)).clamp(-128.0, 128.0);
        h = (h * 0.4).clamp(-128.0, 128.0);
        self.needs_sync = true;
        let dir = Vec3::new(nx as f64, 0.0, nz as f64).normalize() * h as f64;
        let cur = self.vel;
        self.vel = Vec3::new(cur.x - dir.x, cur.y + v as f64 * 1.2, cur.z - dir.z);
        self.sync_velocity = true;
        if !a.hit_sound.is_empty() {
            let p = self.cube_pitch();
            self.play_sound(&a.hit_sound, 1.0, p, fx);
        }
        true
    }

    /// One sulfur cube AI step, its cube goals when empty and nothing when full.
    pub(crate) fn sulfur_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.sulfur_full() {
            // A full cube keeps a square facing, like SulfurCubeLookControl.
            let close = wrap90(self.yaw);
            self.yaw -= close;
            self.head_yaw = self.yaw;
            let m = self.m();
            m.zza = 0.0;
            m.speed = 0.0;
            return;
        }
        self.sulfur_goals(level);
        self.sulfur_move(fx);
    }

    /// The parts of a sulfur cube tick that run without AI, body changes, fuse checks and pushes.
    pub(crate) fn sulfur_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.sulfur_body_check();
        if std::mem::take(&mut self.sulfur().absorbed) {
            let p = self.cube_pitch();
            self.play_sound("minecraft:entity.sulfur_cube.absorb", 1.0, p, fx);
        }
        {
            let s = self.sulfur();
            s.pickup_timer = (s.pickup_timer - 1).max(0);
            s.push_cooldown = (s.push_cooldown - 1).max(0);
        }
        // The world checks the redstone power under an armed cube, like primeWhenOnPoweredPosition.
        self.sulfur_prime(false, true, fx);
        self.sulfur_touch_players(level, fx);
    }

    // The cube goals, float, tempt, item search, random turns and hopping.
    fn sulfur_goals(&mut self, level: &impl Level) {
        let baby = self.m().x.age < 0;
        let in_liquid = self.in_water || self.in_lava;
        let mut look_done = false;
        // Tempt, a lure item in hand within eight blocks.
        let calm = self.sulfur().calm_down;
        if calm > 0 {
            self.sulfur().calm_down = calm - 1;
        } else {
            let lure = if baby {
                "minecraft:sulfur_cube_food"
            } else {
                "minecraft:sulfur_cube_swallowable"
            };
            let player = level
                .nearest_player(self.pos, TEMPT_RANGE)
                .filter(|p| level.holds(p.id, &|item| item_in_tag(lure, item)));
            match player {
                Some(p) => {
                    self.sulfur().tempted = true;
                    let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
                    if self.pos.distance_sqr(p.pos) < 1.0 {
                        self.sulfur().wanted = Some(0.0);
                    } else {
                        self.cube_face(eye);
                        let yaw = self.yaw;
                        let s = self.sulfur();
                        s.want_yaw = yaw;
                        s.aggressive = true;
                    }
                    look_done = true;
                }
                None => {
                    if self.sulfur().tempted {
                        let s = self.sulfur();
                        s.tempted = false;
                        s.calm_down = 100;
                        s.wanted = Some(0.0);
                    }
                }
            }
        }
        // Item search, swallowable items within eight blocks.
        if !look_done && !baby && self.sulfur().pickup_timer <= 0 {
            let mut items = Vec::new();
            level.items_near(&self.bbox().inflate(8.0, 8.0, 8.0), &mut items);
            let pos = self.pos;
            let best = items
                .iter()
                .filter(|(_, _, item)| item_in_tag("minecraft:sulfur_cube_swallowable", *item))
                .min_by(|a, b| a.1.distance_sqr(pos).total_cmp(&b.1.distance_sqr(pos)));
            if let Some((_, at, _)) = best {
                self.cube_face(*at);
                let yaw = self.yaw;
                let s = self.sulfur();
                s.want_yaw = yaw;
                s.aggressive = true;
                look_done = true;
            }
        }
        // The float, random direction and hopping goals wait while a plugin stops wandering.
        let wanders = super::goals::cube_wanders(self);
        // Random direction, while on the ground or in a fluid.
        if wanders && !look_done && (self.on_ground || in_liquid) {
            let left = self.sulfur().next_turn - 1;
            self.sulfur().next_turn = left;
            if left <= 0 {
                let next = 40 + self.rng.next_int(60);
                let chosen = self.rng.next_int(360) as f32;
                let s = self.sulfur();
                s.next_turn = next;
                s.chosen = chosen;
            }
            let s = self.sulfur();
            s.want_yaw = s.chosen;
            s.aggressive = false;
        }
        // Float in liquids, else keep on hopping.
        if !wanders {
            return;
        }
        if in_liquid {
            if self.rng.next_float() < 0.8 {
                self.m().jump_requested = true;
            }
            self.sulfur().wanted = Some(1.2);
        } else if self.vehicle.is_none() {
            self.sulfur().wanted = Some(1.0);
        }
    }

    // Turns the cube toward a point, like lookAt with ten degrees per tick.
    fn cube_face(&mut self, at: Vec3) {
        let d = at - self.pos;
        let yaw = (d.z.atan2(d.x) * 57.2957763671875) as f32 - 90.0;
        self.yaw = mth::rotate_if_necessary(self.yaw, yaw, 10.0);
    }

    // Vanilla CubeMobMoveControl tick.
    fn sulfur_move(&mut self, fx: &mut Vec<Effect>) {
        let want = self.sulfur().want_yaw;
        self.yaw = rotlerp(self.yaw, want, 90.0);
        self.head_yaw = self.yaw;
        self.body_yaw = self.yaw;
        let wanted = self.sulfur().wanted.take();
        let base = self.m().movement_speed();
        let Some(speed_mod) = wanted else {
            self.m().zza = 0.0;
            return;
        };
        let speed = (speed_mod * base) as f32;
        if !self.on_ground {
            let m = self.m();
            m.speed = speed;
            m.zza = speed;
            return;
        }
        let m = self.m();
        m.speed = speed;
        m.zza = speed;
        let delay = self.sulfur().jump_delay;
        self.sulfur().jump_delay = delay - 1;
        if delay <= 0 {
            let mut next = self.rng.next_int(20) + 10;
            if self.sulfur().aggressive {
                next /= 3;
            }
            self.sulfur().jump_delay = next;
            self.m().jump_requested = true;
            let tiny = self.mob().is_some_and(|m| m.x.size <= 1);
            let sound = if tiny {
                "minecraft:entity.sulfur_cube.small.jump"
            } else {
                "minecraft:entity.sulfur_cube.jump"
            };
            let volume = 0.4 * self.mob().map_or(1, |m| m.x.size) as f32;
            let p = self.cube_pitch();
            self.play_sound(sound, volume, p, fx);
        } else {
            let m = self.m();
            m.xxa = 0.0;
            m.zza = 0.0;
            m.speed = 0.0;
        }
    }

    // Players touching a filled cube push it and take its contact damage, like playerPush.
    fn sulfur_touch_players(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let mine = self.bbox();
        let mut near = Vec::new();
        level.entities_near(&mine.inflate(2.0, 2.0, 2.0), &mut near);
        let pkind = crate::entity::player_type();
        for n in near.iter().filter(|n| n.is_player && n.alive) {
            let pbox = Aabb::of_entity(n.pos, pkind.width, pkind.height).inflate(1.0, 0.5, 1.0);
            if !pbox.intersects(&mine) {
                continue;
            }
            let Some(a) = self.sulfur_archetype().cloned() else {
                continue;
            };
            if !self.sulfur_full() {
                continue;
            }
            let to = self.pos - n.pos;
            let top = self.pos.y + self.cube_height();
            let ptop = n.pos.y + pkind.height as f64;
            if to.horizontal_distance_sqr().sqrt() >= PUSH_DISTANCE
                || n.pos.y > top
                || ptop <= self.pos.y
            {
                continue;
            }
            let k = (1.0 - a.knockback_resistance).max(0.0);
            let dir = Vec3::new(to.x, 0.0, to.z).normalize() * k;
            let (moved, riding) = level.player_motion(n.id).unwrap_or((0.0, false));
            let scale = if riding { 0.16f32 } else { 0.3 };
            let speed = (moved * 2.0 * scale as f64).clamp(0.0, 0.5);
            let up = if self.on_ground {
                k * 0.30000001192092896
            } else {
                0.0
            };
            let push = Vec3::new(dir.x, up, dir.z) * speed;
            self.needs_sync = true;
            let thr = a.push_threshold as f64;
            if push.length_sqr() > thr * thr && self.sulfur().push_cooldown <= 0 {
                self.sulfur().push_cooldown = (a.push_cooldown * 20.0) as i32;
                if !a.push_sound.is_empty() {
                    let p = self.cube_pitch();
                    self.play_sound(&a.push_sound, 1.0, p, fx);
                }
            }
            self.vel = self.vel + push;
            for (amount, _, kind) in &a.contact {
                let src = DamageSource::mob_attack_of(kind, self.id, self.pos);
                fx.push(Effect::Hurt {
                    target: n.id,
                    src,
                    amount: *amount,
                });
            }
        }
    }

    /// Notes the eye and look of a player hitting a sulfur cube.
    pub fn sulfur_aim_from<Q>(&mut self, attacker: &Entity<Q>) {
        if self.kind.name != "minecraft:sulfur_cube" || self.mob().is_none() {
            return;
        }
        let eye = attacker.pos + Vec3::new(0.0, attacker.eye_height(), 0.0);
        let look = mth::view_vector(attacker.yaw, attacker.pitch);
        self.sulfur().aim = Some((eye, look));
    }

    // A filled buoyant cube bobs up in fluids, like SulfurCube travelInFluid.
    pub(crate) fn sulfur_float(&mut self) {
        let buoyant = self.sulfur_archetype().is_some_and(|a| a.buoyant);
        if !buoyant || !self.sulfur_full() {
            return;
        }
        let vibe = 0.2 * mth::sin((self.age as f32 * 0.4) as f64);
        let h = if self.in_water {
            self.water_height
        } else {
            self.lava_height
        };
        let threshold = self.cube_height() * 0.2;
        let immersion = h - threshold + vibe as f64;
        if immersion > 0.0 {
            self.vel.y += immersion.min(1.0) * 0.03999999910593033;
        }
    }

    /// Saved sulfur cube fields.
    pub(crate) fn save_sulfur(&self, tag: &mut magnetite_nbt::Compound) {
        if let Some(s) = self.sulfur_ref() {
            tag.insert(
                "pickup_timer".into(),
                magnetite_nbt::Tag::Int(s.pickup_timer),
            );
        }
    }

    /// Loads sulfur cube fields.
    pub(crate) fn load_sulfur(&mut self, tag: &magnetite_nbt::Compound) {
        let timer = tag
            .get("pickup_timer")
            .and_then(magnetite_nbt::Tag::as_i64)
            .unwrap_or(0) as i32;
        self.sulfur().pickup_timer = timer;
        self.sulfur_body_check();
    }
}

impl DamageSource {
    /// Damage of a type caused by a mob, for contact damage.
    pub fn mob_attack_of(kind: &str, attacker: i32, pos: Vec3) -> Self {
        Self {
            kind: DamageSource::kind_of(kind),
            attacker: Some(attacker),
            source_pos: Some(pos),
            by_player: false,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
        }
    }
}

fn rotate2(x: f32, y: f32, angle: f32) -> (f32, f32) {
    let (s, c) = (angle.sin(), angle.cos());
    (x * c - y * s, x * s + y * c)
}

fn clamped_map(v: f64, from0: f64, from1: f64, to0: f64, to1: f64) -> f64 {
    let t = if from1 == from0 {
        0.0
    } else {
        ((v - from0) / (from1 - from0)).clamp(0.0, 1.0)
    };
    to0 + t * (to1 - to0)
}

fn wrap90(a: f32) -> f32 {
    let mut r = a % 90.0;
    if r >= 45.0 {
        r -= 90.0;
    }
    if r < -45.0 {
        r += 90.0;
    }
    r
}

fn rotlerp(a: f32, b: f32, max: f32) -> f32 {
    let diff = mth::wrap_degrees(b - a).clamp(-max, max);
    let mut r = a + diff;
    if r < 0.0 {
        r += 360.0;
    } else if r > 360.0 {
        r -= 360.0;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tnt_is_explosive_and_dirt_is_regular() {
        let tnt = magnetite_data::registries::ITEM.id("tnt").unwrap() as i32;
        let a = archetype_of(&ItemStack::new(tnt, 1)).expect("tnt archetype");
        assert_eq!(a.explosion, Some((120, 3.0, false)));
        assert!((a.bounciness - 0.5).abs() < 1.0e-6);
        let dirt = magnetite_data::registries::ITEM.id("dirt").unwrap() as i32;
        let r = archetype_of(&ItemStack::new(dirt, 1)).expect("dirt archetype");
        assert!(r.explosion.is_none());
        assert!((r.friction - 0.3).abs() < 1.0e-4, "friction {}", r.friction);
        assert!((r.knockback_resistance + 1.0).abs() < 1.0e-6);
        assert!(swallowable(&ItemStack::new(tnt, 1)));
    }
}
