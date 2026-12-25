// Vanilla explosions for tnt, creepers, fireballs and other sources.

use crate::blocks::ChunkAccess;
use crate::chunk_area::ChunkArea;
use crate::game::Game;
use magnetite_block::asks::Primer;
use magnetite_block::{BeesOut, Level as _, flags};
use magnetite_data::block_data::explosion_resistance;
use magnetite_data::blocks::{self, Fluid};
use magnetite_entity::entity_hooks::{self, Push};
use magnetite_entity::{
    Aabb, BlockView, DamageSource, Effect, Explosion, ExplosionInteraction, Ext, Rng, Vec3,
    clip_blocks, mth, player_type, sound_id,
};
use magnetite_inventory::stack::{max_stack, same_stack};
use magnetite_lattice::ChunkMap;
use magnetite_nbt::Compound;
use magnetite_protocol::packets::play::{
    AddEntityMotion, Explode, ExplosionBlockParticle, WorldVec3,
};
use magnetite_protocol::types::{Holder, ItemStack, LpVec3, Particle, ParticleOptions};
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
    // More power than this reaches past everything that is loaded.
    const MOST: f32 = 512.0;
    let mut out = HashSet::new();
    if radius < 1.1 {
        return out;
    }
    let radius = radius.min(MOST);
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
    // Points on each side of a body.
    const MOST: f64 = 32.0;
    let size = b.max - b.min;
    let step = |side: f64| 1.0 / ((side * 2.0).min(MOST) + 1.0);
    let (dx, dy, dz) = (step(size.x), step(size.y), step(size.z));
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

// What clients show at the blocks an explosion reached.
fn block_particles() -> Vec<ExplosionBlockParticle> {
    let of = |name, scaling| ExplosionBlockParticle {
        particle: particle(name),
        scaling,
        speed: 1.0,
        weight: 1,
    };
    vec![of("minecraft:poof", 0.5), of("minecraft:smoke", 1.0)]
}

/// What an explosion does to the blocks it reached.
pub(crate) mod outcome {
    /// Every block drops.
    pub const DESTROY: i32 = 1;
    /// Some blocks drop nothing.
    pub const DECAY: i32 = 2;
    /// Buttons, doors and candles react.
    pub const TRIGGER: i32 = 3;
}

/// The yield and the blocks plugins left of an explosion.
pub(crate) fn event_answer(v: &magnetite_jvm::events::Verdict) -> Option<(f32, Vec<[i32; 3]>)> {
    let mut r = v.reader();
    let (bits, n) = (r.long()?, r.int()?);
    let blocks = (0..n.clamp(0, 1 << 20))
        .filter_map(|_| Some([r.int()?, r.int()?, r.int()?]))
        .collect();
    Some((f64::from_bits(bits as u64) as f32, blocks))
}

/// What an explosion leaves alone.
struct Spares {
    /// Items and fixtures.
    fixtures: bool,
    /// Vehicles.
    vehicles: bool,
    /// It went off in water and keeps what hangs.
    wet: bool,
}

impl Spares {
    fn keeps(&self, e: &crate::game::GameEntity) -> bool {
        match e.kind.name {
            "minecraft:item" => self.fixtures,
            "minecraft:armor_stand" => self.fixtures || e.shared_flag(5),
            "minecraft:item_frame"
            | "minecraft:glow_item_frame"
            | "minecraft:painting"
            | "minecraft:leash_knot" => self.fixtures || self.wet,
            "minecraft:warden" => e.warden_hidden(),
            _ => self.vehicles && matches!(e.ext(), Some(Ext::Boat(_) | Ext::Cart(_))),
        }
    }
}

// Things that stay where they are whatever pushes them.
fn stays(e: &crate::game::GameEntity) -> bool {
    matches!(
        e.kind.name,
        "minecraft:end_crystal"
            | "minecraft:item_frame"
            | "minecraft:glow_item_frame"
            | "minecraft:painting"
            | "minecraft:leash_knot"
            | "minecraft:marker"
            | "minecraft:interaction"
            | "minecraft:area_effect_cloud"
            | "minecraft:ominous_item_spawner"
            | "minecraft:evoker_fangs"
            | "minecraft:lightning_bolt"
            | "minecraft:fishing_bobber"
            | "minecraft:block_display"
            | "minecraft:item_display"
            | "minecraft:text_display"
    )
}

