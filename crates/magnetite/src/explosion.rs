// Vanilla explosions for tnt, creepers, fireballs and other sources.

use crate::blocks::ChunkAccess;
use crate::game::Game;
use magnetite_block::asks::Primer;
use magnetite_block::{Level as _, flags};
use magnetite_data::block_data::explosion_resistance;
use magnetite_data::blocks::{self, Fluid};
use magnetite_entity::entity_hooks::{self, Push};
use magnetite_entity::{
    Aabb, BlockView, DamageSource, Effect, Explosion, ExplosionInteraction, Rng, Vec3, clip_blocks,
    mth, sound_id,
};
use magnetite_lattice::ChunkMap;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{
    AddEntityMotion, Explode, ExplosionBlockParticle, WorldVec3,
};
use magnetite_protocol::types::{Holder, LpVec3, Particle, ParticleOptions};
use magnetite_world::ChunkPos;
use std::collections::HashSet;

/// Block reads on the whole chunk map.
pub(crate) struct Reader<'a>(pub(crate) &'a ChunkMap);

impl BlockView for Reader<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        match ChunkAccess::chunk(self.0, ChunkPos::new(x >> 4, z >> 4)) {
            Some(c) => c.block((x & 15) as usize, y, (z & 15) as usize),
            None => 0,
        }
    }
}

// Block reads where one cell reads as water.
struct Shielded<'a>(Reader<'a>, [i32; 3]);

impl BlockView for Shielded<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        if [x, y, z] == self.1 {
            return blocks::default_state("water").unwrap_or(0);
        }
        self.0.block(x, y, z)
    }
}

/// Resistance a block gives against a ray.
pub(crate) fn block_resistance(state: u32) -> Option<f32> {
    let fluid = blocks::fluid(state) != Fluid::None;
    if blocks::is_air_state(state) && !fluid {
        return None;
    }
    let r = explosion_resistance(state);
    Some(if fluid { r.max(100.0) } else { r })
}

/// Blocks the rays of an explosion reach.
pub(crate) fn exploded_positions(
    view: &impl BlockView,
    bounds: (i32, i32),
    center: Vec3,
    radius: f32,
    rng: &mut Rng,
) -> HashSet<[i32; 3]> {
    exploded_positions_with(view, bounds, center, radius, rng, block_resistance)
}

/// Exploded positions with a resistance rule.
pub(crate) fn exploded_positions_with(
    view: &impl BlockView,
    bounds: (i32, i32),
    center: Vec3,
    radius: f32,
    rng: &mut Rng,
    resistance: impl Fn(u32) -> Option<f32>,
) -> HashSet<[i32; 3]> {
    let mut out = HashSet::new();
    if radius < 1.1 {
        return out;
    }
    for j in 0..16 {
        for k in 0..16 {
            for l in 0..16 {
                if !(j == 0 || j == 15 || k == 0 || k == 15 || l == 0 || l == 15) {
                    continue;
                }
                let d = Vec3::new(
                    j as f64 / 15.0 * 2.0 - 1.0,
                    k as f64 / 15.0 * 2.0 - 1.0,
                    l as f64 / 15.0 * 2.0 - 1.0,
                );
                let len = d.length();
                let d = Vec3::new(d.x / len, d.y / len, d.z / len) * 0.3f32 as f64;
                let mut pos = center;
                let mut power = radius * (0.7 + rng.next_float() * 0.6);
                while power > 0.0 {
                    let p = [mth::floor(pos.x), mth::floor(pos.y), mth::floor(pos.z)];
                    if !(bounds.0..=bounds.1).contains(&p[1]) {
                        break;
                    }
                    if let Some(r) = resistance(view.block(p[0], p[1], p[2])) {
                        power -= (r + 0.3) * 0.3;
                    }
                    if power > 0.0 {
                        out.insert(p);
                    }
                    pos = pos + d;
                    power -= 0.225_000_01;
                }
            }
        }
    }
    out
}

