use crate::game::{GameEntity, Shared};
use crate::herds::may_carry;
use crate::tick_detail::{Clock, Part};
use magnetite_data::blocks::default_state;
use magnetite_data::entities::{self, EntityTypeInfo};
use magnetite_entity::Gone;
use magnetite_entity::push::{Touch, any_exempt};
use magnetite_entity::{
    Aabb, BlockView, Body, Effect, Level, NearEntity, NearPlayer, PLAYER_ATTACK_RANGE, PubState,
    Shooter, Sleeper, Store, Vec3, is_living_kind, mth, pickup_area, player_type, try_merge,
};
use magnetite_lattice::{TileLease, TilePos};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{SetPlayerInventory, TakeItemEntity};
use magnetite_world::{Chunk, ChunkPos};
use std::cell::OnceCell;
use std::sync::{Arc, OnceLock};

/// Work one tile produced in a parallel stage.
pub(crate) struct TileOut {
    /// Stage number and tile.
    pub order: (u8, TilePos),
    /// Spawns, removals, packets and sounds.
    pub effects: Vec<Effect>,
    /// Entities that left the lease and need a new chunk.
    pub rehome: Vec<i32>,
    /// Block changes and their side effects.
    pub blocks: crate::blocks::BlockOut,
}

impl TileOut {
    pub fn new(stage: u8, tile: TilePos) -> Self {
        Self {
            order: (stage, tile),
            effects: Vec::new(),
            rehome: Vec::new(),
            blocks: crate::blocks::BlockOut::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.effects.is_empty() && self.rehome.is_empty() && self.blocks.is_empty()
    }
}

// Unloaded or foreign chunks read as an invisible wall so nothing walks into them.
fn wall() -> u32 {
    static S: OnceLock<u32> = OnceLock::new();
    *S.get_or_init(|| default_state("barrier").expect("barrier block"))
}

fn item_type() -> &'static EntityTypeInfo {
    static T: OnceLock<&'static EntityTypeInfo> = OnceLock::new();
    T.get_or_init(|| entities::by_name("minecraft:item").expect("item type"))
}

fn state_pos(s: &PubState) -> Vec3 {
    Vec3::new(s.x, s.y, s.z)
}

impl Shared<'_> {
    /// The published state of an entity of this world.
    pub(crate) fn state(&self, id: i32) -> Option<PubState> {
        let s = self.entities.published(id)?.read();
        (s.dim == self.world.dim).then_some(s)
    }

    /// The published state of an entity in a chunk of a lease.
    pub(crate) fn state_in(&self, lease: &TileLease<'_>, id: i32) -> Option<PubState> {
        self.state(id)
            .filter(|s| lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)))
    }
}

/// The world as an entity sees it during a stage.
pub(crate) struct LeaseView<'a, 'l> {
    pub lease: &'a TileLease<'l>,
    pub entities: &'a Store<GameEntity>,
    pub tick: u64,
    pub world: crate::blocks::WorldInfo,
    pub pois: &'a crate::poi::PoiIndex,
    /// Shulker boxes that are not closed.
    lids: &'a crate::box_lids::Lids,
    /// Level random of the tile in the entity stage.
    pub rng: Option<&'a std::cell::RefCell<magnetite_entity::Rng>>,
    /// Teams of the scoreboard.
    pub teams: &'a magnetite_command::score::Scoreboard,
    /// The bodies of ender dragons.
    dragons: &'a crate::dragons::Dragons,
    /// Living players of the lease kept for the whole stage.
    players: Option<&'a OnceCell<Vec<NearPlayer>>>,
    /// Players that keep mobs around.
    spawn: &'a crate::spawning::SpawnState,
    /// Every player of the server.
    host: &'a crate::host::GameHost,
}

impl<'a, 'l> LeaseView<'a, 'l> {
    pub fn new(lease: &'a TileLease<'l>, shared: &'a Shared<'_>) -> Self {
        Self {
            lease,
            entities: shared.entities,
            tick: shared.tick,
            world: shared.world,
            pois: shared.pois,
            lids: shared.lids,
            rng: None,
            teams: shared.scoreboard,
            dragons: shared.dragons,
            players: None,
            spawn: shared.spawn,
            host: shared.host,
        }
    }

    /// The view that looks its players up once.
    pub fn with_players(mut self, players: &'a OnceCell<Vec<NearPlayer>>) -> Self {
        self.players = Some(players);
        self
    }

    /// The view with a level random.
    pub fn with_rng(mut self, rng: &'a std::cell::RefCell<magnetite_entity::Rng>) -> Self {
        self.rng = Some(rng);
        self
    }

    /// Ids listed in loaded lease chunks near an area.
    pub fn ids_near(&self, area: &Aabb, out: &mut Vec<i32>) {
        out.clear();
        let x0 = mth::floor(area.min.x - 2.0) >> 4;
        let x1 = mth::floor(area.max.x + 2.0) >> 4;
        let z0 = mth::floor(area.min.z - 2.0) >> 4;
        let z1 = mth::floor(area.max.z + 2.0) >> 4;
        for cx in x0..=x1 {
            for cz in z0..=z1 {
                if let Ok(Some(c)) = self.lease.chunk(ChunkPos::new(cx, cz)) {
                    out.extend_from_slice(&c.entities);
                }
            }
        }
    }

    // Living players in every chunk of the lease.
    fn lease_players(&self) -> Vec<NearPlayer> {
        let mut out = Vec::new();
        for pos in self.lease.tile().lease_chunks() {
            if let Ok(Some(c)) = self.lease.chunk(pos) {
                out.extend(c.entities.iter().filter_map(|&id| self.seen_player(id)));
            }
        }
        out
    }

    // A living player that is no spectator.
    fn seen_player(&self, id: i32) -> Option<NearPlayer> {
        self.state(id)
            .filter(|s| s.kind == player_type().id && s.alive && !self.spectator(id))
            .map(|s| self.near_player(id, &s))
    }

