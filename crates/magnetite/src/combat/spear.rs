// Spears.

use super::attack::{self, Arena};
use super::weapon;
use crate::deeds::Tired;
use crate::game::{Game, GameEntity};
use magnetite_entity::enchant_fx::{self, EnchantContext};
use magnetite_entity::{
    Aabb, BlockView, Effect, Rng, Vec3, VehicleOp, clip_blocks, clip_box, item_info, mth,
};
use magnetite_protocol::packets::play::SwingAnimation;
use magnetite_protocol::types::{ComponentValue, ItemStack};
use serde_json::Value;

/// Reach of a weapon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reach {
    min: f32,
    max: f32,
    min_creative: f32,
    max_creative: f32,
    margin: f32,
    mob_factor: f32,
}

/// Reach of a held item.
pub(crate) fn reach(e: &GameEntity, item: &ItemStack) -> Reach {
    if let Some(ComponentValue::AttackRange(r)) = item_info::patched(item, "attack_range") {
        return Reach {
            min: r.min_reach,
            max: r.max_reach,
            min_creative: r.min_creative_reach,
            max_creative: r.max_creative_reach,
            margin: r.hitbox_margin,
            mob_factor: r.mob_factor,
        };
    }
    if let Some(v) = item_info::default_component(item, "attack_range").filter(|_| !item.is_empty())
    {
        let f = |k: &str, d: f64| v.get(k).and_then(Value::as_f64).unwrap_or(d) as f32;
        return Reach {
            min: f("min_reach", 0.0),
            max: f("max_reach", 3.0),
            min_creative: f("min_creative_reach", 0.0),
            max_creative: f("max_creative_reach", 5.0),
            margin: f("hitbox_margin", 0.3),
            mob_factor: f("mob_factor", 1.0),
        };
    }
    let range = e
        .player()
        .map_or(3.0, |p| p.survival.attrs.value("entity_interaction_range")) as f32;
    Reach {
        min: 0.0,
        max: range,
        min_creative: 0.0,
        max_creative: range,
        margin: 0.0,
        mob_factor: 1.0,
    }
}

impl Reach {
    fn range(&self, e: &GameEntity) -> (f32, f32) {
        match e.player() {
            Some(p) if p.creative => (self.min_creative, self.max_creative),
            Some(_) => (self.min, self.max),
            None => (self.min * self.mob_factor, self.max * self.mob_factor),
        }
    }
}

// The blocks of an arena as a sized view for the clip helpers.
struct Blocks<'a>(&'a dyn BlockView);

impl BlockView for Blocks<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block(x, y, z)
    }
}

fn contains(b: &Aabb, p: Vec3) -> bool {
    p.x >= b.min.x
        && p.x < b.max.x
        && p.y >= b.min.y
        && p.y < b.max.y
        && p.z >= b.min.z
        && p.z < b.max.z
}

// The bottom vehicle of a stack of riders.
pub(super) fn root_vehicle(a: &Arena<'_>, e: &GameEntity, busy: i32) -> i32 {
    let mut root = e.id;
    let mut up = e.vehicle;
    for _ in 0..8 {
        let Some(v) = up.filter(|&v| v != busy && (a.ours)(v)) else {
            break;
        };
        root = v;
        // Safe because the vehicle is another entity of this arena.
        up = unsafe { a.entities.get_shared(v) }.and_then(|v| v.vehicle);
    }
    root
}

// True for entities a spear may hit.
fn can_hit(a: &Arena<'_>, jabber: &GameEntity, target: &GameEntity) -> bool {
    if target.removed || !target.is_alive() || crate::survival::is_spectator(target) {
        return false;
    }
    if target.kind.name == "minecraft:interaction" {
        return true;
    }
    let pickable = attack::is_living(target) || target.ext().is_some();
    pickable
        && super::allies::can_harm(a, jabber, target)
        && root_vehicle(a, jabber, jabber.id) != root_vehicle(a, target, jabber.id)
}

