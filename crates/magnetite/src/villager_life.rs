// The game side of villager brains, point of interest tickets, beds, bells, babies and golems.

use crate::game::Game;
use magnetite_data::entity_data::villager as vdata;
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

fn kind_id(name: &str) -> u32 {
    magnetite_data::entities::by_name(name).map_or(u32::MAX, |k| k.id)
}

fn block_name(state: u32) -> &'static str {
    magnetite_data::blocks::block_of_state(state).map_or("minecraft:air", |b| b.name)
}

// Blocks a summoned golem may stand on, like SpawnUtil LEGACY_IRON_GOLEM.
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

// A block a spawning mob fits in, like NaturalSpawner isValidEmptySpawnBlock.
fn empty_spawn_block(state: u32, check_fluid: bool) -> bool {
    let boxes = magnetite_data::blocks::collision_boxes(state);
    let full = boxes.iter().any(|b| {
        b[0] <= 0.0 && b[1] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0
    });
    let fluid = magnetite_data::blocks::fluid(state) != magnetite_data::blocks::Fluid::None;
    !full && (!check_fluid || !fluid)
}

/// True while a trading screen may stay open, like AbstractVillager stillValid.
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
    // The entity interaction range plus four, like isWithinEntityInteractionRange.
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
            GameOp::DoorOpen { pos, open } => {
                self.with_level(|l| magnetite_block::blocks::set_door_open(l, pos, open));
            }
            GameOp::Harvest { pos, by } => {
                self.with_level(|l| {
                    magnetite_block::destroy_block_by(l, pos, true, Some(by), 512);
                });
            }
            GameOp::RingBell { pos } => {
                self.with_level(|l| {
                    magnetite_block::redstone::ring_bell(l, pos, None);
                });
            }
            GameOp::VillagerBreed { a, b, bed } => self.villager_breed(a, b, bed),
            GameOp::SummonGolem { villager, needed } => {
                self.summon_golem(villager, usize::from(needed))
            }
            _ => {}
        }
    }

    fn entity_event(&mut self, id: i32, event: i8) {
        let packet = Arc::new(
            EntityEvent {
                entity_id: id,
                event,
            }
            .to_bytes(),
        );
        self.apply_effects(vec![Effect::Tracking { id, packet }]);
    }

    // Claims a ticket for a villager memory when one is still free, like PoiManager take.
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
        let info = magnetite_data::entities::by_id(villager);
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
                    if s.kind != villager || !s.alive {
                        continue;
                    }
                    let (w, h) = info.map_or((0.6, 1.95), |k| (k.width, k.height));
                    if Aabb::of_entity(Vec3::new(s.x, s.y, s.z), w, h).intersects(area) {
                        out.push(id);
                    }
                }
            }
        }
        out
    }

    /// A bell rang, villagers that heard it go hide, like BellBlockEntity updateEntities.
    pub(crate) fn bell_heard(&mut self, pos: [i32; 3]) {
        let now = self.world.game_time;
        let c = Vec3::new(
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 0.5,
            pos[2] as f64 + 0.5,
        );
        let area = Aabb::new(c, c).inflate(48.5, 48.5, 48.5);
        for id in self.villagers_in(&area) {
            if let Some(v) = self.entities.get_mut(id)
                && v.pos.distance_sqr(c) < 32.0 * 32.0
            {
                v.villager_note(Note::Bell(now));
            }
        }
    }

    // Two villagers eat and make a baby that gets the bed, like VillagerMakeLove tryToGiveBirth.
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
        let Some(mut child) = new_mob(0, kind, at, entity_rng()) else {
            return;
        };
        // Paper asks the breed event, then the spawn event, and a cancel frees the bed.
        if !villager_birth_allowed(parents, at, dim) {
            self.dims.cur.pois.release(bed);
            return;
        }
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

    /// Villagers around one agree on an iron golem and summon it, like spawnGolemIfNeeded.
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

    // Tries spots around a block for an iron golem, like SpawnUtil trySpawnMob.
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
            let pos = Vec3::new(at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5);
            if let Some(golem) = new_mob(0, kind, pos, entity_rng()) {
                self.add_entity(spawned(golem));
                return true;
            }
        }
        false
    }
}

type Parents = (
    magnetite_entity::entity_events::Who<'static>,
    magnetite_entity::entity_events::Who<'static>,
);

// The breed and spawn events of a villager baby, true when both let it be born.
fn villager_birth_allowed(parents: Parents, at: Vec3, dim: u8) -> bool {
    use magnetite_entity::life_events;
    if life_events::listening_breed_tame() {
        let kid = magnetite_entity::entity_events::Who {
            id: -1,
            kind: "minecraft:villager",
            pos: at.to_array(),
        };
        let empty = magnetite_protocol::types::ItemStack::empty();
        if life_events::breed(kid, parents.0, parents.1, None, &empty, 0).is_none() {
            return false;
        }
    }
    !crate::plugin_events::spawn(
        "minecraft:villager",
        at.to_array(),
        crate::plugin_events::reason::BREEDING,
        Some(dim),
    )
}

#[cfg(test)]
mod tests {
    use crate::entities::{LeaseView, TileOut};
    use crate::game::Shared;
    use crate::game::test_server::TestServer;
    use magnetite_entity::{Level, Vec3};
    use magnetite_lattice::{TileLease, TilePos};
    use magnetite_text::Component;
    use magnetite_world::ChunkPos;
    use std::sync::Mutex;

    // Runs work on the tile of a player with a lease, like the player stage.
    fn on_tile(s: &mut TestServer, pid: i32, f: &(dyn Fn(&mut TileLease<'_>, &Shared<'_>) + Sync)) {
        let world = s.game.world_info();
        let g = &mut s.game;
        let at = g.entities.get(pid).expect("player").pos;
        let tile = TilePos::of_chunk(ChunkPos::new(
            at.x.floor() as i32 >> 4,
            at.z.floor() as i32 >> 4,
        ));
        let shared = Shared {
            entities: &g.entities,
            tick: g.tick,
            chat_in: &g.chat_in,
            commands: &g.commands,
            suggestions: &g.suggestions,
            bridge: g.bridge.as_ref(),
            lending: &g.lending,
            out: &g.tile_out,
            world,
            spawn: &g.mob_spawn,
            lists: &g.lists,
            sim: &g.sim_set,
            pois: &g.dims.cur.pois,
            scoreboard: &g.world.cmd.scoreboard,
        };
        let tiles = g.lattice.colorize([tile]);
        g.lattice
            .run_stage(&mut g.chunks, &tiles, |lease| f(lease, &shared));
    }

    // Clicks the villager and opens its trading screen when it offers one.
    fn click(s: &mut TestServer, pid: i32, vid: i32) -> bool {
        let opened = Mutex::new(false);
        on_tile(s, pid, &|lease, shared| {
            // Safe because the test runs this one tile alone.
            let p = unsafe { shared.entities.get_unchecked(pid) }.expect("player");
            let mut out = TileOut::new(2, lease.tile());
            if let Some(m) = crate::mobs::interact(lease, shared, p, vid, &mut out.effects) {
                let mut ctx = crate::packets::PlayerCtx {
                    lease,
                    shared,
                    id: pid,
                    player: p,
                    out: &mut out,
                };
                let title = Component::text(m.title);
                crate::containers::open_merchant(&mut ctx, m.id, title, m.offers, m.level, m.xp);
                *opened.lock().unwrap() = true;
            }
        });
        opened.into_inner().unwrap()
    }

    // The menu tick of the player, then the merchant its screen shows.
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