    // A player in a chunk of the lease.
    fn player_near(&self, id: i32) -> Option<&GameEntity> {
        let s = self.state(id)?;
        if !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return None;
        }
        // Safe because players in covered chunks are not changed during the entity stage.
        unsafe { self.entities.get_shared(id) }.filter(|e| e.is_player())
    }

    pub(crate) fn state(&self, id: i32) -> Option<PubState> {
        let s = self.entities.published(id).map(|p| p.read())?;
        // Entities of other worlds may stand at the same place.
        (s.dim == self.world.dim).then_some(s)
    }

    fn near_entity(&self, id: i32) -> Option<NearEntity> {
        let Some(s) = self.state(id) else {
            return self.dragons.near(id);
        };
        let is_player = s.kind == player_type().id;
        let covered = self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z));
        let (mut love, mut adult, mut attackable) = (false, true, true);
        if covered
            // Safe because entities in covered chunks are only read in this stage.
            && let Some(e) = unsafe { self.entities.get_shared(id) }
            && let Some(m) = e.mob()
        {
            // A wolf that sits does not take part.
            let sits = m.x.name == "wolf" && e.is_sitting();
            love = m.x.love > 0 && !sits;
            adult = m.x.age >= 0;
            attackable = !m.invulnerable;
        }
        Some(NearEntity {
            id,
            kind: s.kind,
            size: s.size,
            pos: state_pos(&s),
            alive: s.alive,
            attackable: attackable && (!is_player || self.attackable(id, &s)),
            is_player,
            love,
            adult,
        })
    }

    // The lowest vehicle under an entity.
    fn ride_root(&self, id: i32) -> i32 {
        let mut at = id;
        for _ in 0..32 {
            let covered = self
                .state(at)
                .is_some_and(|s| self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)));
            if !covered {
                break;
            }
            // Safe because entities in covered chunks are only read in this stage.
            match unsafe { self.entities.get_shared(at) }.and_then(|e| e.vehicle) {
                Some(v) => at = v,
                None => break,
            }
        }
        at
    }

    fn near_player(&self, id: i32, s: &PubState) -> NearPlayer {
        NearPlayer {
            id,
            pos: state_pos(s),
            eye_height: f64::from(s.size.eye),
            attackable: self.attackable(id, s),
        }
    }

    // Creative and spectator players are not valid targets for hostile mobs.
    fn attackable(&self, id: i32, s: &PubState) -> bool {
        if !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return true;
        }
        // Safe because players in covered chunks are not changed during the entity stage.
        unsafe { self.entities.get_shared(id) }
            .and_then(|e| e.player())
            .is_none_or(|p| {
                matches!(
                    p.game_mode,
                    magnetite_command::GameMode::Survival | magnetite_command::GameMode::Adventure
                )
            })
    }

    // An entity in a chunk this lease covers.
    pub(crate) fn covered_entity(&self, id: i32) -> Option<&GameEntity> {
        let s = self.state(id)?;
        if !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return None;
        }
        // Safe because entities in covered chunks are only read in this stage.
        unsafe { self.entities.get_shared(id) }
    }

    /// Raw sky light at a block.
    pub fn sky_light(&self, x: i32, y: i32, z: i32) -> i32 {
        self.chunk_light(x, y, z).map_or(0, |l| l.0)
    }

    /// Block light at a block.
    pub fn block_light(&self, x: i32, y: i32, z: i32) -> i32 {
        self.chunk_light(x, y, z).map_or(0, |l| l.1)
    }

    fn chunk_light(&self, x: i32, y: i32, z: i32) -> Option<(i32, i32)> {
        let c = self.lease.chunk(ChunkPos::new(x >> 4, z >> 4)).ok()??;
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        Some((
            c.light.sky_at(lx, y, lz) as i32,
            c.light.block_at(lx, y, lz) as i32,
        ))
    }

    // Visits the entities of the chunks around an area.
    fn each_near(&self, area: &Aabb, mut visit: impl FnMut(i32, &PubState)) {
        self.chunks_near(area, |c| {
            for &id in &c.entities {
                if let Some(s) = self.state(id) {
                    visit(id, &s);
                }
            }
        });
    }

    // Visits the chunks whose entities may reach into an area.
    fn chunks_near(&self, area: &Aabb, mut visit: impl FnMut(&Chunk)) {
        let cells = |lo: f64, hi: f64| mth::floor(lo - 2.0) >> 4..=mth::floor(hi + 2.0) >> 4;
        for cx in cells(area.min.x, area.max.x) {
            for cz in cells(area.min.z, area.max.z) {
                if let Ok(Some(c)) = self.lease.chunk(ChunkPos::new(cx, cz)) {
                    visit(c);
                }
            }
        }
    }

    // True where a true or false environment attribute holds at a position.
    fn attribute_holds(&self, attr: usize, pos: Vec3) -> bool {
        let biome_at = |p: [i32; 3]| {
            let c = self
                .lease
                .chunk(ChunkPos::new(p[0] >> 4, p[2] >> 4))
                .ok()??;
            crate::spawning::original::chunk_biome(c, p)
        };
        let at = pos.to_array();
        crate::environment::flag_at(self.world.dim, attr, at, self.world.moment(), &biome_at)
    }
}

/// How bright a light level looks in a world.
pub(crate) fn brightness_of(dim: u8, light: i32) -> f32 {
    let v = light as f32 / 15.0;
    let curved = v / (4.0 - 3.0 * v);
    let ambient = magnetite_data::dims::type_of(dim).json["ambient_light"]
        .as_f64()
        .unwrap_or(0.0) as f32;
    ambient + (1.0 - ambient) * curved
}

/// The attribute that lets monsters burn.
pub(crate) fn burn_attribute() -> Option<usize> {
    static ATTR: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    *ATTR.get_or_init(|| crate::environment::attribute_index("gameplay/monsters_burn"))
}

/// With more solid entities than this the chunks around are searched.
const FEW: usize = 32;

impl BlockView for LeaseView<'_, '_> {
    fn solids(&self, area: &Aabb, who: &magnetite_entity::Shaper, out: &mut Vec<Aabb>) {
        self.lids.boxes(area, out);
        let all = self.entities.solid();
        if !who.vessel && all.is_empty() {
            return;
        }
        let ghast = entities::by_id(who.kind).is_some_and(|k| k.name == "minecraft:happy_ghast");
        let mut add = |id: i32, s: &PubState| {
            let c = s.contact;
            let crew = who.vehicle.is_some() && who.vehicle == c.vehicle;
            let together = who.vehicle == Some(id) || c.vehicle == Some(who.id) || crew;
            let herd = ghast && c.carries && s.kind == who.kind;
            let stops = c.solid || herd || who.vessel && c.pushable;
            if id != who.id && stops && !together && s.bbox().intersects(area) {
                out.push(s.bbox());
            }
        };
        if !who.vessel && all.len() <= FEW {
            for &id in all {
                if let Some(s) = self.state(id) {
                    add(id, &s);
                }
            }
            return;
        }
        self.each_near(area, add);
    }

    fn border(&self) -> Option<magnetite_entity::Edges> {
        self.world.edges()
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        match self.lease.chunk(ChunkPos::new(x >> 4, z >> 4)) {
            Ok(Some(c)) => c.block((x & 15) as usize, y, (z & 15) as usize),
            _ => wall(),
        }
    }
}

impl Level for LeaseView<'_, '_> {
    fn tick(&self) -> u64 {
        self.tick
    }

    fn pois_in_range(&self, tag: &str, center: [i32; 3], radius: i32) -> Option<Vec<[i32; 3]>> {
        let wanted = |t: &magnetite_data::poi::PoiType| {
            magnetite_command::cond::in_tag("point_of_interest_type", tag, &t.name)
        };
        Some(
            self.pois
                .in_range(wanted, center, radius)
                .into_iter()
                .map(|r| r.pos)
                .collect(),
        )
    }

