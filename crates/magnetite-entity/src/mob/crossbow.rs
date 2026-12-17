// How pillagers and piglins load and fire a crossbow.

use super::equip::{MAINHAND, OFFHAND};
use super::goals::{halt, line_of_sight, live_target};
use super::nav;
use crate::entity::{Effect, Entity, Level, NearPlayer};
use crate::entity_events::reason;
use crate::fresh::Fresh;
use crate::item_info::{self, enchantment_level, item_name};
use crate::item_nbt::put_component;
use crate::math::{Rng, Vec3};
use crate::plugin_hooks::{self as hooks, ids};
use crate::projectile_hooks::{Named, Shot, shoot_bow, shoot_bow_listening};
use crate::thing::{Pickup, aim_shot, shoot_arrow};
use magnetite_data::entity_data::{piglin, pillager};
use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM};
use magnetite_protocol::types::{ComponentValue, ItemStack, ItemStackTemplate, MetaValue};

/// Ticks to load a crossbow without enchantments.
const LOAD_TICKS: i32 = 25;
/// Ticks each level of quick charge saves.
const QUICKER: i32 = 5;
/// How far a crossbow shoots.
const RANGE: f64 = 8.0;
/// A piglin stops this much earlier.
const PIGLIN_STOP: f64 = 7.0;
/// A piglin backs up from a target this close.
const TOO_CLOSE: f64 = 5.0;
/// Speed of a piglin that backs up.
const BACK_UP: f64 = 0.75;
/// Ticks a target has to be in sight.
const SEEN: i32 = 5;
/// Power of a shot.
const POWER: f32 = 1.6;
/// Degrees between the arrows of a multishot.
const SPREAD: f64 = 10.0;
/// Event of a mob whose main hand item broke.
const BROKE: i8 = 47;

/// What the crossbow does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Load {
    Empty,
    Charging { ticks: i32 },
    Loaded { wait: i32 },
    Ready,
}

/// Loads the crossbow and shoots at the target.
#[derive(Debug)]
pub(crate) struct CrossbowAttack {
    load: Load,
    // Ticks the target was in or out of sight.
    seen: i32,
    // Ticks until it looks for a new way.
    repath: i32,
}

impl CrossbowAttack {
    pub(crate) fn new() -> Self {
        Self {
            load: Load::Empty,
            seen: 0,
            repath: 0,
        }
    }

    /// True while there is a target and a crossbow.
    pub(crate) fn can_use<P>(&self, e: &mut Entity<P>, level: &impl Level) -> bool {
        e.holds_crossbow() && live_target(e, level).is_some()
    }

    /// Lowers the crossbow.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        if e.m().x.name != "piglin" {
            e.set_aggressive(false);
            e.set_target(level, None, reason::FORGOT_TARGET);
        }
        self.seen = 0;
        self.load = Load::Empty;
        if e.using_item() {
            e.stop_using(fx);
            e.show_charging(false);
            let mut bow = e.equipment(MAINHAND);
            if !charged(&bow).is_empty() {
                set_charged(&mut bow, Vec::new());
                e.set_equipment(MAINHAND, bow);
            }
        }
    }

    /// One tick of loading, waiting or shooting.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(t) = live_target(e, level) else {
            return;
        };
        let sees = line_of_sight(e, level, &t);
        if sees != (self.seen > 0) {
            self.seen = 0;
        }
        self.seen += if sees { 1 } else { -1 };
        let waits = if e.m().x.name == "piglin" {
            self.piglin_steps(e, level, &t, sees)
        } else {
            self.pillager_steps(e, level, &t)
        };
        let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
        e.m().look.set_look_at(eye);
        match &mut self.load {
            Load::Empty => {
                if waits {
                    e.start_using(fx);
                    e.show_charging(true);
                    self.load = Load::Charging { ticks: 0 };
                }
            }
            Load::Charging { .. } if !e.using_item() => self.load = Load::Empty,
            Load::Charging { ticks } => {
                *ticks += 1;
                let bow = e.equipment(MAINHAND);
                let full = load_ticks(&bow);
                e.charging_sound(&bow, *ticks - 1, full, fx);
                if *ticks >= full {
                    e.load_crossbow(bow, fx);
                    e.stop_using(fx);
                    e.show_charging(false);
                    let wait = 20 + e.rng.next_int(20);
                    self.load = Load::Loaded { wait };
                }
            }
            Load::Loaded { wait } => {
                *wait -= 1;
                if *wait <= 0 {
                    self.load = Load::Ready;
                }
            }
            Load::Ready => {
                if sees {
                    e.shoot_crossbow_at(&t, level, fx);
                    self.load = Load::Empty;
                }
            }
        }
    }

    // A pillager walks up to its target. True when it stands.
    fn pillager_steps<P>(&mut self, e: &mut Entity<P>, level: &impl Level, t: &NearPlayer) -> bool {
        let far = t.pos.distance_sqr(e.pos) > RANGE * RANGE || self.seen < SEEN;
        if !far || matches!(self.load, Load::Loaded { .. }) {
            self.repath = 0;
            halt(e);
            return true;
        }
        self.repath -= 1;
        if self.repath <= 0 {
            let speed = if self.load == Load::Empty { 1.0 } else { 0.5 };
            nav::chase(e, level, t, speed);
            self.repath = 20 + e.rng.next_int(21);
        }
        false
    }

    // A piglin keeps some distance. True when it may shoot.
    fn piglin_steps<P>(
        &mut self,
        e: &mut Entity<P>,
        level: &impl Level,
        t: &NearPlayer,
        sees: bool,
    ) -> bool {
        let far = t.pos.distance_sqr(e.pos);
        self.repath -= 1;
        if far >= PIGLIN_STOP * PIGLIN_STOP || !sees {
            if self.repath <= 0 || e.m().nav.is_done() {
                nav::chase(e, level, t, 1.0);
                self.repath = 10;
            }
        } else if far < TOO_CLOSE * TOO_CLOSE {
            let away = Vec3::new(e.pos.x - t.pos.x, 0.0, e.pos.z - t.pos.z).normalize();
            let back = e.pos + away * 2.0;
            nav::move_to(e, level, back, BACK_UP);
        } else {
            halt(e);
        }
        sees && far < RANGE * RANGE
    }
}