// How far an entity moved over the last tick.
fn known_movement(e: &GameEntity) -> Vec3 {
    e.player()
        .map_or(e.pos - e.old_pos, |p| p.survival.melee.known_movement)
}

// The movement a charge counts for an entity.
fn motion(a: &Arena<'_>, e: &GameEntity, busy: i32) -> Vec3 {
    let root = if e.is_player() {
        e.id
    } else {
        root_vehicle(a, e, busy)
    };
    if root == e.id {
        return known_movement(e);
    }
    // Safe because the vehicle is another entity of this arena.
    unsafe { a.entities.get_shared(root) }.map_or(e.vel, known_movement)
}

/// True for entities no weapon throws off their mount.
pub(super) fn sits_fast(e: &GameEntity) -> bool {
    magnetite_block::items::stack::in_tag(
        "minecraft:entity_type",
        "minecraft:cannot_be_dismounted_by_item_usage",
        e.kind.id as i32,
    )
}

/// Entities along the look of an attacker within its weapon reach.
pub(crate) fn hits_along(a: &Arena<'_>, e: &GameEntity, r: &Reach) -> Vec<i32> {
    let look = mth::view_vector(e.head_yaw, e.pitch);
    let eye = e.pos + Vec3::new(0.0, e.eye_height(), 0.0);
    let (min, max) = r.range(e);
    let from = eye + look * f64::from(min);
    let ahead = (known_movement(e).x * look.x
        + known_movement(e).y * look.y
        + known_movement(e).z * look.z)
        .max(0.0);
    let mut to = eye + look * (f64::from(max) + ahead);
    if let Some(t) = clip_blocks(&Blocks(a.blocks), eye, to) {
        to = eye + (to - eye) * t;
        if eye.distance_sqr(to) < eye.distance_sqr(from) {
            return Vec::new();
        }
    }
    let m = f64::from(r.margin) / 2.0;
    let search = Aabb::new(from - Vec3::new(m, m, m), from + Vec3::new(m, m, m))
        .expand_towards(to - from)
        .inflate(1.0, 1.0, 1.0);
    let margin = f64::from(r.margin);
    let meets = |b: &Aabb| b.intersects(&search) && crosses(a, (from, to), b, margin);
    let mut out = Vec::new();
    let mut parts = Vec::new();
    a.dragons.touching(e.dim, &search, &mut parts);
    for n in parts {
        let (whole, _) = a.dragons.owner(n.id);
        // Safe because only the attacker is borrowed mutably and this is another entity.
        let dragon = unsafe { a.entities.get_shared(whole) }.filter(|_| (a.ours)(whole));
        if dragon.is_some_and(|d| can_hit(a, e, d)) && meets(&n.bbox()) {
            out.push(n.id);
        }
    }
    for id in (a.near)(&search) {
        if id == e.id || !(a.ours)(id) {
            continue;
        }
        // Safe because only the attacker is borrowed mutably and this is another entity.
        let Some(t) = (unsafe { a.entities.get_shared(id) }) else {
            continue;
        };
        if !t.is_dragon() && can_hit(a, e, t) && meets(&t.bbox()) {
            out.push(id);
        }
    }
    out
}

// True when a stab along a line meets a box or passes close to it.
fn crosses(a: &Arena<'_>, (from, to): (Vec3, Vec3), b: &Aabb, margin: f64) -> bool {
    if contains(b, from) || clip_box(from, to, b).is_some() {
        return true;
    }
    if margin <= 0.0 {
        return false;
    }
    let wide = b.inflate(margin, margin, margin);
    let Some(t0) = clip_box(from, to, &wide) else {
        return false;
    };
    let outside = from + (to - from) * t0;
    let center = Vec3::new(
        (b.min.x + b.max.x) / 2.0,
        (b.min.y + b.max.y) / 2.0,
        (b.min.z + b.max.z) / 2.0,
    );
    let toward = match clip_blocks(&Blocks(a.blocks), outside, center) {
        Some(t) => outside + (center - outside) * t,
        None => center,
    };
    clip_box(outside, toward, b).is_some()
}