/// Share of an entity box that sees the explosion center.
pub(crate) fn seen_percent(view: &impl BlockView, center: Vec3, b: &Aabb) -> f32 {
    let size = b.max - b.min;
    let (dx, dy, dz) = (
        1.0 / (size.x * 2.0 + 1.0),
        1.0 / (size.y * 2.0 + 1.0),
        1.0 / (size.z * 2.0 + 1.0),
    );
    let ox = (1.0 - (1.0 / dx).floor() * dx) / 2.0;
    let oz = (1.0 - (1.0 / dz).floor() * dz) / 2.0;
    if dx < 0.0 || dy < 0.0 || dz < 0.0 {
        return 0.0;
    }
    let (mut seen, mut total) = (0, 0);
    let mut x = 0.0;
    while x <= 1.0 {
        let mut y = 0.0;
        while y <= 1.0 {
            let mut z = 0.0;
            while z <= 1.0 {
                let p = Vec3::new(
                    b.min.x + size.x * x + ox,
                    b.min.y + size.y * y,
                    b.min.z + size.z * z + oz,
                );
                if clip_blocks(view, p, center).is_none() {
                    seen += 1;
                }
                total += 1;
                z += dz;
            }
            y += dy;
        }
        x += dx;
    }
    seen as f32 / total as f32
}

fn particle(name: &str) -> Particle {
    let kind = magnetite_data::registries::PARTICLE_TYPE
        .id(name)
        .unwrap_or(0) as i32;
    Particle {
        kind,
        options: ParticleOptions::None,
    }
}

impl Game {
    /// Carries out an explosion on the whole world with the tick thread.
    pub(crate) fn explode(&mut self, ex: Explosion) {
        self.explode_shielded(ex, None);
    }

    /// An explosion whose rays treat one cell as water.
    pub(crate) fn explode_shielded(&mut self, ex: Explosion, shield: Option<[i32; 3]>) {
        self.explode_checked(ex, shield, false);
    }

    /// Carries out an explosion. A spared source takes no damage or push.
    pub(crate) fn explode_checked(
        &mut self,
        mut ex: Explosion,
        shield: Option<[i32; 3]>,
        spare_source: bool,
    ) -> bool {
        use magnetite_command::rules::id as rule;
        let rules = &self.world.cmd.rules;
        // Decay keeps only some drops.
        let (interacts, decay) = match ex.interaction {
            ExplosionInteraction::None | ExplosionInteraction::Trigger => (false, false),
            ExplosionInteraction::Block => (true, rules.bool(rule::BLOCK_EXPLOSION_DROP_DECAY)),
            ExplosionInteraction::Mob => (
                rules.bool(rule::MOB_GRIEFING),
                rules.bool(rule::MOB_EXPLOSION_DROP_DECAY),
            ),
            ExplosionInteraction::Tnt => {
                if !rules.bool(rule::TNT_EXPLODES) {
                    return false;
                }
                (true, rules.bool(rule::TNT_EXPLOSION_DROP_DECAY))
            }
            ExplosionInteraction::Standard => (true, false),
        };
        // Mob fireballs only set fires with mob griefing.
        if ex.interaction == ExplosionInteraction::Mob && !rules.bool(rule::MOB_GRIEFING) {
            ex.fire = false;
        }
        ex.breaks_blocks &= interacts;
        let tnt_chains = rules.bool(rule::TNT_EXPLODES);
        // Listeners hear it before any block breaks.
        self.queue_game_event(
            magnetite_entity::gameevent::Emission::new(
                magnetite_entity::gameevent::GameEvent::Explode,
                [ex.pos.x, ex.pos.y, ex.pos.z],
            )
            .by(ex.source.map(magnetite_entity::gameevent::Source::by_id)),
        );
        let mut rng = Rng::new(self.tick ^ ex.pos.x.to_bits() ^ ex.pos.z.to_bits().rotate_left(17));
        let radius = ex.power;
        let bounds = magnetite_data::dims::y_range(self.dims.active);
        let positions = if ex.breaks_blocks || ex.fire {
            match shield {
                Some(cell) => exploded_positions(
                    &Shielded(Reader(&self.chunks), cell),
                    bounds,
                    ex.pos,
                    radius,
                    &mut rng,
                ),
                None => exploded_positions(&Reader(&self.chunks), bounds, ex.pos, radius, &mut rng),
            }
        } else {
            HashSet::new()
        };
        let mut blocks_out: Vec<[i32; 3]> = positions.into_iter().collect();
        blocks_out.sort_unstable();
        // Native plugin explosion event first.
        if self.native.is_active() {
            let at = [ex.pos.x, ex.pos.y, ex.pos.z];
            if self
                .native
                .explosion(at, ex.power, &mut blocks_out)
                .cancelled
            {
                return false;
            }
        }
        let mut keep_chance = if decay { 1.0 / radius } else { 1.0 };
        if ex.breaks_blocks
            && let Some(v) = self.explode_event(&ex, &blocks_out, keep_chance)
        {
            if v.cancelled() {
                return false;
            }
            let mut r = v.reader();
            if let (Some(bits), Some(n)) = (r.long(), r.int()) {
                keep_chance = f64::from_bits(bits as u64) as f32;
                blocks_out = (0..n.clamp(0, 1 << 20))
                    .filter_map(|_| Some([r.int()?, r.int()?, r.int()?]))
                    .collect();
            }
        }
        let knock = self.hurt_by_explosion(&ex, spare_source);
        // Vanilla shuffles the broken blocks so drop positions vary.
        for i in (1..blocks_out.len()).rev() {
            let j = rng.next_int(i as i32 + 1) as usize;
            blocks_out.swap(i, j);
        }
        let count = blocks_out.len();
        self.blow_blocks(&ex, &blocks_out, keep_chance, tnt_chains);
        self.send_explosion(&ex, count, knock);
        true
    }