/// Ticks to load a crossbow.
pub fn load_ticks(bow: &ItemStack) -> i32 {
    (LOAD_TICKS - QUICKER * enchantment_level(bow, "quick_charge")).max(0)
}

/// What a crossbow is loaded with.
pub fn charged(bow: &ItemStack) -> Vec<ItemStack> {
    let Some(ComponentValue::TemplateList(l)) = item_info::patched(bow, "charged_projectiles")
    else {
        return Vec::new();
    };
    l.iter()
        .map(|t| ItemStack {
            count: t.count,
            item: t.item,
            components: t.components.clone(),
        })
        .collect()
}

/// Loads a crossbow with these items.
pub fn set_charged(bow: &mut ItemStack, with: Vec<ItemStack>) {
    let Some(kind) = DATA_COMPONENT_TYPE.id("charged_projectiles") else {
        return;
    };
    let list = with
        .into_iter()
        .map(|s| ItemStackTemplate {
            item: s.item,
            count: s.count,
            components: s.components,
        })
        .collect();
    put_component(bow, kind as i32, ComponentValue::TemplateList(list));
}

/// The items a weapon draws from one piece of ammo.
pub fn drawn(bow: &ItemStack, ammo: &ItemStack, spent: bool) -> Vec<ItemStack> {
    let one = ItemStack {
        count: 1,
        ..ammo.clone()
    };
    let mut copy = one.clone();
    if let Some(kind) = DATA_COMPONENT_TYPE.id("intangible_projectile") {
        put_component(&mut copy, kind as i32, ComponentValue::Unit);
    }
    let more = 2 * enchantment_level(bow, "multishot").max(0) as usize;
    let mut out = vec![copy; more + 1];
    if spent {
        out[0] = one;
    }
    out
}

/// Who may pick up an arrow made from this item.
pub fn pickup_of(ammo: &ItemStack, usual: Pickup) -> Pickup {
    match item_info::patched(ammo, "intangible_projectile") {
        Some(_) => Pickup::CreativeOnly,
        None => usual,
    }
}

/// The pitch of one shot of a volley.
pub fn shot_pitch(rng: &mut Rng, index: usize) -> f32 {
    if index == 0 {
        return 1.0;
    }
    let more = if index.is_multiple_of(2) { 0.43 } else { 0.63 };
    1.0 / (rng.next_float() * 0.5 + 1.8) + more
}