/// What a stab may do to its target.
#[derive(Clone, Copy)]
pub(crate) struct Stab {
    /// Damage before the strength scale and enchantments.
    pub damage: f32,
    /// It deals damage.
    pub damages: bool,
    /// It knocks back.
    pub knocks: bool,
    /// It throws the target off its mount.
    pub dismounts: bool,
    /// Slot of the weapon.
    pub slot: &'static str,
}

/// One stab of a held weapon on an entity.
pub(crate) fn stab_attack(
    a: &Arena<'_>,
    p: &mut GameEntity,
    target: i32,
    s: Stab,
    fx: &mut Vec<Effect>,
) -> bool {
    let (whole, part) = a.dragons.owner(target);
    if whole == p.id || !(a.ours)(whole) {
        return false;
    }
    // Safe because the target is ours and is not the attacker.
    let Some(victim) = (unsafe { a.entities.get_unchecked(whole) }) else {
        return false;
    };
    if victim.kind.name == "minecraft:interaction" {
        let time = a.tick as i64;
        crate::relations::note_interaction(victim, "attack", p.uuid, time);
        return false;
    }
    let done = stab_victim(a, p, (victim, part), s, fx);
    if let Some(pubs) = a.entities.published(whole) {
        pubs.publish(&victim.pub_state());
    }
    done
}

// The stab on a borrowed victim.
fn stab_victim(
    a: &Arena<'_>,
    p: &mut GameEntity,
    (victim, part): (&mut GameEntity, Option<u8>),
    s: Stab,
    fx: &mut Vec<Effect>,
) -> bool {
    let target = part.map_or(victim.id, |k| victim.id + 1 + i32::from(k));
    let weapon = match weapon::player_index(p, s.slot) {
        Some(i) => p
            .player()
            .map(|sim| sim.inventory.slots[i].clone())
            .unwrap_or_default(),
        None => super::main_hand(p),
    };
    // Enchanted damage and knockback read the main hand.
    let main = super::main_hand(p);
    let mut rng = Rng::new(victim.rng.next_long() as u64);
    let mut src = weapon::damage_source(&weapon, p);
    src.note.part = part;
    let me = super::loot_of(p);
    let them = super::loot_of(victim);
    let melee = super::melee_attack(&src, &me);
    let ctx = EnchantContext {
        this: Some(&them),
        attack: Some(&melee),
        origin: Some(victim.pos.to_array()),
        ..Default::default()
    };
    let mut magic = enchant_fx::modify_value("damage", &main, ctx, s.damage, &mut rng) - s.damage;
    let mut base = s.damage;
    let hand = if s.slot == "offhand" { 1 } else { 0 };
    let charging = p.player().and_then(|sim| sim.actions.using_hand()) == Some(hand);
    if !charging {
        let strength = super::strength(p, 0.5);
        magic *= strength;
        base *= 0.2 + strength * strength * 0.8;
    }
    if s.knocks && crate::wind::player_hit(p, victim, false, fx) {
        return true;
    }
    let total = if s.damages { base + magic } else { 0.0 };
    let old_health = attack::health_of(victim);
    let old_vel = victim.vel;
    let living = part.is_none() && attack::is_living(victim);
    let hurt = s.damages
        && super::allies::can_harm(a, p, victim)
        && attack::hurt_victim((a.entities, a.tick), (p, &me), victim, src, total, fx).0;
    if s.knocks {
        let kb = attack::attribute(p, "attack_knockback") as f32;
        let kb = enchant_fx::modify_value("knockback", &main, ctx, kb, &mut rng) / 2.0;
        for power in [0.4, kb] {
            if part.is_none() {
                attack::extra_knockback(p, victim, power, living);
            } else if power > 0.0 {
                attack::slow_down(p);
            }
            if victim.is_player() {
                victim.vel = old_vel;
            }
        }
    }
    let mut dismounted = false;
    if s.dismounts && victim.vehicle.is_some() && !sits_fast(victim) {
        dismounted = true;
        fx.push(Effect::Vehicle(VehicleOp::Dismount { passenger: target }));
    }
    if !hurt && !s.knocks && !dismounted {
        return false;
    }
    if magic > 0.0 {
        attack::sparks(p, target, 2, fx);
    }
    super::note_victim(p, living.then_some(target), a.tick);
    let held = (&weapon, s.slot, hurt, false);
    attack::item_attack(a, p, victim, held, (&them, &melee), &mut rng, fx);
    if part.is_none() {
        attack::hearts(p, victim, &src, old_health, fx);
    }
    crate::survival::add_exhaustion(p, 0.1, Tired::Attack);
    true
}