/// A push a client applies to the entity it moves.
struct Knock {
    player: i32,
    entity: i32,
    push: Vec3,
}

// Adds a drop to the stacks a blast leaves behind.
fn gather(drops: &mut Vec<([i32; 3], ItemStack)>, p: [i32; 3], mut stack: ItemStack) {
    /// Most items of a stack that grows.
    const FULL: i32 = 16;
    for (_, there) in drops.iter_mut() {
        let max = max_stack(there);
        if there.count + stack.count <= max && same_stack(there, &stack) {
            let more = (max.min(FULL) - there.count).min(stack.count);
            there.count += more;
            stack.count -= more;
        }
        if stack.count <= 0 {
            return;
        }
    }
    drops.push((p, stack));
}

// Damage of an explosion at a share of its range.
fn blast_damage(dist: f64, seen: f64, diameter: f64) -> f32 {
    let damage = (1.0 - dist) * seen;
    ((damage * damage + damage) / 2.0 * 7.0 * diameter + 1.0) as f32
}

impl Game {
    /// Carries out an explosion on the whole world with the tick thread.
    pub(crate) fn explode(&mut self, ex: Explosion) {
        self.explode_shielded(ex, None);
    }

    /// An explosion whose rays treat one cell as water.
    pub(crate) fn explode_shielded(&mut self, ex: Explosion, shield: Option<[i32; 3]>) {
        self.explode_checked(ex, shield, true);
    }

    // The living entity behind a plain blast takes the blame.
    fn blame(&self, ex: &mut Explosion) {
        let state = ex.source.and_then(|id| self.entities.published(id));
        let Some(kind) = state.map(|s| s.read().kind) else {
            return;
        };
        ex.by_player |= kind == player_type().id;
        let living = magnetite_data::entities::by_id(kind).is_some_and(|k| k.is_living());
        if living && ex.damage_kind == DamageSource::kind_of("minecraft:explosion") {
            ex.damage_kind = DamageSource::kind_of("minecraft:player_explosion");
        }
    }

    /// Carries out an explosion. A spared source takes no damage or push.
    pub(crate) fn explode_checked(
        &mut self,
        mut ex: Explosion,
        shield: Option<[i32; 3]>,
        spare_source: bool,
    ) -> bool {
        use magnetite_command::rules::id as rule;
        self.blame(&mut ex);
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
            .by(ex
                .direct
                .or(ex.source)
                .map(magnetite_entity::gameevent::Source::by_id)),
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
        // Entities feel the blast before plugins may keep the blocks.
        self.hurt_by_explosion(&ex, spare_source);
        // Vanilla shuffles the broken blocks so drop positions vary.
        for i in (1..blocks_out.len()).rev() {
            let j = rng.next_int(i as i32 + 1) as usize;
            blocks_out.swap(i, j);
        }
        let count = blocks_out.len();
        let (mut keep_chance, result) = if decay {
            (1.0 / radius, outcome::DECAY)
        } else {
            (1.0, outcome::DESTROY)
        };
        if ex.breaks_blocks {
            let Some(left) = self.ask_blocks(&ex, blocks_out, keep_chance, result) else {
                return false;
            };
            (keep_chance, blocks_out) = left;
        }
        self.blow_blocks(&ex, &blocks_out, keep_chance, tnt_chains);
        self.send_explosion(&ex, count);
        true
    }