/// The sound a string makes after it was pulled for some ticks.
pub fn creak(bow: &ItemStack, held: i32, full: i32) -> Option<String> {
    let passes = |part: f32| {
        let at = |t: i32| t as f32 / full.max(1) as f32 >= part;
        at(held) && (held == 0 || !at(held - 1))
    };
    let quick = enchantment_level(bow, "quick_charge").min(3);
    let name = match quick {
        n if n > 0 && passes(0.2) => format!("quick_charge_{n}"),
        0 if passes(0.2) => "loading_start".to_owned(),
        0 if passes(0.5) => "loading_middle".to_owned(),
        _ => return None,
    };
    Some(format!("minecraft:item.crossbow.{name}"))
}

/// Degrees a weapon spreads a volley to each side.
pub fn spread(bow: &ItemStack) -> f64 {
    SPREAD * f64::from(enchantment_level(bow, "multishot"))
}

/// The angle of one of several projectiles.
pub fn angle(index: usize, count: usize, spread: f64) -> f64 {
    if count < 2 {
        return 0.0;
    }
    let step = 2.0 * spread / (count - 1) as f64;
    let first = ((count - 1) % 2) as f64 * step / 2.0;
    let side = if index.is_multiple_of(2) { 1.0 } else { -1.0 };
    first + side * index.div_ceil(2) as f64 * step
}

// Turns a direction sideways around its own up axis.
fn turned(dir: Vec3, degrees: f64) -> Vec3 {
    let d = dir.normalize();
    let mut right = Vec3::new(-d.z, 0.0, d.x);
    if right.length_sqr() <= 1.0e-7 {
        right = Vec3::new(1.0, 0.0, 0.0);
    }
    let right = right.normalize();
    let (sin, cos) = degrees.to_radians().sin_cos();
    d * cos - right * sin
}

impl<P> Entity<P> {
    /// True for a mob with a crossbow in its main hand.
    pub(crate) fn holds_crossbow(&self) -> bool {
        self.mob().is_some_and(|m| {
            let held = &m.x.equip.slots[MAINHAND];
            !held.is_empty() && item_name(held.item) == "crossbow"
        })
    }

    // Shows that the mob pulls the string.
    fn show_charging(&mut self, on: bool) {
        let slot = match self.m().x.name {
            "piglin" => piglin::DATA_IS_CHARGING_CROSSBOW,
            "pillager" => pillager::IS_CHARGING_CROSSBOW,
            _ => return,
        };
        self.meta.set(slot.index, MetaValue::Boolean(on));
    }

    // The creaks of a string that is pulled.
    fn charging_sound(&mut self, bow: &ItemStack, held: i32, full: i32, fx: &mut Vec<Effect>) {
        if let Some(sound) = creak(bow, held, full) {
            self.crossbow_sound(&sound, crate::sound::PLAYERS, (0.5, 1.0), fx);
        }
    }

    fn crossbow_sound(
        &mut self,
        name: &str,
        source: i32,
        (volume, pitch): (f32, f32),
        fx: &mut Vec<Effect>,
    ) {
        let seed = self.rng.next_long();
        let pos = self.pos;
        if let Some(packet) = crate::sound::sound_packet(name, source, pos, volume, pitch, seed) {
            fx.push(Effect::Sound { pos, packet });
        }
    }

    // Arrows or a rocket for a crossbow and whether they come from the offhand.
    fn crossbow_ammo(&self) -> (ItemStack, bool) {
        let held = self.equipment(OFFHAND);
        let fits = ["arrow", "tipped_arrow", "spectral_arrow", "firework_rocket"];
        if !held.is_empty() && fits.contains(&item_name(held.item)) {
            return (held, true);
        }
        let arrow = ITEM.id("arrow");
        let arrow = arrow.map_or_else(ItemStack::empty, |a| ItemStack::new(a as i32, 1));
        (arrow, false)
    }

    // Puts ammo into a crossbow when plugins agree.
    fn load_crossbow(&mut self, mut bow: ItemStack, fx: &mut Vec<Effect>) {
        if bow.is_empty() || !charged(&bow).is_empty() {
            return;
        }
        let (id, kind, pos) = (self.id, self.kind.name, self.pos.to_array());
        let mut uses = true;
        if let Some(mut a) = hooks::fire(ids::LOAD_CROSSBOW, |p| {
            p.entity(id, kind, pos).item(&bow).int(0);
        }) {
            if a.cancelled() {
                return;
            }
            uses = a.int() != Some(0);
        }
        let (mut ammo, held) = self.crossbow_ammo();
        if ammo.is_empty() {
            return;
        }
        let loads = drawn(&bow, &ammo, uses);
        if held && uses {
            ammo.count -= 1;
            let left = if ammo.count > 0 {
                ammo
            } else {
                ItemStack::empty()
            };
            self.leave_equipment(OFFHAND, left);
        }
        set_charged(&mut bow, loads);
        self.set_equipment(MAINHAND, bow);
        let pitch = 1.0 / (self.rng.next_float() * 0.5 + 1.0) + 0.2;
        let source = magnetite_data::entity_facts::of(self.kind.id).source;
        self.crossbow_sound(
            "minecraft:item.crossbow.loading_end",
            source,
            (1.0, pitch),
            fx,
        );
    }