fn sound_of(item: &ItemStack, component: &str, key: &str) -> Option<String> {
    let v = item_info::default_component(item, component)?;
    let s = v.get(key)?;
    s.as_str()
        .or_else(|| s.get("sound_id").and_then(Value::as_str))
        .map(str::to_owned)
}

// A sound at the player.
fn sound(p: &GameEntity, name: &str, others_only: bool, fx: &mut Vec<Effect>) {
    let seed = p.age as i64;
    let at = p.pos;
    if let Some(packet) =
        magnetite_entity::sound_packet(name, magnetite_entity::PLAYERS, at, 1.0, 1.0, seed)
    {
        fx.push(if others_only {
            Effect::Tracking { id: p.id, packet }
        } else {
            Effect::Sound { pos: at, packet }
        });
    }
}

/// The stab of a piercing weapon in the main hand.
pub(crate) fn stab(a: &Arena<'_>, p: &mut GameEntity, fx: &mut Vec<Effect>) {
    if crate::survival::is_spectator(p) || crate::survival::is_dead(p) {
        return;
    }
    let held = super::main_hand(p);
    if super::too_weak(p, &held, 5) || !weapon::pierces(&held) {
        return;
    }
    let (knocks, dismounts) = match item_info::patched(&held, "piercing_weapon") {
        Some(ComponentValue::PiercingWeapon(w)) => (w.deals_knockback, w.dismounts),
        _ => {
            let v = item_info::default_component(&held, "piercing_weapon");
            let b = |k: &str, d: bool| {
                v.and_then(|v| v.get(k))
                    .and_then(Value::as_bool)
                    .unwrap_or(d)
            };
            (b("deals_knockback", true), b("dismounts", false))
        }
    };
    let damage = crate::survival::attack_damage(p);
    let r = reach(p, &held);
    let s = Stab {
        damage,
        damages: true,
        knocks,
        dismounts,
        slot: "mainhand",
    };
    let mut hit = false;
    for id in hits_along(a, p, &r) {
        hit |= stab_attack(a, p, id, s, fx);
    }
    super::reset_strength(p);
    attack::post_piercing(
        p,
        &held,
        &super::loot_of(p),
        &mut Rng::new(p.age as u64),
        fx,
    );
    if hit && let Some(name) = sound_of(&held, "piercing_weapon", "hit_sound") {
        sound(p, &name, false, fx);
    }
    if let Some(name) = sound_of(&held, "piercing_weapon", "sound") {
        sound(p, &name, true, fx);
    }
    swing(p, &held, fx);
}

// The swing animation of the held item for players watching.
fn swing(p: &mut GameEntity, held: &ItemStack, fx: &mut Vec<Effect>) {
    let anim = item_info::default_component(held, "attack_animation");
    let kind = match anim.and_then(|v| v.get("type")).and_then(Value::as_str) {
        Some("stab") => 2,
        Some("none") => 0,
        _ => 1,
    };
    let duration = anim
        .and_then(|v| v.get("duration"))
        .and_then(Value::as_i64)
        .unwrap_or(6) as i32;
    fx.push(Effect::Tracking {
        id: p.id,
        packet: crate::survival::encode(&SwingAnimation {
            id: p.id,
            hand: 0,
            kind,
            duration,
        }),
    });
    super::reset_strength(p);
}