    /// Breaks and lights blocks an explosion reached in shuffled order.
    pub(crate) fn blow_blocks(
        &mut self,
        ex: &Explosion,
        blocks_out: &[[i32; 3]],
        keep_chance: f32,
        tnt_chains: bool,
    ) {
        if ex.breaks_blocks || ex.fire {
            let (fire, breaks) = (ex.fire, ex.breaks_blocks);
            // The living entity behind the blast takes the blame.
            let blamed = self.explosion_cause(ex);
            let player_caused = blamed
                .and_then(|id| self.entities.get(id))
                .is_some_and(|e| e.is_player());
            let cause_uuid = blamed
                .and_then(|id| self.entities.get(id))
                .map(|e| e.uuid.as_u128());
            // The direct source lights the fires.
            let igniter = ex.source.and_then(|id| {
                let e = self.entities.get(id)?;
                Some((id, e.kind.name, [e.pos.x, e.pos.y, e.pos.z]))
            });
            self.with_level(|lvl| {
                for &p in blocks_out.iter().filter(|_| breaks) {
                    let state = lvl.block(p);
                    if blocks::is_air_state(state) {
                        continue;
                    }
                    if magnetite_block::state::is(state, "minecraft:tnt") {
                        if !tnt_chains {
                            magnetite_block::set_block(lvl, p, 0, flags::ALL);
                            continue;
                        }
                        if magnetite_block::asks::tnt_prime(p, Primer::Explosion(blamed)) {
                            continue;
                        }
                        let mut tag = Compound::new();
                        tag.insert("fuse".into(), Tag::Short((10 + lvl.next_int(20)) as i16));
                        // Tnt lit by a blast belongs to whoever caused it.
                        if let Some(u) = cause_uuid {
                            let ints = [96, 64, 32, 0].map(|s| (u >> s) as u32 as i32);
                            tag.insert("owner".into(), Tag::IntArray(ints.to_vec()));
                        }
                        lvl.spawn_entity(
                            "minecraft:tnt",
                            [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5],
                            tag,
                        );
                        magnetite_block::set_block(lvl, p, 0, flags::ALL);
                        continue;
                    }
                    magnetite_block::redstone::explosion_hit(lvl, p);
                    magnetite_block::blocks::heart_exploded(lvl, p, blamed);
                    let state = lvl.block(p);
                    let be = lvl.block_entity(p).cloned();
                    let none = magnetite_protocol::types::ItemStack::empty();
                    magnetite_block::blocks::spawn_after_break(lvl, state, p, &none);
                    if player_caused {
                        let xp = magnetite_block::loot::block_xp(lvl, state, &none);
                        magnetite_block::loot::pop_xp(lvl, p, xp);
                    }
                    // The table itself decays its drops by the radius.
                    let params = magnetite_block::loot::LootParams {
                        entity: ex.direct_source(),
                        explosion_radius: (keep_chance < 1.0).then(|| 1.0 / keep_chance),
                        be: be.as_ref(),
                        ..Default::default()
                    };
                    for stack in magnetite_block::loot::drops_with(lvl, state, p, &params) {
                        magnetite_block::pop_resource(lvl, p, stack);
                    }
                    magnetite_block::set_block(lvl, p, 0, flags::ALL);
                }
                if fire {
                    let fire_state = magnetite_block::state::default_of("minecraft:fire");
                    for &p in blocks_out {
                        if lvl.next_int(3) != 0 {
                            continue;
                        }
                        let below = [p[0], p[1] - 1, p[2]];
                        if blocks::is_air_state(lvl.block(p))
                            && blocks::is_solid_render(lvl.block(below))
                        {
                            let by = igniter.map(|(id, kind, pos)| magnetite_block::plugin::Who {
                                id,
                                kind,
                                pos,
                            });
                            let cause = magnetite_block::plugin::cause::EXPLOSION;
                            if magnetite_block::plugin::ignite(p, cause, None, by) {
                                continue;
                            }
                            magnetite_block::set_block(lvl, p, fire_state, flags::ALL);
                        }
                    }
                }
            });
        }
    }