    // One projectile of a loaded crossbow on its way to a target.
    fn crossbow_projectile(
        &mut self,
        bow: &ItemStack,
        ammo: &ItemStack,
        (at, turn): (Vec3, f64),
        level: &impl Level,
    ) -> Fresh {
        let rocket = item_name(ammo.item) == "firework_rocket";
        let eye = self.eye_height() - if rocket { 0.15 } else { 0.1 };
        let pos = self.pos + Vec3::new(0.0, eye, 0.0);
        let (dx, dz) = (at.x - self.pos.x, at.z - self.pos.z);
        let far = (dx * dx + dz * dz).sqrt();
        let dir = turned(Vec3::new(dx, at.y - pos.y + far * 0.2, dz), turn);
        let blur = (14 - 4 * i32::from(level.difficulty())) as f32;
        let rng = crate::entity::entity_rng();
        let owner = Some(self.id);
        if rocket {
            let mut e = crate::firework::new_firework(
                0,
                ammo.clone(),
                pos,
                owner,
                false,
                None,
                Some((dir, POWER)),
                rng,
            );
            aim_shot(&mut e, dir, POWER, blur);
            return e;
        }
        let name = match item_name(ammo.item) {
            "spectral_arrow" => "minecraft:spectral_arrow",
            _ => "minecraft:arrow",
        };
        let mut e = shoot_arrow(
            0,
            name,
            pos,
            dir,
            POWER,
            blur,
            owner,
            false,
            pickup_of(ammo, Pickup::No),
            false,
            rng,
        );
        if let Some(thing) = e.thing_mut() {
            thing.fire_from(bow);
            thing.shot_as(ammo);
        }
        e.show_flame();
        e
    }

    /// Shoots everything a crossbow is loaded with at a target.
    pub(crate) fn shoot_crossbow_at(
        &mut self,
        t: &NearPlayer,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        if self.m().x.name == "pillager" {
            self.m().no_action_time = 0;
        }
        let mut bow = self.equipment(MAINHAND);
        let loads = charged(&bow);
        if loads.is_empty() {
            return;
        }
        set_charged(&mut bow, Vec::new());
        let tall = level.entity(t.id).map_or(1.8, |n| f64::from(n.size.height));
        let at = Vec3::new(t.pos.x, t.pos.y + tall / 3.0, t.pos.z);
        let source = magnetite_data::entity_facts::of(self.kind.id).source;
        let count = loads.len();
        let wide = spread(&bow);
        for (i, ammo) in loads.iter().enumerate() {
            let shot = self.crossbow_projectile(&bow, ammo, (at, angle(i, count, wide)), level);
            let pitch = shot_pitch(&mut self.rng, i);
            self.crossbow_sound("minecraft:item.crossbow.shoot", source, (1.0, pitch), fx);
            let flying = if shoot_bow_listening() {
                let asked = Shot {
                    shooter: Named::of(self),
                    bow: &bow,
                    ammo,
                    hand: 0,
                    force: 1.0,
                    consume: true,
                };
                // A cancelled shot ends the whole volley.
                match shoot_bow(&asked, shot) {
                    Some(loosed) => loosed.projectile,
                    None => break,
                }
            } else {
                Some(shot)
            };
            if let Some(shot) = flying {
                fx.push(Effect::Spawn(Box::new(shot)));
            }
            let wear = if item_name(ammo.item) == "firework_rocket" {
                3
            } else {
                1
            };
            let rng = &mut self.rng;
            if item_info::hurt_and_break(&mut bow, wear, &mut |n| rng.next_int(n)) {
                self.broadcast_event(BROKE, fx);
                bow = ItemStack::empty();
                break;
            }
        }
        self.set_equipment(MAINHAND, bow);
    }
}

#[cfg(test)]
#[path = "crossbow_tests.rs"]
mod tests;
