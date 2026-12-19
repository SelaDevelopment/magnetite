// The game side of villager brains.

use crate::game::Game;
use crate::plugin_events::{PreSpawn, pre_spawn};
use magnetite_data::entity_data::villager as vdata;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::fresh::{self, Fresh};
use magnetite_entity::mob::brain::{HOME, Note, with_occupied};
use magnetite_entity::{Aabb, Effect, GameOp, Rng, Vec3, entity_rng, mth, new_mob, spawned};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::EntityEvent;
use magnetite_protocol::types::{MetaValue, VillagerData};
use magnetite_world::ChunkPos;
use std::sync::Arc;

/// True for the block id of a bell.
pub(crate) fn is_bell(block: u32) -> bool {
    magnetite_data::blocks::default_state("bell")
        .is_some_and(|s| magnetite_block::state::block_id(s) == block)
}

/// True for the entity type id of a villager.
pub(crate) fn is_villager(kind: u32) -> bool {
    static VILLAGER: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    kind == *VILLAGER.get_or_init(|| kind_id("minecraft:villager"))
}

fn kind_id(name: &str) -> u32 {
    magnetite_data::entities::by_name(name).map_or(u32::MAX, |k| k.id)
}

fn block_name(state: u32) -> &'static str {
    magnetite_data::blocks::block_of_state(state).map_or("minecraft:air", |b| b.name)
}

// Blocks a summoned golem may stand on.
fn golem_floor(state: u32, above: u32) -> bool {
    let name = block_name(state);
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let denied = matches!(
        short,
        "cobweb"
            | "cactus"
            | "glass_pane"
            | "conduit"
            | "ice"
            | "tnt"
            | "glowstone"
            | "beacon"
            | "sea_lantern"
            | "frosted_ice"
            | "tinted_glass"
            | "glass"
            | "brittle_ice"
    ) || short.ends_with("_stained_glass_pane")
        || short.ends_with("_stained_glass")
        || short.ends_with("_leaves");
    let open = magnetite_data::blocks::is_air_state(above)
        || magnetite_data::blocks::fluid(above) != magnetite_data::blocks::Fluid::None;
    !denied && open && (magnetite_data::blocks::is_solid(state) || short == "powder_snow")
}

// A block a spawning mob fits in.
fn empty_spawn_block(state: u32, check_fluid: bool) -> bool {
    let boxes = magnetite_data::blocks::collision_boxes(state);
    let full = boxes.iter().any(|b| {
        b[0] <= 0.0 && b[1] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0
    });
    let fluid = magnetite_data::blocks::fluid(state) != magnetite_data::blocks::Fluid::None;
    !full && (!check_fluid || !fluid)
}

/// True while a trading screen may stay open.
pub(crate) fn still_trading(
    ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>,
    merchant: i32,
) -> bool {
    let Some(s) = ctx.shared.entities.published(merchant).map(|p| p.read()) else {
        return false;
    };
    if !s.alive || !ctx.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
        return false;
    }
    // Safe because the merchant sits in a chunk of this lease and is not the player.
    let Some(e) = (unsafe { ctx.shared.entities.get_shared(merchant) }) else {
        return false;
    };
    if e.removed || !e.is_alive() || e.trading_player() != Some(ctx.id) {
        return false;
    }
    // The entity interaction range plus four.
    let range = crate::survival::state(ctx.player)
        .map_or(3.0, |st| st.attrs.value("entity_interaction_range"))
        + 4.0;
    let eye = ctx.player.pos + Vec3::new(0.0, ctx.player.eye_height(), 0.0);
    e.bbox().distance_sqr(eye) < range * range
}