    /// Lets plugins change what an explosion breaks. None when they cancel it.
    pub(crate) fn ask_blocks(
        &self,
        ex: &Explosion,
        cells: Vec<[i32; 3]>,
        keep: f32,
        result: i32,
    ) -> Option<(f32, Vec<[i32; 3]>)> {
        if !crate::plugin_events::listening(magnetite_jvm::events::EXPLODE) {
            return Some((keep, cells));
        }
        let air = |p: &[i32; 3]| blocks::is_air_state(self.bs(*p));
        let (empty, mut full): (Vec<_>, Vec<_>) = cells.into_iter().partition(air);
        let Some(v) = self.explode_event(ex, &full, keep, result) else {
            full.extend(empty);
            return Some((keep, full));
        };
        if v.cancelled() {
            return None;
        }
        let (keep, mut left) = event_answer(&v).unwrap_or((keep, full.clone()));
        // Fire only spreads into the air when plugins kept the list.
        if left == full {
            left.extend(empty);
        }
        Some((keep, left))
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
            let igniter = ex.direct_source().and_then(|id| {
                let e = self.entities.get(id)?;
                Some((id, e.kind.name, [e.pos.x, e.pos.y, e.pos.z]))
            });
            // Only these blasts drive the bees out of a hive.
            let drives = igniter.is_some_and(|(_, kind, _)| {
                matches!(
                    kind,
                    "minecraft:tnt"
                        | "minecraft:tnt_minecart"
                        | "minecraft:creeper"
                        | "minecraft:wither"
                        | "minecraft:wither_skull"
                )
            });
            let center = ex.pos.to_array().map(|v| v.floor() as i32);
            let primer = ex
                .direct_source()
                .map_or(Primer::Blast(center), Primer::Explosion);
            self.with_level(|lvl| {
                let mut drops = Vec::new();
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
                        if magnetite_block::asks::tnt_prime(p, primer) {
                            continue;
                        }
                        let fuse = (10 + lvl.next_int(20)) as i16;
                        // Tnt lit by a blast belongs to whoever caused it.
                        let tag = magnetite_block::redstone::lit_tnt(lvl, fuse, cause_uuid);
                        lvl.spawn_entity(
                            "minecraft:tnt",
                            [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5],
                            tag,
                        );
                        magnetite_block::set_block(lvl, p, 0, flags::ALL);
                        continue;
                    }
                    magnetite_block::blocks::heart_exploded(lvl, p, blamed);
                    let state = lvl.block(p);
                    let be = lvl.block_entity(p).cloned();
                    let none = magnetite_protocol::types::ItemStack::empty();
                    magnetite_block::blocks::spawn_after_break(lvl, state, p, &none);
                    if player_caused {
                        let xp = magnetite_block::loot::block_xp(lvl, state, &none);
                        magnetite_block::loot::pop_xp(lvl, p, xp, None);
                    }
                    // The table itself decays its drops by the radius.
                    let params = magnetite_block::loot::LootParams {
                        entity: ex.direct_source(),
                        explosion_radius: (keep_chance < 1.0).then(|| 1.0 / keep_chance),
                        be: be.as_ref(),
                        ..Default::default()
                    };
                    for stack in magnetite_block::loot::drops_with(lvl, state, p, &params) {
                        gather(&mut drops, p, stack);
                    }
                    magnetite_block::set_block(lvl, p, 0, flags::ALL);
                    if let Some(hive) = be.filter(|b| b.kind == "minecraft:beehive") {
                        let out = BeesOut::Broken {
                            player: None,
                            state,
                            data: if drives { hive.data } else { Compound::new() },
                        };
                        lvl.release_bees(p, out);
                    }
                }
                for (p, stack) in drops {
                    magnetite_block::pop_resource(lvl, p, stack);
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
    pub(crate) fn explode_event(
        &self,
        ex: &Explosion,
        blocks: &[[i32; 3]],
        keep_chance: f32,
        result: i32,
    ) -> Option<magnetite_jvm::events::Verdict> {
        let bomb = ex.direct_source().and_then(|id| {
            // Safe because only the Server thread runs and the event reads the bomb alone.
            unsafe { self.entities.get_unchecked(id) }
        });
        let Some(e) = bomb else {
            return self.tell_explosion(ex, None, blocks, (keep_chance, result));
        };
        let who = Some((e.id, e.kind.name, e.pos));
        let ask = || self.tell_explosion(ex, who, blocks, (keep_chance, result));
        if e.is_player() {
            return ask();
        }
        // Plugins still see a bomb that goes away with the blast.
        let gone = std::mem::replace(&mut e.removed, false);
        let answer = magnetite_entity::lend(e, ask);
        e.removed |= gone;
        answer
    }

    fn tell_explosion(
        &self,
        ex: &Explosion,
        bomb: Option<(i32, &str, Vec3)>,
        blocks: &[[i32; 3]],
        (keep_chance, result): (f32, i32),
    ) -> Option<magnetite_jvm::events::Verdict> {
        crate::plugin_events::fire(magnetite_jvm::events::EXPLODE, |w| {
            let (id, kind, at) = bomb.unwrap_or((-1, "", ex.pos));
            w.int(i32::from(self.dims.active)).int(id).str(kind);
            // A bomb stands where it blew up and a block is at the center.
            for c in at.to_array() {
                w.double(c);
            }
            w.double(f64::from(ex.power));
            w.int(i32::from(ex.fire)).double(f64::from(keep_chance));
            w.int(blocks.len() as i32);
            for p in blocks {
                w.int(p[0]).int(p[1]).int(p[2]);
            }
            w.int(ex.block.map_or(-1, |(_, state)| state as i32));
            w.int(result);
        })
    }

    // Damages and pushes entities.
    fn hurt_by_explosion(&mut self, ex: &Explosion, spare_source: bool) {
        let diameter = ex.power as f64 * 2.0;
        let area =
            Aabb::new(ex.pos, ex.pos).inflate(diameter + 1.0, diameter + 1.0, diameter + 1.0);
        let mut ids = Vec::new();
        ChunkArea::under(&area).each_loaded(&self.chunks, |c| {
            ids.extend_from_slice(&c.entities);
        });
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
        src.note.returned = crate::fireballs::sent_back(self, &src);
        // The loot of a kill sees everyone behind the blast.
        let behind = [src.attacker, src.direct].into_iter().flatten();
        let behind = behind.filter_map(|id| self.ent(id).map(crate::cmd_host::killer_gear));
        let known = magnetite_entity::loot::know_killers(behind.collect());
        let dealers = crate::plugin_events::dealers(&self.entities, &src);
        let tick = self.tick;
        let spares = self.spares(ex);
        let bomb = ex.direct_source();
        let friends = self.blast_friends(bomb, &ids);
        let mut players = Vec::new();
        let mut fx: Vec<Effect> = Vec::new();
        for id in ids {
            if spare_source && bomb == Some(id) {
                continue;
            }
            let spared = friends.contains(&id)
                || crate::bosses::wither_spared(self, id, &src)
                || crate::wind::breeze_immune(self, id, &src);
            let Some(e) = self.entities.get_mut(id) else {
                continue;
            };
            if e.removed || spares.keeps(e) {
                continue;
            }
            let b = e.bbox();
            let dist = e.pos.distance_sqr(ex.pos).sqrt() / diameter;
            if dist > 1.0 || !b.intersects(&area) {
                continue;
            }
            let eye = if e.kind.name == "minecraft:tnt" {
                e.pos
            } else {
                Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z)
            };
            let dir = (eye - ex.pos).normalize();
            let seen = seen_percent(&Reader(&self.chunks), ex.pos, &b) as f64;
            let amount = blast_damage(dist, seen, diameter);
            let is_player = e.is_player();
            // Only the parts of a dragon feel the blast.
            let hurts = !e.player().is_some_and(|p| p.creative) && !e.is_dragon();
            if hurts && !spared {
                let dealers = dealers.clone();
                let refused = crate::plugin_events::hit_refused(|| {
                    magnetite_entity::dealers::with_dealers(dealers, || {
                        e.hurt(&src, amount, tick, &mut fx);
                    });
                });
                if refused {
                    continue;
                }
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
            if e.removed {
                continue;
            }
            let power = (1.0 - dist) * seen * (1.0 - resist);
            let push = dir * power;
            // Passengers stay in their seat and flying builders in the air.
            let pushed = e.vehicle.is_none() && !stays(e) && !crate::wind::creative_flying(e);
            let why = Push::blast(bomb, ex.source);
            let push = if pushed && e.kind.is_living() {
                entity_hooks::push(e, why, power, push).unwrap_or(Vec3::ZERO)
            } else {
                push
            };
            if is_player {
                if pushed {
                    players.push(Knock {
                        player: id,
                        entity: id,
                        push,
                    });
                }
                crate::advancements::explosion_hit(e, ex.source);
            } else if let Some(pilot) = e.passengers.first().filter(|_| e.boat_driven()) {
                players.push(Knock {
                    player: *pilot,
                    entity: id,
                    push,
                });
            } else if pushed && power > 0.0 {
                e.vel = e.vel + push;
                e.needs_sync = true;
                e.sync_velocity = true;
            }
            // Whoever caused the blast owns the projectiles it turned around.
            if crate::wind::redirectable(e)
                && let Some(t) = e.thing_mut()
            {
                t.owner = ex.source;
                t.owner_uuid = None;
                t.owner_is_player = ex.by_player;
            }
            let state = e.pub_state();
            if let Some(p) = self.entities.published(id) {
                p.publish(&state);
            }
        }
        drop(known);
        self.apply_effects(fx);
        for k in players {
            if let Some(v) = self.views.get(&k.player) {
                v.link.send(&add_motion(k.entity, k.push));
            }
            if let Some(e) = self.entities.get_mut(k.player) {
                crate::player_events::motion_waits(e);
            }
        }
        self.blast_dragons(ex, &area, src);
    }

    fn spares(&self, ex: &Explosion) -> Spares {
        let grief = self.world_info().rules.is_none_or(|r| r.mob_griefing);
        let by_mob = self
            .explosion_cause(ex)
            .and_then(|id| self.ent(id))
            .is_some_and(|e| e.mob().is_some());
        let bomb = ex.direct_source().and_then(|id| self.ent(id));
        Spares {
            fixtures: !grief && !ex.breaks_blocks,
            vehicles: by_mob && !grief,
            wet: bomb.is_some_and(|e| e.in_water),
        }
    }

    // Entities the team of a bomb protects.
    fn blast_friends(&self, bomb: Option<i32>, ids: &[i32]) -> Vec<i32> {
        let teams = &self.world.cmd.scoreboard;
        let Some(bomb) = bomb.and_then(|id| self.ent(id)) else {
            return Vec::new();
        };
        if teams.team_of(&crate::names::holder(bomb)).is_none() {
            return Vec::new();
        }
        let safe = |id: &&i32| {
            self.ent(**id)
                .is_some_and(|e| !crate::combat::teams_allow(teams, bomb, e))
        };
        ids.iter().filter(safe).copied().collect()
    }

    // Every part of a dragon takes the blast on its own.
    fn blast_dragons(&mut self, ex: &Explosion, area: &Aabb, src: DamageSource) {
        let diameter = f64::from(ex.power) * 2.0;
        let mut parts = Vec::new();
        self.dragons.touching(self.dims.active, area, &mut parts);
        for n in parts {
            let dist = n.pos.distance_sqr(ex.pos).sqrt() / diameter;
            if dist > 1.0 {
                continue;
            }
            let seen = seen_percent(&Reader(&self.chunks), ex.pos, &n.bbox());
            self.hurt_entity(n.id, src, blast_damage(dist, f64::from(seen), diameter));
        }
    }

    // Shows the explosion to the players around it.
    fn send_explosion(&mut self, ex: &Explosion, count: usize) {
        let small = ex.power < 2.0 || !ex.breaks_blocks;
        let sound = sound_id("minecraft:entity.generic.explode").unwrap_or(0);
        let silent = ex
            .direct_source()
            .and_then(|s| self.ent(s))
            .is_some_and(|e| e.is_silent());
        for (id, v) in self.world_views() {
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
                sound: (!silent).then_some(Holder::Reference(sound as i32)),
                block_particles: block_particles(),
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
    fn huge_blasts_and_bodies_take_a_bounded_look() {
        let looks = std::cell::Cell::new(0u64);
        struct Counted<'a>(&'a std::cell::Cell<u64>);
        impl BlockView for Counted<'_> {
            fn block(&self, _: i32, _: i32, _: i32) -> u32 {
                self.0.set(self.0.get() + 1);
                0
            }
        }
        let view = Counted(&looks);
        let center = Vec3::new(0.5, 60.0, 0.5);
        exploded_positions(&view, (-64, 319), center, f32::INFINITY, &mut Rng::new(7));
        let half = Vec3::new(128.0, 128.0, 128.0);
        seen_percent(&view, center, &Aabb::new(center - half, center + half));
        assert!(looks.get() < 20_000_000, "{} looks", looks.get());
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

#[cfg(test)]
#[path = "explosion_tests.rs"]
mod explosion_tests;