/// A kinetic weapon condition.
pub(super) fn condition_holds(
    c: Option<(i32, f32, f32)>,
    used: i32,
    speed: f64,
    relative: f64,
    factor: f64,
) -> bool {
    c.is_some_and(|(max, min_speed, min_rel)| {
        used <= max
            && speed >= f64::from(min_speed) * factor
            && relative >= f64::from(min_rel) * factor
    })
}

/// Forgets the entities a charge hit and plays the use sound for others when a weapon starts.
pub(crate) fn start_charge(p: &mut GameEntity, item: &ItemStack, fx: &mut Vec<Effect>) {
    if let Some(st) = crate::survival::state(p) {
        st.melee.stabbed.clear();
    }
    if let Some(name) = sound_of(item, "kinetic_weapon", "sound") {
        sound(p, &name, true, fx);
    }
}

/// One tick of a charging kinetic weapon.
pub(crate) fn charge_tick(
    a: &Arena<'_>,
    p: &mut GameEntity,
    held: &ItemStack,
    hand: u8,
    used: i32,
    fx: &mut Vec<Effect>,
) {
    let Some(k) = item_info::kinetic_weapon(held) else {
        return;
    };
    if used < k.delay {
        return;
    }
    let used = used - k.delay;
    let look = mth::view_vector(p.yaw, p.pitch);
    let dot = |v: Vec3| v.x * look.x + v.y * look.y + v.z * look.z;
    let speed = dot(known_movement(p) * 20.0);
    let base = p
        .player()
        .map_or(1.0, |s| s.survival.attrs.base("attack_damage")) as f32;
    let slot = if hand == 1 { "offhand" } else { "mainhand" };
    let mut affected = false;
    let now = a.tick;
    for id in hits_along(a, p, &reach(p, held)) {
        // A charge counts a dragon as one.
        let (id, _) = a.dragons.owner(id);
        let recent = crate::survival::state(p).is_some_and(|st| {
            st.melee
                .stabbed
                .iter()
                .any(|&(e, t, _)| e == id && now.saturating_sub(t) < k.cooldown.max(0) as u64)
        });
        if recent {
            continue;
        }
        // Safe because the entity is another one and only read here.
        let Some(t) = (unsafe { a.entities.get_shared(id) }) else {
            continue;
        };
        let living = attack::is_living(t);
        if let Some(st) = crate::survival::state(p) {
            st.melee.stabbed.retain(|&(e, _, _)| e != id);
            st.melee.stabbed.push((id, now, living));
        }
        let theirs = motion(a, t, p.id);
        let relative = (speed - dot(theirs * 20.0)).max(0.0);
        let dismount = condition_holds(k.dismount, used, speed, relative, 1.0);
        let knock = condition_holds(k.knockback, used, speed, relative, 1.0);
        let damage = condition_holds(k.damage, used, speed, relative, 1.0);
        if dismount || knock || damage {
            let dealt = base + (relative * f64::from(k.multiplier)).floor() as f32;
            let s = Stab {
                damage: dealt,
                damages: damage,
                knocks: knock,
                dismounts: dismount,
                slot,
            };
            affected |= stab_attack(a, p, id, s, fx);
        }
    }
    if affected {
        let ev = magnetite_protocol::packets::play::EntityEvent {
            entity_id: p.id,
            event: 2,
        };
        fx.push(Effect::Tracking {
            id: p.id,
            packet: crate::survival::encode(&ev),
        });
        crate::survival::send_self(p, &ev);
        spear_mobs(p);
    }
}

/// One tick of the spear a mob holds out.
pub(crate) fn mob_charge(game: &mut Game, mob: i32, used: i32) {
    let mut affected = false;
    for (target, s) in charge_hits(game, mob, used) {
        affected |= super::mob_melee::stab(game, mob, target, &s);
    }
    if affected {
        let packet = crate::survival::encode(&magnetite_protocol::packets::play::EntityEvent {
            entity_id: mob,
            event: 2,
        });
        game.apply_effects(vec![Effect::Tracking { id: mob, packet }]);
    }
}