impl Game {
    /// Carries out a villager request from the entity stage.
    pub(crate) fn villager_op(&mut self, op: GameOp) {
        match op {
            GameOp::PoiTake {
                villager,
                pos,
                memory,
                event,
            } => self.poi_take(villager, pos, memory, event),
            GameOp::PoiRelease { pos } => {
                self.dims.cur.pois.release(pos);
            }
            GameOp::VillagerNote { villager, note } => {
                if let Some(v) = self.entities.get_mut(villager)
                    && v.is_alive()
                {
                    v.villager_note(note);
                }
            }
            GameOp::SetBlock { pos, from, to } if self.bs(pos) == from => {
                self.with_level(|l| {
                    magnetite_block::set_block(l, pos, to, magnetite_block::flags::ALL);
                });
            }
            GameOp::BedOccupied { pos, occupied } => {
                let s = self.bs(pos);
                let to = with_occupied(s, occupied);
                if to != s {
                    self.with_level(|l| {
                        magnetite_block::set_block(l, pos, to, magnetite_block::flags::ALL);
                    });
                }
            }
            GameOp::DoorOpen { pos, open, by } => {
                self.with_level(|l| magnetite_block::blocks::set_door_open(l, pos, open, by));
            }
            GameOp::Harvest { pos, by } => {
                self.with_level(|l| {
                    magnetite_block::destroy_block_by(l, pos, true, Some(by), 512);
                });
            }
            GameOp::RingBell { pos, by } => {
                self.with_level(|l| {
                    magnetite_block::redstone::ring_bell(l, pos, None, Some(by));
                });
            }
            GameOp::VillagerBreed { a, b, bed } => self.villager_breed(a, b, bed),
            GameOp::SummonGolem { villager, needed } => {
                self.summon_golem(villager, usize::from(needed))
            }
            _ => {}
        }
    }

    pub(crate) fn entity_event(&mut self, id: i32, event: i8) {
        let packet = Arc::new(
            EntityEvent {
                entity_id: id,
                event,
            }
            .to_bytes(),
        );
        self.apply_effects(vec![Effect::Tracking { id, packet }]);
    }

    // Claims a ticket for a villager memory when one is still free.
    fn poi_take(&mut self, villager: i32, pos: [i32; 3], memory: u8, event: bool) {
        let alive = self
            .entities
            .get(villager)
            .is_some_and(|v| v.is_alive() && v.villager_brain().is_some());
        if !alive || !self.dims.cur.pois.take(pos) {
            return;
        }
        if let Some(v) = self.entities.get_mut(villager) {
            v.villager_claimed(memory, pos);
        }
        if event {
            self.entity_event(villager, 14);
        }
    }

    /// Ids of living villagers whose box touches an area.
    pub(crate) fn villagers_in(&self, area: &Aabb) -> Vec<i32> {
        let villager = kind_id("minecraft:villager");
        self.living_in(area, |kind| kind == villager)
    }

    /// Ids of living entities of some types whose box touches an area.
    pub(crate) fn living_in(&self, area: &Aabb, wanted: impl Fn(u32) -> bool) -> Vec<i32> {
        let mut out = Vec::new();
        let (x0, x1) = (
            mth::floor(area.min.x - 2.0) >> 4,
            mth::floor(area.max.x + 2.0) >> 4,
        );
        let (z0, z1) = (
            mth::floor(area.min.z - 2.0) >> 4,
            mth::floor(area.max.z + 2.0) >> 4,
        );
        for cx in x0..=x1 {
            for cz in z0..=z1 {
                let Some(c) = self.chunks.get(&ChunkPos::new(cx, cz)) else {
                    continue;
                };
                // Safe because this runs in the serial commit phase.
                for &id in &unsafe { c.get() }.entities {
                    let Some(s) = self.entities.published(id).map(|p| p.read()) else {
                        continue;
                    };
                    if !wanted(s.kind) || !s.alive {
                        continue;
                    }
                    let info = magnetite_data::entities::by_id(s.kind);
                    let (w, h) = info.map_or((0.6, 1.95), |k| (k.width, k.height));
                    if Aabb::of_entity(Vec3::new(s.x, s.y, s.z), w, h).intersects(area) {
                        out.push(id);
                    }
                }
            }
        }
        out
    }