    fn pois_near(&self, center: [i32; 3], radius: i32, out: &mut Vec<magnetite_entity::PoiHit>) {
        out.extend(
            self.pois
                .in_range(|_| true, center, radius)
                .into_iter()
                .map(|r| magnetite_entity::PoiHit {
                    pos: r.pos,
                    kind: r.kind,
                    free: r.free_tickets,
                }),
        );
    }

    fn poi_at(&self, pos: [i32; 3]) -> Option<magnetite_entity::PoiHit> {
        self.pois.at(pos).map(|r| magnetite_entity::PoiHit {
            pos: r.pos,
            kind: r.kind,
            free: r.free_tickets,
        })
    }

    fn village_points(&self, center: [i32; 3], radius: i32, out: &mut Vec<[i32; 3]>) {
        self.pois.village_points(center, radius, out);
    }

    fn sea_level(&self) -> i32 {
        self.world.sea
    }

    fn village_sections(&self, center: [i32; 3], radius: i32, out: &mut Vec<[i32; 3]>) {
        self.pois.village_sections(center, radius, out);
    }

    fn day_time(&self) -> i64 {
        self.world.day_time
    }

    fn raider(&self, id: i32) -> Option<magnetite_entity::RaiderFacts> {
        let s = self.state(id)?;
        if !s.alive || !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return None;
        }
        // Safe because entities in covered chunks are only read in this stage.
        unsafe { self.entities.get_shared(id) }?.raider_facts()
    }

    fn walk_height(&self, x: i32, z: i32) -> Option<i32> {
        let chunk = self.lease.chunk(ChunkPos::new(x >> 4, z >> 4)).ok()??;
        let map = "motion_blocking_no_leaves";
        Some(crate::cmd_host::column_height(chunk, map, x, z))
    }

    fn raid_at(&self, pos: [i32; 3]) -> Option<magnetite_entity::RaidFacts> {
        let d2 = |c: [i32; 3]| (0..3).map(|i| i64::from(c[i] - pos[i]).pow(2)).sum::<i64>();
        self.world
            .raids
            .iter()
            .flatten()
            .filter(|(c, _)| d2(*c) < 9216)
            .min_by_key(|(c, _)| d2(*c))
            .map(|(_, f)| *f)
    }

    fn suffocates(&self, state: u32) -> bool {
        crate::host_level::suffocating(state)
    }

    fn mob_griefing(&self) -> bool {
        self.world.rules.is_none_or(|r| r.mob_griefing)
    }

    fn mob_drops(&self) -> bool {
        self.world.rules.is_none_or(|r| r.mob_drops)
    }

    fn universal_anger(&self) -> bool {
        self.world.rules.is_some_and(|r| r.universal_anger)
    }

    fn villager(&self, id: i32) -> Option<magnetite_entity::mob::brain::VillagerFacts> {
        let s = self.state(id)?;
        if !s.alive || !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return None;
        }
        // Safe because covered chunks are only read in this stage and brains ask about others.
        unsafe { self.entities.get_shared(id) }?.villager_facts(self.world.game_time)
    }

    fn can_harm_player(&self, attacker: i32, victim: i32) -> bool {
        crate::combat::can_harm_ids(Some(self.teams), attacker, victim)
    }

    fn most_touching(&self, area: &Aabb) -> usize {
        let mut most = 0;
        self.chunks_near(area, |c| most += c.entities.len());
        most
    }

    fn touching(&self, area: &Aabb, me: i32, out: &mut Vec<Touch>) {
        self.each_near(area, |id, s| {
            let touches = s.contact.pushes || s.contact.pushable;
            if id != me && touches && s.bbox().intersects(area) {
                out.push(Touch {
                    id,
                    kind: s.kind,
                    pos: state_pos(s),
                    size: s.size,
                    contact: s.contact,
                });
            }
        });
    }

    fn may_push(&self, a: i32, b: i32) -> bool {
        let exempt = any_exempt();
        if !exempt && self.teams.teams.values().all(|t| t.collision == 0) {
            return true;
        }
        match (self.covered_entity(a), self.covered_entity(b)) {
            (Some(a), Some(b)) => {
                let willing = !exempt || a.collides_with(b) && b.collides_with(a);
                willing && crate::combat::teams_push(self.teams, a, b)
            }
            _ => true,
        }
    }

    fn max_cramming(&self) -> i32 {
        self.world.rules.map_or(24, |r| r.max_cramming)
    }

    fn teamed(&self, id: i32) -> bool {
        self.covered_entity(id)
            .is_some_and(|e| crate::combat::teamed(self.teams, e))
    }

    fn teams_allow(&self, a: i32, b: i32) -> bool {
        match (self.covered_entity(a), self.covered_entity(b)) {
            (Some(a), Some(b)) => crate::combat::teams_allow(self.teams, a, b),
            _ => true,
        }
    }

    fn trader_stay(&self, id: i32) -> Option<i32> {
        self.covered_entity(id)?.trader_stay()
    }

    fn spectator(&self, id: i32) -> bool {
        self.covered_entity(id)
            .and_then(|e| e.player())
            .is_some_and(|p| p.game_mode == magnetite_command::GameMode::Spectator)
    }

    fn traveller(&self, id: i32) -> Option<magnetite_entity::mob::herd::Traveller> {
        let e = self.covered_entity(id).filter(|e| e.is_alive())?;
        Some(e.traveller())
    }

    fn carries_parrots(&self, id: i32) -> bool {
        self.covered_entity(id).is_some_and(may_carry)
    }

    fn sleeper(&self, player: i32) -> Option<Sleeper> {
        let state = &self.covered_entity(player)?.player()?.survival;
        Some(Sleeper {
            asleep: state.sleeping.is_some(),
            ticks: state.sleep_ticks,
        })
    }

    fn merchant_of(&self, player: i32) -> Option<i32> {
        self.covered_entity(player)?.player()?.menus.merchant()
    }

    fn containers_near(
        &self,
        center: [i32; 3],
        h: i32,
        v: i32,
        out: &mut Vec<magnetite_entity::ContainerFacts>,
    ) {
        crate::mob_gear::containers_near(self.lease, self.world.dim, center, h, v, out);
    }

    fn container_at(&self, pos: [i32; 3]) -> Option<magnetite_entity::ContainerFacts> {
        crate::mob_gear::container_at(self.lease, self.world.dim, pos)
    }

    fn container_holds(&self, pos: [i32; 3], item: Option<i32>) -> bool {
        crate::mob_gear::container_holds(self.lease, pos, item)
    }

    fn hive_full(&self, pos: [i32; 3]) -> Option<bool> {
        let c = self
            .lease
            .chunk(ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
            .ok()
            .flatten()?;
        let be = c
            .block_entities
            .get(&magnetite_world::local_key(pos[0], pos[1], pos[2]))?;
        Some(crate::hives::bees_of(be).len() >= crate::hives::most_bees(be))
    }

    fn game_time(&self) -> i64 {
        self.world.game_time
    }

    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.nearest_player_where(pos, range, &|_| true)
    }

    fn nearest_player_where(
        &self,
        pos: Vec3,
        range: f64,
        test: &dyn Fn(&NearPlayer) -> bool,
    ) -> Option<NearPlayer> {
        let mut best: Option<(NearPlayer, f64)> = None;
        let mut look = |p: NearPlayer| {
            let d = p.pos.distance_sqr(pos);
            if d <= range * range && best.is_none_or(|(_, bd)| d < bd) && test(&p) {
                best = Some((p, d));
            }
        };
        if let Some(kept) = self.players {
            let all = kept.get_or_init(|| self.lease_players());
            all.iter().copied().for_each(look);
        } else {
            let mut ids = Vec::new();
            self.ids_near(&Aabb::new(pos, pos).inflate(range, range, range), &mut ids);
            for p in ids.into_iter().filter_map(|id| self.seen_player(id)) {
                look(p);
            }
        }
        best.map(|(p, _)| p)
    }

    fn fights(&self, id: i32) -> Option<magnetite_entity::Fights> {
        let e = self.covered_entity(id)?;
        let Some(p) = e.player() else {
            return e.fights();
        };
        let st = &p.survival;
        let living = |id: i32| self.state(id).is_some_and(|s| is_living_kind(s.kind));
        Some(magnetite_entity::Fights {
            hurt: st.combat.last().map(|c| (c.src, c.tick)),
            hurt_by: st.combat.iter().rev().find_map(|c| {
                let by = c.src.attacker.filter(|&a| living(a))?;
                (!c.src.is("minecraft:no_anger")).then_some((by, c.tick))
            }),
            victim: st.last_victim,
            target: None,
        })
    }

    fn allied(&self, a: i32, b: i32) -> bool {
        match (self.covered_entity(a), self.covered_entity(b)) {
            (Some(a), Some(b)) => crate::combat::allied(Some(self.teams), a, b),
            _ => false,
        }
    }

    fn owner_of(&self, id: i32) -> Option<uuid::Uuid> {
        self.covered_entity(id)?.owner_uuid()
    }

    fn reputation(&self, villager: i32, player: i32) -> i32 {
        let of = self.covered_entity(player).map(|p| p.uuid);
        of.zip(self.covered_entity(villager))
            .map_or(0, |(p, v)| v.villager_reputation(p))
    }

    fn player(&self, id: i32) -> Option<NearPlayer> {
        let s = self.state(id)?;
        let covered = self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z));
        (s.kind == player_type().id && s.alive && covered).then(|| self.near_player(id, &s))
    }

    fn items_near(&self, area: &Aabb, out: &mut Vec<(i32, Vec3, i32)>) {
        let mut ids = Vec::new();
        self.ids_near(area, &mut ids);
        let item = item_type().id;
        for id in ids {
            let Some(s) = self.state(id) else {
                continue;
            };
            if s.kind != item || !s.alive || !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z))
            {
                continue;
            }
            // Safe because entities in covered chunks are only read in this stage.
            if let Some(d) = unsafe { self.entities.get_shared(id) }.and_then(|e| e.item()) {
                out.push((id, state_pos(&s), d.stack.item));
            }
        }
    }

    fn item_stack(&self, id: i32) -> Option<magnetite_protocol::types::ItemStack> {
        let s = self.state(id)?;
        if s.kind != item_type().id || !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return None;
        }
        // Safe because entities in covered chunks are only read in this stage.
        let e = unsafe { self.entities.get_shared(id) }?;
        e.item().map(|d| d.stack.clone())
    }

    fn seen_item(&self, id: i32) -> Option<magnetite_entity::SeenItem> {
        let s = self.state(id)?;
        if s.kind != item_type().id
            || !s.alive
            || !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z))
        {
            return None;
        }
        // Safe because entities in covered chunks are only read in this stage.
        let e = unsafe { self.entities.get_shared(id) }?;
        e.item().map(|d| magnetite_entity::SeenItem {
            pos: state_pos(&s),
            stack: d.stack.clone(),
            waits: d.pickup_delay > 0,
            in_water: e.in_water,
            thrower: d.thrower,
        })
    }

    fn claim_item(&self, id: i32) -> bool {
        let near = |s: &PubState| self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z));
        if !self.state(id).is_some_and(|s| near(&s)) {
            return false;
        }
        // Safe because the item is in this lease and is not the mob being ticked.
        let item = unsafe { self.entities.get_unchecked(id) };
        let Some(e) = item.filter(|e| !e.removed && e.item().is_some()) else {
            return false;
        };
        e.removed = true;
        if let Some(p) = self.entities.published(id) {
            p.publish(&e.pub_state());
        }
        true
    }

    fn wears_gold(&self, id: i32) -> bool {
        // Safe because players in covered chunks are not changed during the entity stage.
        unsafe { self.entities.get_shared(id) }
            .and_then(|e| e.player())
            .is_some_and(|p| {
                (36..40).any(|i| {
                    let s = &p.inventory.slots[i];
                    !s.is_empty()
                        && magnetite_entity::item_info::item_name(s.item).starts_with("golden_")
                })
            })
    }

    fn loot_party(&self, id: i32) -> Option<magnetite_entity::loot::KillerGear> {
        // Safe because players in covered chunks are not changed during the entity stage.
        unsafe { self.entities.get_shared(id) }
            .filter(|e| e.is_player())
            .map(crate::cmd_host::killer_gear)
    }

    fn quiet(&self, id: i32) -> bool {
        // Safe because players in covered chunks are not changed during the entity stage.
        unsafe { self.entities.get_shared(id) }
            .and_then(|e| e.player())
            .is_some_and(|p| {
                p.host.flags.load(std::sync::atomic::Ordering::Relaxed)
                    & crate::host::flag::SNEAKING
                    != 0
            })
    }

    fn away(&self, id: i32) -> Option<bool> {
        let s = self.entities.published(id).map(|p| p.read())?;
        s.alive.then_some(s.dim != self.world.dim)
    }

    fn living(&self, id: i32) -> Option<NearPlayer> {
        let s = self.state(id)?;
        if !s.alive || !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return None;
        }
        Some(NearPlayer {
            id,
            pos: state_pos(&s),
            eye_height: f64::from(s.size.eye),
            attackable: self
                .covered_entity(id)
                .and_then(|e| e.mob())
                .is_none_or(|m| !m.invulnerable),
        })
    }

    fn hanging_conflict(
        &self,
        area: &Aabb,
        dir: u8,
        painting: bool,
        any_dir: bool,
        me: i32,
    ) -> bool {
        let mut ids = Vec::new();
        self.ids_near(area, &mut ids);
        ids.into_iter().any(|id| {
            if id == me {
                return false;
            }
            let s = self.state(id);
            if s.is_none_or(|s| !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z))) {
                return false;
            }
            // Safe because entities in covered chunks are only read in this stage.
            let Some(o) = (unsafe { self.entities.get_shared(id) }) else {
                return false;
            };
            let Some((_, odir, obox)) = o.hanging() else {
                return false;
            };
            if !obox.intersects(area) {
                return false;
            }
            let same_type = matches!(o.ext(), Some(magnetite_entity::Ext::Painting(_))) == painting;
            (!any_dir && same_type) || odir == dir
        })
    }

    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        let mut ids = Vec::new();
        self.ids_near(area, &mut ids);
        out.extend(ids.into_iter().filter_map(|id| self.near_entity(id)));
    }

    fn parts_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        self.dragons.touching(self.world.dim, area, out);
    }

    fn entity(&self, id: i32) -> Option<NearEntity> {
        self.near_entity(id)
    }

    fn hitbox(&self, id: i32) -> Option<Aabb> {
        let mut body = self.near_entity(id)?.bbox();
        if let Some(e) = self.covered_entity(id)
            && let Some(v) = e.vehicle.and_then(|v| self.covered_entity(v))
        {
            body.min.y = body.min.y.max(v.seat_height(e));
        }
        Some(body)
    }

    fn meta_of(&self, id: i32, index: u8) -> Option<magnetite_protocol::types::MetaValue> {
        self.covered_entity(id)?.meta.get(index).cloned()
    }

    fn light_at(&self, x: i32, y: i32, z: i32) -> i32 {
        self.chunk_light(x, y, z)
            .map_or(15, |(sky, block)| (sky - self.world.sky_darken).max(block))
    }

    fn sees_sky(&self, x: i32, y: i32, z: i32) -> bool {
        self.chunk_light(x, y, z).is_some_and(|(sky, _)| sky == 15)
    }

    fn in_water(&self, id: i32) -> bool {
        let Some(s) = self.state(id) else {
            return false;
        };
        if !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return false;
        }
        // Safe because entities in covered chunks are only read in this stage.
        unsafe { self.entities.get_shared(id) }.is_some_and(|e| e.in_water)
    }

    fn silent(&self, id: i32) -> bool {
        let Some(s) = self.state(id) else {
            return false;
        };
        if !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return false;
        }
        // Safe because entities in covered chunks are only read in this stage.
        unsafe { self.entities.get_shared(id) }.is_some_and(|e| e.is_silent())
    }

    fn shaper(&self, id: i32) -> magnetite_entity::Shaper {
        let Some(s) = self.state(id) else {
            return magnetite_entity::Shaper::NONE;
        };
        if !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return magnetite_entity::Shaper::NONE;
        }
        // Safe because entities in covered chunks are only read in this stage.
        unsafe { self.entities.get_shared(id) }.map_or(magnetite_entity::Shaper::NONE, shaper_of)
    }

    fn brightness(&self, x: i32, y: i32, z: i32) -> f32 {
        // An unloaded block reads as dark.
        let Some((sky, block)) = self.chunk_light(x, y, z) else {
            return 0.0;
        };
        brightness_of(self.world.dim, (sky - self.world.sky_darken).max(block))
    }

    fn monsters_burn(&self, pos: Vec3) -> bool {
        burn_attribute().map_or_else(|| self.is_day(), |a| self.attribute_holds(a, pos))
    }

    fn bees_stay(&self, pos: Vec3) -> bool {
        static ATTR: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        let name = "gameplay/bees_stay_in_hive";
        let attr = *ATTR.get_or_init(|| crate::environment::attribute_index(name));
        attr.is_some_and(|a| self.attribute_holds(a, pos))
    }

    fn snow_golems_melt(&self, pos: Vec3) -> bool {
        static ATTR: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        let attr =
            *ATTR.get_or_init(|| crate::environment::attribute_index("gameplay/snow_golem_melts"));
        attr.is_some_and(|a| self.attribute_holds(a, pos))
    }

    fn rain_at(&self, x: i32, y: i32, z: i32) -> bool {
        crate::blocks::rain_falls(self.lease, self.world.raining, [x, y, z], self.world.sea)
    }

    fn weather_at(&self, x: i32, y: i32, z: i32) -> bool {
        crate::blocks::precipitation_falls(self.lease, self.world.raining, [x, y, z])
    }

    fn fluid_flow(&self, x: i32, y: i32, z: i32) -> Vec3 {
        let block = |p: [i32; 3]| self.block(p[0], p[1], p[2]);
        let f = magnetite_block::ticking::fluid::flow_at(&block, [x, y, z]);
        Vec3::new(f[0], f[1], f[2])
    }

    fn fast_lava(&self) -> bool {
        magnetite_data::dims::type_of(self.world.dim)
            .attribute_flag("minecraft:gameplay/fast_lava", false)
    }

    fn sprints_or_rides(&self, id: i32) -> bool {
        let Some(s) = self.state(id) else {
            return false;
        };
        if !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return false;
        }
        // Safe because players in covered chunks are not changed during the entity stage.
        let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
            return false;
        };
        e.player().is_some_and(|p| {
            p.game_mode != magnetite_command::GameMode::Spectator
                && (p.sprinting || e.vehicle.is_some())
        })
    }

    fn is_day(&self) -> bool {
        self.world.sky_darken < 4
    }

    fn thundering(&self) -> bool {
        self.world.thundering
    }

    fn raining(&self) -> bool {
        self.world.raining
    }

    fn in_view(&self, pos: [i32; 3]) -> bool {
        let at = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
        matches!(self.lease.chunk(at), Ok(Some(_)))
    }

    fn uuid_of(&self, id: i32) -> Option<uuid::Uuid> {
        let s = self.state(id)?;
        if !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return None;
        }
        // Safe because entities in covered chunks are only read in this stage.
        unsafe { self.entities.get_shared(id) }.map(|e| e.uuid)
    }

    fn kind_of(&self, id: i32) -> Option<u32> {
        self.state(id).map(|s| s.kind)
    }

    fn place_of(&self, id: i32) -> Option<(Vec3, u32)> {
        self.state(id).map(|s| (state_pos(&s), s.kind))
    }

    fn shooter(&self, id: i32) -> Option<Shooter> {
        let s = self.state(id)?;
        let is_player = s.kind == player_type().id;
        Some(Shooter {
            eye: state_pos(&s) + Vec3::new(0.0, f64::from(s.size.eye), 0.0),
            width: f64::from(s.size.width),
            is_player,
            takes_back: s.alive && !(is_player && self.spectator(id)),
        })
    }

    fn pearl_lost(&self, owner: i32) -> bool {
        self.world.rules.is_some_and(|r| r.pearls_vanish)
            && self
                .entities
                .published(owner)
                .map(|p| p.read())
                .is_some_and(|s| !s.alive && s.kind == player_type().id)
    }

    fn same_ride(&self, a: i32, b: i32) -> bool {
        a == b || self.ride_root(a) == self.ride_root(b)
    }

    fn swimming(&self, id: i32) -> bool {
        self.covered_entity(id)
            .is_some_and(crate::player_pose::swimming)
    }

    fn driver(&self, vehicle: i32) -> Option<i32> {
        let first = *self.covered_entity(vehicle)?.passengers.first()?;
        self.covered_entity(first)?.is_player().then_some(first)
    }

    fn pilot(&self, player: i32) -> Option<magnetite_entity::Pilot> {
        let e = self.covered_entity(player)?;
        let (dx, dz) = e.player()?.survival.moved;
        e.vehicle?;
        Some(magnetite_entity::Pilot {
            pos: e.pos,
            yaw: e.yaw,
            moving: dx * dx + dz * dz > 1.0e-5,
        })
    }

    fn untouchable(&self, id: i32) -> bool {
        self.state(id)
            .is_some_and(|s| self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)))
            // Safe because entities in covered chunks are only read in this stage.
            && unsafe { self.entities.get_shared(id) }.is_some_and(|e| e.is_marker())
    }

    fn floating_stand(&self, id: i32) -> bool {
        self.covered_entity(id)
            .is_some_and(|e| e.is_floating_stand())
    }

    fn nearest_spawner(&self, pos: Vec3) -> Option<f64> {
        self.spawn.player_distance(pos)
    }

    fn find_uuid(&self, near: Vec3, uuid: uuid::Uuid) -> Option<i32> {
        let mut ids = Vec::new();
        self.ids_near(&Aabb::new(near, near).inflate(32.0, 0.0, 32.0), &mut ids);
        ids.into_iter().find(|&id| {
            self.state(id)
                .is_some_and(|s| self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)))
                // Safe because entities in covered chunks are only read in this stage.
                && unsafe { self.entities.get_shared(id) }.is_some_and(|e| e.uuid == uuid)
        })
    }

    fn online(&self, uuid: uuid::Uuid) -> Option<i32> {
        let players = self.host.players.read();
        let mut all = players.iter();
        all.find_map(|(id, p)| (p.link.profile.id == uuid).then_some(*id))
    }

    fn knockback_resistance(&self, id: i32) -> f64 {
        let Some(s) = self.state(id) else {
            return 0.0;
        };
        if !self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            return 0.0;
        }
        // Safe because entities in covered chunks are only read in this stage.
        let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
            return 0.0;
        };
        match e.player() {
            Some(p) => p.survival.attrs.value("knockback_resistance"),
            None => e.knockback_resistance(),
        }
    }

    fn difficulty(&self) -> u8 {
        // Each game carries its own difficulty in the world facts of the tick.
        self.world
            .rules
            .as_ref()
            .map_or_else(crate::survival::rules::difficulty, |r| r.difficulty as u8)
    }

    fn holds(&self, id: i32, test: &dyn Fn(i32) -> bool) -> bool {
        let covered = self
            .state(id)
            .is_some_and(|s| self.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)));
        // Safe because players in covered chunks are not changed during the entity stage.
        covered
            && unsafe { self.entities.get_shared(id) }
                .and_then(|e| e.player())
                .is_some_and(|p| {
                    !matches!(p.game_mode, magnetite_command::GameMode::Spectator)
                        && [p.inventory.selected, 40].iter().any(|&i| {
                            p.inventory
                                .slots
                                .get(i)
                                .is_some_and(|s| !s.is_empty() && test(s.item))
                        })
                })
    }

    fn health_of(&self, id: i32) -> Option<f32> {
        let e = self.covered_entity(id)?;
        match e.player() {
            Some(p) => Some(p.survival.health),
            None => e.mob().map(|m| m.health),
        }
    }

    fn has_effect(&self, id: i32, effect: &str) -> bool {
        self.covered_entity(id).is_some_and(|e| {
            if e.is_player() {
                crate::survival::effects::has_effect(e, effect)
            } else {
                e.has_mob_effect(effect)
            }
        })
    }

    fn look_of(&self, id: i32) -> Option<(f32, f32)> {
        self.state(id).map(|s| (s.head_yaw, s.pitch))
    }

    fn heart_protector(&self, pos: [i32; 3]) -> Option<uuid::Uuid> {
        let c = self
            .lease
            .chunk(ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
            .ok()
            .flatten()?;
        let state = c.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize);
        if !magnetite_block::state::is(state, "minecraft:creaking_heart") {
            return None;
        }
        let be = c
            .block_entities
            .get(&magnetite_world::local_key(pos[0], pos[1], pos[2]))?;
        match be.data.get("creaking") {
            Some(magnetite_nbt::Tag::IntArray(a)) if a.len() == 4 => {
                let u = (a[0] as u32 as u128) << 96
                    | (a[1] as u32 as u128) << 64
                    | (a[2] as u32 as u128) << 32
                    | a[3] as u32 as u128;
                Some(uuid::Uuid::from_u128(u))
            }
            _ => None,
        }
    }

    fn disguised(&self, id: i32) -> bool {
        self.covered_entity(id)
            .and_then(|e| e.player())
            .is_some_and(|p| {
                let head = &p.inventory.slots[39];
                !head.is_empty()
                    && magnetite_block::items::stack::in_tag(
                        "minecraft:item",
                        "minecraft:gaze_disguise_equipment",
                        head.item,
                    )
            })
    }

    fn tamed(&self, id: i32) -> bool {
        self.covered_entity(id).is_some_and(|e| {
            e.mob().is_some_and(|m| m.x.owner.is_some()) || e.owner_uuid().is_some()
        })
    }

    fn sheep_color(&self, id: i32) -> Option<u8> {
        let e = self.covered_entity(id)?;
        let m = e.mob()?;
        (m.x.name == "sheep").then_some(m.sheep_color)
    }

    fn velocity_of(&self, id: i32) -> Option<Vec3> {
        self.covered_entity(id).map(|e| e.vel)
    }

    fn main_hand(&self, id: i32) -> Option<i32> {
        let e = self.covered_entity(id)?;
        let held = match e.player() {
            Some(p) => p.inventory.slots[p.inventory.selected].clone(),
            None => e.equipment(magnetite_entity::mob::equip::MAINHAND),
        };
        (!held.is_empty()).then_some(held.item)
    }

    fn visibility(&self, id: i32, looker: u32) -> f64 {
        let Some(e) = self.covered_entity(id) else {
            return 1.0;
        };
        if !e.is_player() {
            return e.mob_visibility(looker);
        }
        player_visibility(e, looker)
    }

    fn level_rng(&self) -> Option<&std::cell::RefCell<magnetite_entity::Rng>> {
        self.rng
    }

    fn has_chunk_at(&self, x: i32, z: i32) -> bool {
        // Only a chunk the lease knows to be missing counts as gone.
        !matches!(self.lease.chunk(ChunkPos::new(x >> 4, z >> 4)), Ok(None))
    }

    fn player_motion(&self, id: i32) -> Option<(f64, bool)> {
        let e = self.player_near(id)?;
        let (dx, dz) = e.player()?.survival.moved;
        Some(((dx * dx + dz * dz).sqrt(), e.vehicle.is_some()))
    }

    fn carrier(&self, id: i32) -> Option<(Vec3, u32)> {
        let root = self.ride_root(id);
        let s = self.state(root).filter(|_| root != id)?;
        Some((state_pos(&s), s.kind))
    }

    fn move_intent(&self, id: i32) -> Vec3 {
        self.player_near(id)
            .map_or(Vec3::ZERO, crate::deeds::move_intent)
    }
}