    // The living entity that caused an explosion.
    fn explosion_cause(&self, ex: &Explosion) -> Option<i32> {
        ex.source.filter(|&id| {
            self.entities
                .published(id)
                .and_then(|s| magnetite_data::entities::by_id(s.read().kind))
                .is_some_and(|k| k.is_living())
        })
    }

    // Offers the block list of an explosion to plugins.
    fn explode_event(
        &self,
        ex: &Explosion,
        blocks: &[[i32; 3]],
        keep_chance: f32,
    ) -> Option<magnetite_jvm::events::Verdict> {
        crate::plugin_events::fire(magnetite_jvm::events::EXPLODE, |w| {
            let kind = ex
                .source
                .and_then(|id| self.ent(id))
                .map_or("", |e| e.kind.name);
            w.int(i32::from(self.dims.active));
            w.int(ex.source.unwrap_or(-1)).str(kind);
            for c in ex.pos.to_array() {
                w.double(c);
            }
            w.double(f64::from(ex.power));
            w.int(i32::from(ex.fire)).double(f64::from(keep_chance));
            w.int(blocks.len() as i32);
            for p in blocks {
                w.int(p[0]).int(p[1]).int(p[2]);
            }
            w.int(ex.block.map_or(-1, |(_, state)| state as i32));
        })
    }

    // Damages and pushes entities.
    fn hurt_by_explosion(&mut self, ex: &Explosion, spare_source: bool) -> Vec<(i32, Vec3)> {
        let diameter = ex.power as f64 * 2.0;
        let area =
            Aabb::new(ex.pos, ex.pos).inflate(diameter + 1.0, diameter + 1.0, diameter + 1.0);
        let mut ids = Vec::new();
        for cx in (mth::floor(area.min.x) >> 4)..=(mth::floor(area.max.x) >> 4) {
            for cz in (mth::floor(area.min.z) >> 4)..=(mth::floor(area.max.z) >> 4) {
                if let Some(c) = ChunkAccess::chunk(&self.chunks, ChunkPos::new(cx, cz)) {
                    ids.extend_from_slice(&c.entities);
                }
            }
        }
        let kind = if ex.by_player {
            DamageSource::kind_of("minecraft:player_explosion")
        } else {
            ex.damage_kind
        };
        let mut src = DamageSource::explosion(kind, ex.source, ex.by_player, ex.pos);
        src.direct = ex.direct;
        if let Some((pos, state)) = ex.block {
            src = src.by_gone_block(pos, state);
        }
        let dealers = crate::plugin_events::dealers(&self.entities, &src);
        let tick = self.tick;
        let mut players = Vec::new();
        let mut fx: Vec<Effect> = Vec::new();
        for id in ids {
            if spare_source && ex.source == Some(id) {
                continue;
            }
            let Some(e) = self.entities.get_mut(id) else {
                continue;
            };
            if e.removed || matches!(e.body, magnetite_entity::Body::Thing(_)) {
                continue;
            }
            let b = e.bbox();
            let dist = e.pos.distance_sqr(ex.pos).sqrt() / diameter;
            if dist > 1.0 || !b.intersects(&area) {
                continue;
            }
            let eye = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
            let dir = eye - ex.pos;
            let len = dir.length();
            if len == 0.0 {
                continue;
            }
            let dir = Vec3::new(dir.x / len, dir.y / len, dir.z / len);
            let seen = seen_percent(&Reader(&self.chunks), ex.pos, &b) as f64;
            let damage = (1.0 - dist) * seen;
            let amount = ((damage * damage + damage) / 2.0 * 7.0 * diameter + 1.0) as f32;
            let is_player = e.is_player();
            let creative = e.player().is_some_and(|p| p.creative);
            if !creative {
                let dealers = dealers.clone();
                crate::plugin_events::with_dealers(dealers, || {
                    e.hurt(&src, amount, tick, &mut fx);
                });
            }
            // Blast protection and other modifiers count.
            let resist = match &e.body {
                magnetite_entity::Body::Player(p) => {
                    p.survival.attrs.value("explosion_knockback_resistance")
                }
                magnetite_entity::Body::Mob(_) => e
                    .mob_attribute("explosion_knockback_resistance")
                    .map_or(0.0, |(_, v)| v),
                _ => 0.0,
            };
            let power = damage * (1.0 - resist);
            let push = dir * power;
            // Passengers stay in their seat.
            let pushed = e.vehicle.is_none();
            let why = Push::new(ex.source, "EXPLOSION");
            let asks = pushed && power > 0.0 && !creative;
            let push = if asks {
                entity_hooks::push(e, why, power, push).unwrap_or(Vec3::ZERO)
            } else {
                push
            };
            if is_player {
                if !creative {
                    if pushed {
                        players.push((id, push));
                    }
                    crate::advancements::explosion_hit(e, ex.source);
                }
            } else if pushed && power > 0.0 {
                e.vel = e.vel + push;
                e.needs_sync = true;
                e.sync_velocity = true;
            }
            let state = e.pub_state();
            if let Some(p) = self.entities.published(id) {
                p.publish(&state);
            }
        }
        self.apply_effects(fx);
        players
    }