    // Two villagers eat and make a baby that gets the bed.
    fn villager_breed(&mut self, a: i32, b: i32, bed: Option<[i32; 3]>) {
        if a == b {
            return;
        }
        // Safe because the commit phase runs alone and the two ids differ.
        let (Some(va), Some(vb)) = (unsafe { self.entities.get_unchecked(a) }, unsafe {
            self.entities.get_unchecked(b)
        }) else {
            return;
        };
        if !va.is_alive() || !vb.is_alive() || !va.villager_can_breed() || !vb.villager_can_breed()
        {
            return;
        }
        let type_of =
            |v: &crate::game::GameEntity| match v.meta.get(vdata::DATA_VILLAGER_DATA.index) {
                Some(MetaValue::VillagerData(d)) => d.kind,
                _ => 2,
            };
        let types = [type_of(va), type_of(vb)];
        let parents = (
            magnetite_entity::entity_events::Who::of(va),
            magnetite_entity::entity_events::Who::of(vb),
        );
        let at = va.pos;
        let dim = va.dim;
        let roll = va.rng.next_double();
        if let Some(brain) = va.villager_brain_mut() {
            brain.eat_and_digest();
        }
        if let Some(brain) = vb.villager_brain_mut() {
            brain.eat_and_digest();
        }
        let bed = bed.filter(|p| self.dims.cur.pois.take(*p));
        let Some(bed) = bed else {
            self.entity_event(b, 13);
            self.entity_event(a, 13);
            return;
        };
        let Some(kind) = magnetite_data::entities::by_name("minecraft:villager") else {
            return;
        };
        let Some(child) = new_mob(0, kind, at, entity_rng()) else {
            return;
        };
        // Paper asks the breed event.
        let Some(mut child) = villager_birth(child, parents, dim) else {
            self.dims.cur.pois.release(bed);
            return;
        };
        if let Some(v) = self.entities.get_mut(a) {
            v.apply_age(6000);
        }
        if let Some(v) = self.entities.get_mut(b) {
            v.apply_age(6000);
        }
        let biome = crate::world_tick::biome_at(
            &self.chunks,
            [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)],
        )
        .map_or("minecraft:plains", |b| b.name.as_str());
        let kind_of = if roll < 0.5 {
            magnetite_data::registries::VILLAGER_TYPE
                .id(crate::villagers::type_of_biome(biome))
                .map_or(types[0], |i| i as i32)
        } else if roll < 0.75 {
            types[0]
        } else {
            types[1]
        };
        child.meta.set(
            vdata::DATA_VILLAGER_DATA.index,
            MetaValue::VillagerData(VillagerData {
                kind: kind_of,
                profession: magnetite_data::registries::VILLAGER_PROFESSION
                    .id("none")
                    .unwrap_or(0) as i32,
                level: 1,
            }),
        );
        child.meta.set(
            vdata::DATA_VILLAGER_DATA_FINALIZED.index,
            MetaValue::Boolean(true),
        );
        child.yaw = 0.0;
        child.head_yaw = 0.0;
        child.body_yaw = 0.0;
        child.apply_age(-24000);
        child.dim = dim;
        child.villager_claimed(HOME, bed);
        let id = self.add_entity(spawned(child));
        self.entity_event(id, 12);
    }

    /// Villagers around one agree on an iron golem and summon it.
    pub(crate) fn summon_golem(&mut self, villager: i32, needed: usize) {
        let now = self.world.game_time;
        let Some(v) = self.entities.get(villager) else {
            return;
        };
        if !v.is_alive() || !v.wants_golem(now) {
            return;
        }
        let area = v.bbox().inflate(10.0, 10.0, 10.0);
        let start = [
            mth::floor(v.pos.x),
            mth::floor(v.pos.y),
            mth::floor(v.pos.z),
        ];
        let near = self.villagers_in(&area);
        let agree = near
            .iter()
            .filter(|id| self.entities.get(**id).is_some_and(|e| e.wants_golem(now)))
            .take(5)
            .count();
        if agree < needed {
            return;
        }
        if self.spawn_golem(start) {
            for id in near {
                if let Some(e) = self.entities.get_mut(id) {
                    e.villager_note(Note::GolemSeen);
                }
            }
        }
    }

    // Tries spots around a block for an iron golem.
    fn spawn_golem(&mut self, start: [i32; 3]) -> bool {
        let Some(kind) = magnetite_data::entities::by_name("minecraft:iron_golem") else {
            return false;
        };
        let mut rng: Rng = entity_rng();
        let info = self.world_info();
        for _ in 0..10 {
            let dx = rng.int_between(-8, 8);
            let dz = rng.int_between(-8, 8);
            let mut p = [start[0] + dx, start[1] + 6, start[2] + dz];
            if info.outside_border(p) {
                continue;
            }
            let mut above = self.bs(p);
            let mut found = None;
            for _ in (-6..=6).rev() {
                p[1] -= 1;
                let here = self.bs(p);
                if golem_floor(here, above) {
                    found = Some([p[0], p[1] + 1, p[2]]);
                    break;
                }
                above = here;
            }
            let Some(at) = found else {
                continue;
            };
            let fits = empty_spawn_block(self.bs(at), false)
                && (1..3).all(|dy| empty_spawn_block(self.bs([at[0], at[1] + dy, at[2]]), true));
            if !fits {
                continue;
            }
            match pre_spawn(kind.name, at, SpawnReason::VillageDefense, None) {
                PreSpawn::Try => {}
                PreSpawn::Cancelled => continue,
                PreSpawn::Abort => return false,
            }
            let pos = Vec3::new(at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5);
            if let Some(mut golem) = new_mob(0, kind, pos, entity_rng()) {
                golem.birth.reason = SpawnReason::VillageDefense;
                let id = self.add_entity(spawned(golem));
                return self.entities.get(id).is_some();
            }
        }
        false
    }
}