/// Share of the range at which a kind of entity notices a player.
pub(crate) fn player_visibility(e: &GameEntity, looker: u32) -> f64 {
    let Some(p) = e.player() else {
        return 1.0;
    };
    let flags = p.host.flags.load(std::sync::atomic::Ordering::Relaxed);
    let sneaking = flags & crate::host::flag::SNEAKING != 0;
    let invisible = crate::survival::effects::has_effect(e, "invisibility");
    let s = &p.inventory.slots;
    let gear = [
        ("feet", &s[36]),
        ("legs", &s[37]),
        ("chest", &s[38]),
        ("head", &s[39]),
        ("mainhand", &s[p.inventory.selected]),
        ("offhand", &s[40]),
    ];
    magnetite_entity::visibility_percent(sneaking, invisible, &gear, looker)
}

/// P4 work for one tile.
pub(crate) fn entities_stage(lease: &mut TileLease<'_>, shared: &Shared<'_>) {
    let _tile = crate::loot_world::enter(shared, lease);
    let mut out = TileOut::new(4, lease.tile());
    let tick = shared.tick;
    // The level random as this tile sees it this tick.
    let tile = lease.tile();
    let seed = ((tile.x as u64) << 32 ^ (tile.z as u32 as u64)).wrapping_mul(0x2545_f491_4f6c_dd1d);
    let rng = std::cell::RefCell::new(magnetite_entity::Rng::new(
        seed ^ tick.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xe47,
    ));
    // Players never move while this stage runs.
    let players = OnceCell::new();
    let mut c = Clock::start();
    let frozen = shared.world.frozen;
    if !frozen {
        let view = LeaseView::new(lease, shared).with_players(&players);
        crate::spawning::spawn_tile(&view, lease, shared.spawn, tick, &mut out.effects);
    }
    c.lap(Part::NaturalSpawn);
    for cpos in lease.ready_chunks() {
        if !shared.sim.contains(&cpos) {
            continue;
        }
        // A chunk near a player for spawning was inhabited one more tick.
        if !frozen
            && shared.spawn.chunk_active(cpos)
            && let Ok(Some(c)) = lease.chunk_mut(cpos)
        {
            c.meta.inhabited_time += 1;
        }
        let ids = match lease.chunk(cpos) {
            Ok(Some(c)) => c.entities.clone(),
            _ => continue,
        };
        for id in ids {
            if frozen && !carries_on(shared, id) {
                continue;
            }
            // Safe because the entity is listed in a chunk this lease owns.
            let Some(e) = (unsafe { shared.entities.get_unchecked(id) }) else {
                continue;
            };
            if e.is_player() || e.removed || e.last_tick == tick || e.dim != shared.world.dim {
                continue;
            }
            e.last_tick = tick;
            let mut fall = None;
            c.lap(Part::EntityOther);
            let part = match &e.body {
                Body::Mob(_) => Part::EntityMob,
                Body::Item(_) => Part::EntityItem,
                _ => Part::EntityThing,
            };
            {
                let view = LeaseView::new(lease, shared)
                    .with_rng(&rng)
                    .with_players(&players);
                match &e.body {
                    Body::Falling(_) => fall = Some(e.tick_falling(&view, &mut out.effects)),
                    Body::Item(_) => {
                        let merge = e.tick_item(&view, &mut out.effects);
                        if merge && !e.removed {
                            merge_neighbours(&view, id, e, &mut out.effects);
                        }
                        if !e.removed {
                            pickup(&view, id, e, &mut out.effects);
                        }
                        if !e.removed && tick.is_multiple_of(4) {
                            crate::mobs::mob_pickup(&view, e, &mut out.effects);
                        }
                    }
                    Body::Mob(_) => {
                        e.tick_mob(&view, &mut out.effects);
                        e.tick_mob_effects(tick, &mut out.effects);
                        crate::combat::mob_tick(e, &view, &mut out.effects);
                        crate::vehicles::tick_leashed(&view, e, &mut out.effects);
                    }
                    Body::Thing(_) => {
                        e.tick_thing(&view, &mut out.effects);
                        crate::vehicles::tick_leashed(&view, e, &mut out.effects);
                        if !e.removed {
                            crate::mobs::arrow_pickup(&view, id, e, &mut out.effects);
                        }
                    }
                    Body::Orb(_) => {
                        crate::survival::orb::tick(&view, id, e, tick, &mut out.effects)
                    }
                    Body::Player(_) => {}
                }
            }
            c.lap(part);
            if let Some(step) = fall {
                crate::world_tick::finish_falling(lease, shared, e, step, &mut out);
            }
            rehome(lease, id, e, &mut out.rehome);
            if let Some(p) = shared.entities.published(id) {
                p.publish(&e.pub_state());
            }
        }
    }
    c.lap(Part::EntityOther);
    if !out.is_empty() {
        shared.out.lock().push(out);
    }
}