// The entities a mob runs its spear into this tick.
fn charge_hits(game: &mut Game, mob: i32, used: i32) -> Vec<(i32, Stab)> {
    // Mobs need a fifth of the speed players do.
    const FACTOR: f64 = 0.2f32 as f64;
    let mut out = Vec::new();
    let mut touched = Vec::new();
    let now = game.tick;
    {
        let near = |area: &Aabb| game.ids_in(area);
        let ours = |_: i32| true;
        let reader = crate::explosion::Reader(&game.chunks);
        let arena = Arena {
            entities: &game.entities,
            tick: now,
            blocks: &reader,
            near: &near,
            ours: &ours,
            teams: Some(&game.world.cmd.scoreboard),
            dragons: &game.dragons,
        };
        // Safe because the commit phase runs alone and entities are only read here.
        let Some(e) = unsafe { game.entities.get_shared(mob) }.filter(|e| e.is_alive()) else {
            return out;
        };
        let held = super::main_hand(e);
        let stabbed = e.mob().and_then(|m| m.x.charge.as_ref());
        let (Some(k), Some(charge)) = (item_info::kinetic_weapon(&held), stabbed) else {
            return out;
        };
        if used < k.delay {
            return out;
        }
        let used = used - k.delay;
        let look = mth::view_vector(e.yaw, e.pitch);
        let dot = |v: Vec3| v.x * look.x + v.y * look.y + v.z * look.z;
        let speed = dot(motion(&arena, e, mob) * 20.0);
        let base = e
            .mob_attribute("attack_damage")
            .map(|(a, _)| a.base)
            .or_else(|| e.kind.attribute("attack_damage"))
            .unwrap_or(0.0) as f32;
        for id in hits_along(&arena, e, &reach(e, &held)) {
            let (id, _) = game.dragons.owner(id);
            let recent = charge
                .stabbed
                .iter()
                .any(|&(s, t)| s == id && now.saturating_sub(t) < k.cooldown.max(0) as u64);
            // Safe for the same reason.
            let Some(t) = unsafe { game.entities.get_shared(id) }.filter(|_| !recent) else {
                continue;
            };
            touched.push(id);
            let relative = (speed - dot(motion(&arena, t, mob) * 20.0)).max(0.0);
            let holds = |c| condition_holds(c, used, speed, relative, FACTOR);
            let s = Stab {
                damage: base + (relative * f64::from(k.multiplier)).floor() as f32,
                damages: holds(k.damage),
                knocks: holds(k.knockback),
                dismounts: holds(k.dismount),
                slot: "mainhand",
            };
            if s.damages || s.knocks || s.dismounts {
                out.push((id, s));
            }
        }
    }
    let charge = game
        .entities
        .get_mut(mob)
        .and_then(|e| e.mob_mut())
        .and_then(|m| m.x.charge.as_deref_mut());
    if let Some(c) = charge {
        c.stabbed.retain(|(id, _)| !touched.contains(id));
        c.stabbed.extend(touched.into_iter().map(|id| (id, now)));
    }
    out
}

// The spear_mobs trigger for this charge. A criterion counts for any number at least its count.
fn spear_mobs(p: &mut GameEntity) {
    use crate::advancements::{Arg, Event};
    if !crate::advancements::listens(p, "minecraft:spear_mobs") {
        return;
    }
    let number = crate::survival::state(p).map_or(0, |st| {
        st.melee
            .stabbed
            .iter()
            .filter(|&&(_, _, living)| living)
            .count()
    });
    for n in 1..=number {
        crate::advancements::push(
            p,
            Event {
                trigger: "minecraft:spear_mobs",
                args: vec![("count", Arg::Num(n as f64))],
            },
        );
    }
}