type Parents = (
    magnetite_entity::entity_events::Who<'static>,
    magnetite_entity::entity_events::Who<'static>,
);

// The breed and spawn events of a villager baby. None when it is not born.
fn villager_birth(mut child: Fresh, parents: Parents, dim: u8) -> Option<Fresh> {
    use magnetite_entity::life_events;
    if life_events::listening_breed_tame() {
        let empty = magnetite_protocol::types::ItemStack::empty();
        let (c, exp) = fresh::show(Some(dim), child, |kid| {
            let kid = magnetite_entity::entity_events::Who::named(kid);
            life_events::breed(kid, parents.0, parents.1, None, &empty, 0)
        })?;
        exp?;
        child = c;
    }
    let reason = SpawnReason::Breeding;
    crate::plugin_events::spawn(child, reason, Some(dim))
}

#[cfg(test)]
mod tests {
    use crate::entities::{LeaseView, TileOut};
    use crate::game::test_server::{TestServer, on_tile};
    use magnetite_entity::{Level, Vec3};
    use magnetite_world::ChunkPos;
    use std::sync::Mutex;

    // Clicks the villager and opens its trading screen when it offers one.
    fn click(s: &mut TestServer, pid: i32, vid: i32) -> bool {
        let opened = Mutex::new(false);
        on_tile(s, pid, &|lease, shared| {
            // Safe because the test runs this one tile alone.
            let p = unsafe { shared.entities.get_unchecked(pid) }.expect("player");
            let mut out = TileOut::new(2, lease.tile());
            let done = crate::mobs::interact(lease, shared, p, vid, &mut out.effects);
            if let Some(m) = done.and_then(|c| c.open) {
                let mut ctx = crate::packets::PlayerCtx {
                    lease,
                    shared,
                    id: pid,
                    player: p,
                    out: &mut out,
                };
                crate::containers::show_trades(&mut ctx, m);
                *opened.lock().unwrap() = true;
            }
        });
        opened.into_inner().unwrap()
    }

    // The menu tick of the player.
    fn menu_tick(s: &mut TestServer, pid: i32) -> Option<i32> {
        let shown = Mutex::new(None);
        on_tile(s, pid, &|lease, shared| {
            // Safe because the test runs this one tile alone.
            let p = unsafe { shared.entities.get_unchecked(pid) }.expect("player");
            let mut out = TileOut::new(2, lease.tile());
            let mut ctx = crate::packets::PlayerCtx {
                lease,
                shared,
                id: pid,
                player: p,
                out: &mut out,
            };
            crate::containers::tick_player(&mut ctx);
            let merchant = ctx.player.player().and_then(|sim| sim.menus.merchant());
            *shown.lock().unwrap() = merchant;
            let view = LeaseView::new(ctx.lease, shared);
            assert_eq!(
                view.merchant_of(pid),
                merchant,
                "villagers see the open screen"
            );
        });
        shown.into_inner().unwrap()
    }

    #[test]
    fn golems_never_spawn_on_ice_of_any_kind() {
        let block = |n: &str| magnetite_data::blocks::default_state(n).expect("block");
        let air = block("air");
        assert!(super::golem_floor(block("stone"), air));
        for ice in ["ice", "frosted_ice", "brittle_ice"] {
            assert!(!super::golem_floor(block(ice), air), "{ice}");
        }
    }