// True for a vehicle and its riders when a player is among them. A freeze spares those.
fn carries_on(shared: &Shared<'_>, id: i32) -> bool {
    // Safe because riders stay in the chunks around their vehicle and nothing changes them here.
    let get = |id| unsafe { shared.entities.get_shared(id) };
    let mut root = id;
    while let Some(vehicle) = get(root).and_then(|e| e.vehicle) {
        root = vehicle;
    }
    let mut open = vec![root];
    while let Some(id) = open.pop() {
        let Some(e) = get(id) else {
            continue;
        };
        if e.is_player() {
            return true;
        }
        open.extend(&e.passengers);
    }
    false
}

/// Moves an entity to the chunk list of its position.
pub(crate) fn rehome(lease: &mut TileLease<'_>, id: i32, e: &mut GameEntity, later: &mut Vec<i32>) {
    let target = e.chunk_of_pos();
    if target == e.chunk {
        return;
    }
    match lease.chunk_pair_mut(e.chunk, target) {
        Ok(Some((from, into))) => {
            from.entities.retain(|&x| x != id);
            into.entities.push(id);
            e.chunk = target;
        }
        _ => later.push(id),
    }
}

// Items inside the grown box join the larger stack.
fn merge_neighbours(view: &LeaseView<'_, '_>, id: i32, e: &mut GameEntity, fx: &mut Vec<Effect>) {
    let area = e.merge_area();
    let mut ids = Vec::new();
    view.ids_near(&area, &mut ids);
    for other in ids {
        if other == id {
            continue;
        }
        let Some(s) = view.state(other) else {
            continue;
        };
        if s.kind != item_type().id || !s.alive || !s.bbox().intersects(&area) {
            continue;
        }
        if !view.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            continue;
        }
        // Safe because the other item is in this lease and is not the item being ticked.
        let Some(o) = (unsafe { view.entities.get_unchecked(other) }) else {
            continue;
        };
        if try_merge(e, o, fx)
            && let Some(p) = view.entities.published(other)
        {
            p.publish(&o.pub_state());
        }
        if e.removed {
            break;
        }
    }
}