    // Sends knockback to the players it hits.
    fn send_explosion(&mut self, ex: &Explosion, count: usize, knock: Vec<(i32, Vec3)>) {
        let small = ex.power < 2.0 || !ex.breaks_blocks;
        let sound = sound_id("minecraft:entity.generic.explode").unwrap_or(0);
        for (id, v) in self.world_views() {
            if let Some((_, k)) = knock.iter().find(|(i, _)| i == id) {
                v.link.send(&add_motion(*id, *k));
            }
            let Some(p) = self.entities.published(*id).map(|p| p.read()) else {
                continue;
            };
            let d = Vec3::new(p.x, p.y, p.z).distance_sqr(ex.pos);
            if d > 64.0 * 64.0 {
                continue;
            }
            let packet = Explode {
                center: WorldVec3 {
                    x: ex.pos.x,
                    y: ex.pos.y,
                    z: ex.pos.z,
                },
                radius: ex.power,
                block_count: count as i32,
                particle: Some(particle(if small {
                    "minecraft:explosion"
                } else {
                    "minecraft:explosion_emitter"
                })),
                sound: Some(Holder::Reference(sound as i32)),
                block_particles: Vec::<ExplosionBlockParticle>::new(),
            };
            v.link.send(&packet);
        }
    }
}

/// The packet that hands explosion knockback to the player who moves the entity.
pub(crate) fn add_motion(id: i32, k: Vec3) -> AddEntityMotion {
    AddEntityMotion {
        id,
        impulse: LpVec3 {
            x: k.x,
            y: k.y,
            z: k.z,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_entity::mth;

    struct Flat;

    impl BlockView for Flat {
        fn block(&self, _x: i32, y: i32, _z: i32) -> u32 {
            if y < 0 {
                blocks::default_state("stone").unwrap()
            } else {
                0
            }
        }
    }

    #[test]
    fn tnt_digs_a_crater_in_stone() {
        let mut rng = Rng::new(7);
        let p = exploded_positions(&Flat, (-64, 319), Vec3::new(0.5, 0.0, 0.5), 4.0, &mut rng);
        assert!(p.len() > 40, "only {} blocks", p.len());
        assert!(p.iter().any(|b| b[1] < 0));
        assert!(p.iter().all(|b| mth::floor(0.0) <= 0 && b[1] >= -4));
    }

    #[test]
    fn obsidian_resists() {
        struct Obsidian;
        impl BlockView for Obsidian {
            fn block(&self, _: i32, y: i32, _: i32) -> u32 {
                if y < 0 {
                    blocks::default_state("obsidian").unwrap()
                } else {
                    0
                }
            }
        }
        let mut rng = Rng::new(7);
        let p = exploded_positions(
            &Obsidian,
            (-64, 319),
            Vec3::new(0.5, 0.0, 0.5),
            4.0,
            &mut rng,
        );
        assert!(p.iter().all(|b| b[1] >= 0), "obsidian broke");
    }

    #[test]
    fn rays_stop_at_the_world_bottom() {
        let mut rng = Rng::new(7);
        let center = Vec3::new(0.5, 1.0, 0.5);
        let low = exploded_positions(&Flat, (0, 255), center, 4.0, &mut rng);
        assert!(!low.is_empty() && low.iter().all(|b| b[1] >= 0));
        let mut rng = Rng::new(7);
        let deep = exploded_positions(&Flat, (-128, 383), center, 4.0, &mut rng);
        assert!(deep.iter().any(|b| b[1] < 0));
    }
}