    #[test]
    fn villagers_without_trades_shake_their_heads() {
        use magnetite_data::entity_data::abstract_villager::DATA_UNHAPPY_COUNTER;
        use magnetite_protocol::types::MetaValue;
        let mut s = TestServer::new("villager-unhappy");
        s.join(0, 1, false);
        s.ingest();
        for x in -3..=3 {
            for z in -3..=3 {
                s.game.ensure_chunk(ChunkPos::new(x, z));
            }
        }
        let pid = *s.game.views.keys().next().expect("player");
        let at = s.game.ent(pid).expect("player").pos;
        let talked = magnetite_data::registries::CUSTOM_STAT.id("minecraft:talked_to_villager");
        let talks = |s: &TestServer| {
            let p = s.game.ent(pid).and_then(|e| e.player()).expect("player");
            p.stats
                .get(crate::stats::Kind::Custom, talked.expect("the stat") as i32)
        };
        let unhappy = |s: &TestServer, id: i32| {
            let e = s.game.ent(id).expect("the mob");
            e.meta.get(DATA_UNHAPPY_COUNTER.index) == Some(&MetaValue::Int(40))
        };
        // Columns are the kind and the profession and the age and the head shake and the count.
        for (kind, job, age, shakes, counted) in [
            ("minecraft:villager", "none", 0, true, 1),
            ("minecraft:villager", "farmer", -100, true, 0),
            ("minecraft:wandering_trader", "", 0, false, 1),
        ] {
            let spot = [at.x + 2.0, at.y, at.z];
            let id = s.game.summon(kind, spot).expect("the mob");
            let e = s.game.entities.get_mut(id).expect("the mob");
            if job.is_empty() {
                e.set_offers(Some(Vec::new()));
            } else {
                e.set_profession(job);
            }
            e.mob_mut().expect("a mob").x.age = age;
            let before = talks(&s);
            assert!(!click(&mut s, pid, id), "{kind} {job}");
            assert_eq!(unhappy(&s, id), shakes, "{kind} {job}");
            assert_eq!(talks(&s) - before, counted, "{kind} {job}");
            s.game.remove_entity(id, magnetite_entity::Gone::Quiet);
        }
    }

    #[test]
    fn a_trading_screen_binds_its_villager_until_it_closes() {
        let mut s = TestServer::new("villager-trading");
        s.join(0, 1, false);
        s.ingest();
        for x in -3..=3 {
            for z in -3..=3 {
                s.game.ensure_chunk(ChunkPos::new(x, z));
            }
        }
        let pid = *s.game.views.keys().next().expect("player");
        let at = s.game.entities.get(pid).expect("player").pos;
        let vid = s
            .game
            .summon("minecraft:villager", [at.x + 2.0, at.y, at.z])
            .expect("villager");
        s.game
            .entities
            .get_mut(vid)
            .unwrap()
            .set_profession("farmer");
        // Another player trading holds the villager.
        s.game
            .entities
            .get_mut(vid)
            .unwrap()
            .set_trading_player(Some(pid + 1000));
        assert!(!click(&mut s, pid, vid), "one player trades at a time");
        s.game
            .entities
            .get_mut(vid)
            .unwrap()
            .set_trading_player(None);
        assert!(click(&mut s, pid, vid));
        assert_eq!(
            s.game.entities.get(vid).unwrap().trading_player(),
            Some(pid)
        );
        assert_eq!(menu_tick(&mut s, pid), Some(vid), "open while close by");
        // The screen shuts when the villager stops trading.
        s.game
            .entities
            .get_mut(vid)
            .unwrap()
            .set_trading_player(None);
        assert_eq!(menu_tick(&mut s, pid), None);
        // And when the player walks off.
        assert!(click(&mut s, pid, vid));
        assert_eq!(menu_tick(&mut s, pid), Some(vid));
        s.game.entities.get_mut(pid).unwrap().pos = at + Vec3::new(-8.0, 0.0, 0.0);
        assert_eq!(menu_tick(&mut s, pid), None, "too far to trade");
    }
}