// Shows an item flying to the player who takes it.
fn flight(item_id: i32, collector_id: i32, amount: i32) -> Effect {
    let packet = TakeItemEntity {
        item_id,
        collector_id,
        amount,
    };
    Effect::Tracking {
        id: item_id,
        packet: Arc::new(packet.to_bytes()),
    }
}

// Players collect items inside their grown box.
pub(crate) fn pickup(view: &LeaseView<'_, '_>, id: i32, e: &mut GameEntity, fx: &mut Vec<Effect>) {
    let Some(item) = e.item() else {
        return;
    };
    if item.pickup_delay != 0 {
        return;
    }
    let owner = item.owner;
    let item_box = e.bbox();
    let mut ids = Vec::new();
    view.ids_near(&item_box.inflate(1.0, 0.5, 1.0), &mut ids);
    let player = player_type();
    for pid in ids {
        let Some(s) = view.state(pid) else {
            continue;
        };
        if s.kind != player.id
            || !s.alive
            || !view.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z))
        {
            continue;
        }
        if !pickup_area(s.bbox()).intersects(&item_box) {
            continue;
        }
        // Safe because the player is in this lease and is not the item being ticked.
        let Some(p) = (unsafe { view.entities.get_unchecked(pid) }) else {
            continue;
        };
        if owner.is_some_and(|o| o != p.uuid) || !crate::plugin_player::can_pickup(p) {
            continue;
        }
        let Some(sim) = p.player_mut() else {
            continue;
        };
        if sim.game_mode == magnetite_command::GameMode::Spectator || !e.own_touch(pid) {
            continue;
        }
        let Some(sim) = p.player_mut() else {
            continue;
        };
        let Some(mut stack) = e.item().map(|i| i.stack.clone()) else {
            return;
        };
        let mut flies = true;
        if crate::plugin_events::listening(magnetite_jvm::events::PICKUP_ITEM) {
            // What would stay on the ground.
            let mut rest = stack.clone();
            sim.inventory.clone().add(&mut rest, sim.creative);
            let who = magnetite_entity::projectile_hooks::Named::of(e);
            let asked = crate::plugin_events::pickup(pid, who, &stack, rest.count.max(0));
            flies = asked.flies;
            crate::plugins::adopt_hit(p);
            let Some(changed) = asked.stack else {
                if flies {
                    fx.push(flight(id, pid, stack.count));
                }
                continue;
            };
            if changed != stack {
                e.set_item_stack(changed.clone());
            }
            stack = changed;
        }
        let Some(sim) = p.player_mut() else {
            continue;
        };
        let original = stack.count;
        let thrower = e.item().and_then(|i| i.thrower);
        let changed = sim.inventory.add(&mut stack, sim.creative);
        if stack.count >= original {
            continue;
        }
        if let Some(t) = thrower {
            use crate::advancements::{Arg, ItemF};
            let mut picked = e.item().map(|i| i.stack.clone()).unwrap_or_default();
            picked.count = original - stack.count;
            crate::advancements::fire_sim(sim, "minecraft:thrown_item_picked_up_by_player", || {
                vec![
                    ("item", Arg::Item(ItemF::of(&picked))),
                    ("entity", Arg::Player(t)),
                ]
            });
        }
        crate::stats::add_for(
            pid,
            &mut sim.stats,
            crate::stats::Kind::PickedUp,
            stack.item,
            original - stack.count,
        );
        if flies {
            fx.push(flight(id, pid, original));
        }
        let mut mirror = sim.host.inventory.lock();
        for slot in changed {
            mirror[slot] = sim.inventory.slots[slot].clone();
            sim.link.send(&SetPlayerInventory {
                slot: slot as i32,
                item: sim.inventory.slots[slot].clone(),
            });
        }
        drop(mirror);
        if stack.count <= 0 {
            e.remove(Gone::Pickup, fx);
            return;
        }
        e.set_item_stack(stack);
    }
}

/// Melee attack on a known target with the vanilla server reach check.
pub(crate) fn attack_target(
    lease: &TileLease<'_>,
    shared: &Shared<'_>,
    id: i32,
    p: &mut GameEntity,
    target: i32,
    fx: &mut Vec<Effect>,
) {
    if crate::survival::is_spectator(p) || crate::survival::is_dead(p) {
        return;
    }
    if target == id {
        crate::player_events::may_click(shared, p, target);
        return;
    }
    let (whole, _) = shared.dragons.owner(target);
    let Some(s) = shared.state(whole) else {
        return;
    };
    let eye = p.pos + Vec3::new(0.0, p.eye_height(), 0.0);
    let body = shared.dragons.part(target).unwrap_or_else(|| s.bbox());
    let in_reach = body.distance_sqr(eye) < PLAYER_ATTACK_RANGE * PLAYER_ATTACK_RANGE;
    if shared.world.beyond_border(s.pos()) {
        return;
    }
    if !in_reach || !lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
        return;
    }
    // Spears stab with their own action and a swing short of the needed charge does nothing.
    let held = crate::combat::main_hand(p);
    if crate::combat::pierces(&held) {
        return;
    }
    if never_attacked(s.kind) {
        let cause = "INVALID_ENTITY_ATTACKED";
        crate::player_events::kick_invalid(p, "invalid_entity_attacked", cause);
        return;
    }
    if crate::combat::too_weak(p, &held, 5) {
        return;
    }
    if s.kind != player_type().id {
        // Safe because the target is in this lease and differs from the attacker.
        let Some(victim) = (unsafe { shared.entities.get_unchecked(whole) }) else {
            return;
        };
        if victim.kind.name == "minecraft:interaction" {
            // An interaction remembers who hit it and takes no damage.
            let struck = crate::combat::strikes(p, victim, shared.world.game_time);
            if !struck || !crate::combat::responds(victim) {
                crate::life_events::attack_refused(p.id, target, victim, false);
                return;
            }
        }
    }
    crate::combat::in_lease(lease, shared, |arena| {
        crate::combat::player_attack(arena, p, target, None, fx)
    });
}

// Items, orbs and arrows that no client attacks.
fn never_attacked(kind: u32) -> bool {
    let name = magnetite_data::entities::by_id(kind).map_or("", |k| k.name);
    matches!(
        name,
        "minecraft:item"
            | "minecraft:experience_orb"
            | "minecraft:arrow"
            | "minecraft:spectral_arrow"
            | "minecraft:trident"
    ) && !magnetite_command::cond::in_tag("entity_type", "minecraft:redirectable_projectile", name)
}

/// Collision context of an entity with the boots a player wears.
pub(crate) fn shaper_of(e: &crate::game::GameEntity) -> magnetite_entity::Shaper {
    let mut s = e.shaper();
    if let Some(p) = e.player() {
        let boots = magnetite_data::registries::ITEM
            .id("leather_boots")
            .map(|i| i as i32);
        s.boots = boots.is_some_and(|b| p.inventory.slots.get(36).is_some_and(|f| f.item == b));
    }
    s
}
