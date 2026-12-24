// The dragon fight of an end world.

use crate::dimension::{END, chunk_of};
use crate::game::{Game, GameEntity};
use magnetite_block::{flags, set_block};
use magnetite_data::entity_data::end_crystal;
use magnetite_entity::Gone;
use magnetite_entity::Vec3;
use magnetite_entity::mob::{FightFacts, Phase};
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{BossEvent, BossEventOp};
use magnetite_protocol::types::{BlockPos, MetaValue};
use magnetite_text::Component;
use magnetite_world::{BlockEntity, ChunkPos};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

const GATEWAY_SPAWN_Y: i32 = 75;
const GATEWAY_COUNT: usize = 20;
const DRAGON_SPAWN_Y: i32 = 128;
// Players this far from the arena center see the bar.
const ARENA_RANGE: f64 = 192.0;

// End worlds where an end crystal was placed.
static POKED: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

/// Asks the fight of a world to look for respawn crystals.
pub(crate) fn poke(dim: u8) {
    POKED[dim as usize].store(true, Ordering::Relaxed);
}

/// A step of the respawn sequence.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Stage {
    Start,
    Preparing,
    Pillars,
    Summoning,
    End,
}

impl Stage {
    const ALL: [Stage; 5] = [
        Stage::Start,
        Stage::Preparing,
        Stage::Pillars,
        Stage::Summoning,
        Stage::End,
    ];

    fn name(self) -> &'static str {
        match self {
            Stage::Start => "start",
            Stage::Preparing => "preparing_to_summon_pillars",
            Stage::Pillars => "summoning_pillars",
            Stage::Summoning => "summoning_dragon",
            Stage::End => "end",
        }
    }

    fn parse(s: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|v| v.name() == s)
    }

    /// The index of the stage in the order of the Bukkit respawn phases.
    pub fn id(self) -> i32 {
        Stage::ALL.iter().position(|v| *v == self).unwrap_or(0) as i32
    }

    /// The stage of a Bukkit respawn phase index.
    pub fn of_id(id: i32) -> Option<Stage> {
        Stage::ALL.get(usize::try_from(id).ok()?).copied()
    }
}

/// The boss bar of the fight.
pub(crate) struct Bar {
    pub id: Uuid,
    pub name: Component,
    pub progress: f32,
    pub color: i32,
    pub overlay: i32,
    pub flags: u8,
    pub visible: bool,
    pub players: BTreeSet<i32>,
    // Players that have the bar now.
    shown: BTreeSet<i32>,
    sent: Option<(Component, f32, i32, i32, u8)>,
}

impl Bar {
    fn new() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: Component::translate("entity.minecraft.ender_dragon", Vec::new()),
            progress: 1.0,
            // Pink with the progress overlay.
            color: 0,
            overlay: 0,
            flags: 2 | 4,
            visible: true,
            players: BTreeSet::new(),
            shown: BTreeSet::new(),
            sent: None,
        }
    }
}

/// The dragon of a fight and what it knows of it.
pub(crate) struct FightDragon {
    pub dragon: Option<Uuid>,
    pub facts: FightFacts,
}

/// The saved and live state of one dragon fight.
pub(crate) struct Fight {
    needs_state_scanning: bool,
    pub dragon_killed: bool,
    pub previously_killed: bool,
    pub stage: Option<Stage>,
    respawn_time: i32,
    dragon_uuid: Option<Uuid>,
    pub exit_portal: Option<[i32; 3]>,
    pub gateways: Vec<i32>,
    respawn_crystals: Vec<Uuid>,
    pub bar: Bar,
    dragon_id: Option<i32>,
    ticks_since_dragon_seen: i32,
    ticks_since_crystals_scanned: i32,
    ticks_since_player_scan: i32,
    alive_crystals: i32,
    dirty: bool,
}

// The fight is saved data of its end world.
fn file(game: &Game) -> std::path::PathBuf {
    game.store
        .root
        .join(crate::worlds::folder(game.dims.active))
        .join("data/minecraft/ender_dragon_fight.dat")
}

// True when the active world runs a dragon fight.
fn fight_here(game: &Game) -> bool {
    magnetite_data::dims::type_of(game.dims.active).dragon_fight
}

fn legacy_file(game: &Game) -> std::path::PathBuf {
    game.store.root.join("data/magnetite_end_fight.dat")
}

fn ints(t: Option<&Tag>) -> Option<Vec<i32>> {
    match t? {
        Tag::IntArray(a) => Some(a.clone()),
        Tag::List(l) => l.iter().map(|v| v.as_i64().map(|i| i as i32)).collect(),
        _ => None,
    }
}

fn uuid_of(t: &Tag) -> Option<Uuid> {
    match t {
        Tag::IntArray(a) if a.len() == 4 => {
            let v = a
                .iter()
                .fold(0u128, |acc, &x| (acc << 32) | u128::from(x as u32));
            Some(Uuid::from_u128(v))
        }
        _ => None,
    }
}

fn uuid_tag(u: Uuid) -> Tag {
    let v = u.as_u128();
    Tag::IntArray((0..4).map(|i| (v >> (96 - 32 * i)) as u32 as i32).collect())
}

// Gateway numbers left to open.
fn shuffled(seed: i64) -> Vec<i32> {
    use magnetite_worldgen::random::{LegacyRandomSource, RandomSource};
    let mut v: Vec<i32> = (0..GATEWAY_COUNT as i32).collect();
    let mut r = LegacyRandomSource::new(seed);
    for i in (2..=v.len()).rev() {
        let to = r.next_int_bound(i as i32) as usize;
        v.swap(i - 1, to);
    }
    v
}

// The block that forms on the portal of a killed dragon. Only the first one leaves an egg.
fn egg_forms(at: [i32; 3], killed_before: bool) -> Option<u32> {
    let egg = magnetite_block::state::default_of("minecraft:dragon_egg");
    let Some(mut a) = hooks::fire(ids::EGG_FORM, |p| {
        p.pos(at).int(egg as i32).int(i32::from(killed_before));
    }) else {
        return (!killed_before).then_some(egg);
    };
    (!a.cancelled()).then(|| a.int().map_or(egg, |s| s as u32))
}

fn flag(d: &Compound, k: &str, default: bool) -> bool {
    d.get(k).and_then(Tag::as_i64).map_or(default, |v| v != 0)
}

impl Fight {
    // A fight read from its saved data.
    fn read(d: Option<&Compound>, seed: i64) -> Fight {
        let empty = Compound::new();
        let d = d.unwrap_or(&empty);
        let mut gateways = ints(d.get("gateways")).unwrap_or_default();
        if gateways.is_empty() {
            gateways = shuffled(seed);
        }
        let exit_portal = ints(d.get("exit_portal_location"))
            .filter(|v| v.len() == 3)
            .map(|v| [v[0], v[1], v[2]]);
        let respawn_crystals = match d.get("respawn_crystals") {
            Some(Tag::List(l)) => l.iter().filter_map(uuid_of).collect(),
            _ => Vec::new(),
        };
        Fight {
            needs_state_scanning: flag(d, "needs_state_scanning", true),
            dragon_killed: flag(d, "dragon_killed", false),
            previously_killed: flag(d, "previously_killed", false),
            stage: d
                .get("respawn_stage")
                .and_then(Tag::as_str)
                .and_then(Stage::parse),
            respawn_time: d.get("respawn_time").and_then(Tag::as_i64).unwrap_or(0) as i32,
            dragon_uuid: d.get("dragon_uuid").and_then(uuid_of),
            exit_portal,
            gateways,
            respawn_crystals,
            bar: Bar::new(),
            dragon_id: None,
            ticks_since_dragon_seen: 0,
            ticks_since_crystals_scanned: 0,
            ticks_since_player_scan: 21,
            alive_crystals: 0,
            dirty: false,
        }
    }

    fn write(&self) -> Compound {
        let mut d = Compound::new();
        d.insert(
            "needs_state_scanning".into(),
            Tag::from(self.needs_state_scanning),
        );
        d.insert("dragon_killed".into(), Tag::from(self.dragon_killed));
        d.insert(
            "previously_killed".into(),
            Tag::from(self.previously_killed),
        );
        if let Some(s) = self.stage {
            d.insert("respawn_stage".into(), Tag::String(s.name().into()));
        }
        d.insert("respawn_time".into(), Tag::Int(self.respawn_time));
        if let Some(u) = self.dragon_uuid {
            d.insert("dragon_uuid".into(), uuid_tag(u));
        }
        if let Some(p) = self.exit_portal {
            d.insert("exit_portal_location".into(), Tag::IntArray(p.to_vec()));
        }
        d.insert("gateways".into(), Tag::IntArray(self.gateways.clone()));
        if !self.respawn_crystals.is_empty() {
            d.insert(
                "respawn_crystals".into(),
                Tag::List(self.respawn_crystals.iter().map(|u| uuid_tag(*u)).collect()),
            );
        }
        d
    }
}

impl Game {
    // Reads the fight of the active end world.
    fn load_fight(&self) -> Fight {
        let seed = self.world_seed(self.dims.active);
        let vanilla = self
            .store
            .files
            .read(&file(self))
            .and_then(|t| t.get("data").and_then(Tag::as_compound).cloned());
        if let Some(d) = vanilla {
            return Fight::read(Some(&d), seed);
        }
        let legacy = (self.dims.active == END)
            .then(|| self.store.files.read(&legacy_file(self)))
            .flatten();
        let mut f = Fight::read(None, seed);
        if let Some(tag) = legacy {
            if let Some(g) = ints(tag.get("gateways")).filter(|g| !g.is_empty()) {
                f.gateways = g;
            }
            f.previously_killed = tag.get("killed").and_then(Tag::as_i64) == Some(1);
        }
        f
    }

    // Writes the fight.
    fn save_fight(&self, f: &Fight) {
        let mut tag = Compound::new();
        tag.insert("data".into(), Tag::Compound(f.write()));
        tag.insert(
            "DataVersion".into(),
            Tag::Int(magnetite_data::version::DATA_VERSION),
        );
        self.store.files.write(file(self), tag, false);
    }

    /// Runs a closure on the fight of the active world. None with no fight.
    pub(crate) fn with_fight<R>(
        &mut self,
        f: impl FnOnce(&mut Game, &mut Fight) -> R,
    ) -> Option<R> {
        if !fight_here(self) {
            return None;
        }
        let mut fight = match self.dims.cur.fight.take() {
            Some(x) => x,
            None => Box::new(self.load_fight()),
        };
        let r = f(self, &mut fight);
        if fight.dirty {
            fight.dirty = false;
            self.save_fight(&fight);
        }
        self.dims.cur.fight = Some(fight);
        Some(r)
    }

    /// Ticks the dragon fight of the active world.
    pub(crate) fn end_tick(&mut self) {
        if !fight_here(self) {
            return;
        }
        self.with_fight(|g, f| g.fight_tick(f));
    }

    fn fight_tick(&mut self, f: &mut Fight) {
        let dim = self.dims.active;
        f.bar.visible = !f.dragon_killed;
        f.ticks_since_player_scan += 1;
        if f.ticks_since_player_scan >= 20 {
            self.fight_players(f);
            f.ticks_since_player_scan = 0;
        }
        if f.bar.players.is_empty() {
            self.sync_bar(f);
            return;
        }
        // The arena center stays loaded while players are there.
        let until = self.tick + 40;
        self.dims
            .cur
            .pearl_tickets
            .insert(ChunkPos::new(0, 0), until);
        self.ensure_chunk(ChunkPos::new(0, 0));
        if f.needs_state_scanning {
            self.scan_fight(f);
            f.needs_state_scanning = false;
            f.dirty = true;
        }
        if POKED[dim as usize].swap(false, Ordering::Relaxed) {
            self.try_respawn(f);
        }
        if let Some(stage) = f.stage {
            let crystals = self.respawn_crystal_ids(f);
            if crystals.len() < f.respawn_crystals.len() || crystals.is_empty() {
                self.abort_respawn(f);
            } else {
                let time = f.respawn_time;
                f.respawn_time += 1;
                self.stage_tick(f, stage, &crystals, time);
                f.dirty = true;
            }
        }
        self.update_dragon(f);
        if !f.dragon_killed {
            f.ticks_since_dragon_seen += 1;
            if f.dragon_uuid.is_none() || f.ticks_since_dragon_seen >= 1200 {
                self.find_or_create_dragon(f);
                f.ticks_since_dragon_seen = 0;
            }
            f.ticks_since_crystals_scanned += 1;
            if f.ticks_since_crystals_scanned >= 100 {
                f.alive_crystals = self.spike_crystals().len() as i32;
                f.ticks_since_crystals_scanned = 0;
            }
        }
        self.sync_bar(f);
    }

    // Living players of the world near the arena see the bar.
    fn fight_players(&mut self, f: &mut Fight) {
        let center = Vec3::new(0.0, f64::from(DRAGON_SPAWN_Y), 0.0);
        let ids: Vec<i32> = self.world_views().map(|(id, _)| *id).collect();
        let mut near = BTreeSet::new();
        for id in ids {
            if let Some(e) = self.ent(id)
                && e.is_alive()
                && !e.dead
                && e.pos.distance_sqr(center) <= ARENA_RANGE * ARENA_RANGE
            {
                near.insert(id);
            }
        }
        f.bar.players = near;
    }

    // Sends the bar to the players that should have it and takes it from the others.
    fn sync_bar(&mut self, f: &mut Fight) {
        let b = &mut f.bar;
        let want: BTreeSet<i32> = if b.visible {
            b.players
                .iter()
                .copied()
                .filter(|id| self.views.contains_key(id))
                .collect()
        } else {
            BTreeSet::new()
        };
        let look = (b.name.clone(), b.progress, b.color, b.overlay, b.flags);
        let send = |game: &Game, id: i32, op: BossEventOp| {
            if let Some(v) = game.views.get(&id) {
                v.link.send(&BossEvent { id: b.id, op });
            }
        };
        for &id in b.shown.difference(&want) {
            send(self, id, BossEventOp::Remove);
        }
        for &id in want.difference(&b.shown) {
            send(
                self,
                id,
                BossEventOp::Add {
                    name: look.0.clone(),
                    progress: look.1,
                    color: look.2,
                    overlay: look.3,
                    flags: look.4,
                },
            );
        }
        if let Some(old) = &b.sent {
            let kept: Vec<i32> = want.intersection(&b.shown).copied().collect();
            for id in kept {
                if old.0 != look.0 {
                    send(self, id, BossEventOp::UpdateName(look.0.clone()));
                }
                if old.1 != look.1 {
                    send(self, id, BossEventOp::UpdateProgress(look.1));
                }
                if (old.2, old.3) != (look.2, look.3) {
                    send(
                        self,
                        id,
                        BossEventOp::UpdateStyle {
                            color: look.2,
                            overlay: look.3,
                        },
                    );
                }
                if old.4 != look.4 {
                    send(self, id, BossEventOp::UpdateProperties(look.4));
                }
            }
        }
        b.sent = Some(look);
        b.shown = want;
    }

    // Living ender dragons of the active world.
    fn dragons(&self) -> Vec<(i32, Uuid)> {
        self.entities
            .ids()
            .into_iter()
            .filter_map(|id| {
                let e = self.ent(id)?;
                let here = e.dim == self.dims.active && e.kind.name == "minecraft:ender_dragon";
                (here && e.is_alive() && !e.removed).then_some((id, e.uuid))
            })
            .collect()
    }

    // The entity of the fight dragon.
    fn fight_dragon(&self, f: &mut Fight) -> Option<i32> {
        let uuid = f.dragon_uuid?;
        if let Some(id) = f.dragon_id
            && self.ent(id).is_some_and(|e| e.uuid == uuid && !e.removed)
        {
            return Some(id);
        }
        let found = self
            .entities
            .ids()
            .into_iter()
            .find(|&id| self.ent(id).is_some_and(|e| e.uuid == uuid && !e.removed));
        f.dragon_id = found;
        found
    }

    // The bar follows the health and the name of the fight dragon.
    fn update_dragon(&mut self, f: &mut Fight) {
        let Some(id) = self.fight_dragon(f) else {
            return;
        };
        let Some(e) = self.ent(id) else {
            return;
        };
        if let Some(m) = e.mob() {
            f.bar.progress = (m.health / m.max_health).clamp(0.0, 1.0);
        }
        f.ticks_since_dragon_seen = 0;
        if let Some(MetaValue::OptionalComponent(Some(name))) = e
            .meta
            .get(magnetite_data::entity_data::entity::DATA_CUSTOM_NAME.index)
        {
            f.bar.name = name.clone();
        }
    }

    // Works out the state of an older world.
    fn scan_fight(&mut self, f: &mut Fight) {
        let active_portal = self.has_active_exit_portal(f);
        if active_portal {
            f.previously_killed = true;
        } else {
            f.previously_killed = false;
            if self.find_exit_portal(f).is_none() {
                self.spawn_exit_portal(f, false);
            }
        }
        let dragons = self.dragons();
        match dragons.first() {
            None => f.dragon_killed = true,
            Some(&(id, uuid)) => {
                f.dragon_uuid = Some(uuid);
                f.dragon_id = Some(id);
                f.dragon_killed = false;
                if !active_portal {
                    self.remove_entity(id, Gone::Quiet);
                    f.dragon_uuid = None;
                    f.dragon_id = None;
                }
            }
        }
        if !f.previously_killed && f.dragon_killed {
            f.dragon_killed = false;
        }
        f.dirty = true;
    }

    fn find_or_create_dragon(&mut self, f: &mut Fight) {
        match self.dragons().first() {
            Some(&(id, uuid)) => {
                f.dragon_uuid = Some(uuid);
                f.dragon_id = Some(id);
                f.dirty = true;
            }
            None => {
                self.create_dragon(f);
            }
        }
    }

    // A new dragon in its holding pattern above the arena.
    fn create_dragon(&mut self, f: &mut Fight) -> Option<i32> {
        self.ensure_chunk(ChunkPos::new(0, 0));
        let at = Vec3::new(0.0, f64::from(DRAGON_SPAWN_Y), 0.0);
        let mut e = magnetite_entity::nbt::entity_from_nbt(
            "minecraft:ender_dragon",
            at,
            &Compound::new(),
            0,
        )?;
        e.yaw = magnetite_entity::entity_rng().next_float() * 360.0;
        e.uuid = Uuid::new_v4();
        e.enter_phase(Phase::Hold);
        let mut ge: GameEntity = magnetite_entity::spawned(e);
        ge.dim = self.dims.active;
        let uuid = ge.uuid;
        let id = self.add_entity(ge);
        f.dragon_uuid = Some(uuid);
        f.dragon_id = Some(id);
        f.ticks_since_dragon_seen = 0;
        f.dirty = true;
        Some(id)
    }

    // True when an end portal block is in the podium ring.
    fn has_active_exit_portal(&mut self, f: &mut Fight) -> bool {
        let Some(o) = self.find_exit_portal(f) else {
            return false;
        };
        let portal = magnetite_block::state::default_of("minecraft:end_portal");
        (-3..=3).any(|dx| (-3..=3).any(|dz| self.bs([o[0] + dx, o[1], o[2] + dz]) == portal))
    }

    // The bedrock pillar and rim of the podium at a center block.
    fn podium_at(&self, o: [i32; 3]) -> bool {
        let bedrock = magnetite_block::state::default_of("minecraft:bedrock");
        let at = |dx: i32, dy: i32, dz: i32| self.bs([o[0] + dx, o[1] + dy, o[2] + dz]) == bedrock;
        (0..=3).all(|dy| at(0, dy, 0))
            && at(3, 0, 0)
            && at(-3, 0, 0)
            && at(0, 0, 3)
            && at(0, 0, -3)
            && at(0, -1, 0)
    }

    // Finds the podium.
    fn find_exit_portal(&mut self, f: &mut Fight) -> Option<[i32; 3]> {
        for dx in -1..=1 {
            for dz in -1..=1 {
                self.ensure_chunk(ChunkPos::new(dx, dz));
            }
        }
        if let Some(o) = f.exit_portal
            && self.podium_at(o)
        {
            return Some(o);
        }
        let min = magnetite_data::dims::type_of(self.dims.active).min_y;
        let top = self.motion_blocking_y(0, 0);
        for y in (min..=top).rev() {
            if self.podium_at([0, y, 0]) {
                if f.exit_portal.is_none() {
                    f.exit_portal = Some([0, y, 0]);
                    f.dirty = true;
                }
                return Some([0, y, 0]);
            }
        }
        None
    }

    // Places the podium at its spot.
    fn spawn_exit_portal(&mut self, f: &mut Fight, active: bool) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                self.ensure_chunk(ChunkPos::new(dx, dz));
            }
        }
        let o = match f.exit_portal {
            Some(o) => o,
            None => {
                let mut y = self.motion_blocking_y(0, 0) - 1;
                let bedrock = magnetite_block::state::default_of("minecraft:bedrock");
                while self.bs([0, y, 0]) == bedrock && y > 63 {
                    y -= 1;
                }
                let min = magnetite_data::dims::type_of(self.dims.active).min_y;
                let o = [0, y.max(min + 1), 0];
                f.exit_portal = Some(o);
                f.dirty = true;
                o
            }
        };
        self.place_podium(o, active);
    }

    // Opens the next gateway on the ring around the island.
    fn spawn_next_gateway(&mut self, f: &mut Fight) -> bool {
        let Some(n) = f.gateways.pop() else {
            return false;
        };
        let a = 2.0 * (-std::f64::consts::PI + 0.15707963267948966 * f64::from(n));
        let (x, z) = (
            (96.0 * a.cos()).floor() as i32,
            (96.0 * a.sin()).floor() as i32,
        );
        self.gateway_at([x, GATEWAY_SPAWN_Y, z]);
        f.dirty = true;
        true
    }

    /// Plays the gateway event and builds a gateway at a block.
    pub(crate) fn gateway_at(&mut self, o: [i32; 3]) {
        self.entity_level_event(3000, o, 0);
        self.spawn_gateway(o, None);
    }

    /// A dragon died. Only the one of the fight ends it.
    pub(crate) fn fight_dragon_died(&mut self, dragon: Uuid) {
        self.with_fight(|g, f| {
            if f.dragon_uuid == Some(dragon) {
                g.dragon_killed_now(f);
            }
        });
    }

    /// The dragon of the fight in the active world.
    pub(crate) fn fight_dragon_facts(&mut self) -> Option<FightDragon> {
        self.with_fight(|_, f| FightDragon {
            dragon: f.dragon_uuid,
            facts: FightFacts {
                crystals: f.alive_crystals,
                first: !f.previously_killed,
            },
        })
    }

    /// Counts the crystals after one broke. Gives the dragon that feels it.
    pub(crate) fn crystal_lost(&mut self, crystal: Uuid) -> Option<Uuid> {
        self.with_fight(|g, f| {
            if f.stage.is_some() && f.respawn_crystals.contains(&crystal) {
                g.abort_respawn(f);
                return None;
            }
            f.ticks_since_crystals_scanned = 0;
            f.alive_crystals = g.spike_crystals().len() as i32;
            f.dragon_uuid
        })?
    }

    fn dragon_killed_now(&mut self, f: &mut Fight) {
        f.bar.progress = 0.0;
        f.bar.visible = false;
        self.spawn_exit_portal(f, true);
        self.spawn_next_gateway(f);
        let at = [0, self.motion_blocking_y(0, 0), 0];
        if let Some(egg) = egg_forms(at, f.previously_killed) {
            self.with_level(|level| set_block(level, at, egg, flags::ALL));
        }
        f.previously_killed = true;
        f.dragon_killed = true;
        f.dirty = true;
        self.sync_bar(f);
    }

    /// Ends the fight as if the dragon died.
    pub(crate) fn end_dragon_killed(&mut self) {
        let here = self.dims.active;
        if !fight_here(self) && !self.enter(END) {
            return;
        }
        self.with_fight(|g, f| g.dragon_killed_now(f));
        self.enter(here);
    }

    // End crystals whose box meets the block box of a block.
    fn crystals_at(&mut self, p: [i32; 3]) -> Vec<(i32, Uuid)> {
        let (lo, hi) = (
            Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])),
            Vec3::new(
                f64::from(p[0] + 1),
                f64::from(p[1] + 1),
                f64::from(p[2] + 1),
            ),
        );
        self.crystals_in(lo, hi)
    }

    fn crystals_in(&self, lo: Vec3, hi: Vec3) -> Vec<(i32, Uuid)> {
        self.entities
            .ids()
            .into_iter()
            .filter_map(|id| {
                let e = self.ent(id)?;
                let here = e.dim == self.dims.active && !e.removed;
                if !here || e.kind.name != "minecraft:end_crystal" {
                    return None;
                }
                let b = e.bbox();
                let meets = b.max.x > lo.x
                    && b.min.x < hi.x
                    && b.max.y > lo.y
                    && b.min.y < hi.y
                    && b.max.z > lo.z
                    && b.min.z < hi.z;
                meets.then_some((id, e.uuid))
            })
            .collect()
    }

    /// Crystals on top of the spikes.
    pub(crate) fn spike_crystals(&self) -> Vec<i32> {
        let seed = self.world_seed(self.dims.active);
        let (min, max) = magnetite_data::dims::y_range(self.dims.active);
        let mut out = Vec::new();
        for (cx, cz, r, _, _) in magnetite_worldgen::feature::end_spikes(seed) {
            let lo = Vec3::new(f64::from(cx - r), f64::from(min), f64::from(cz - r));
            let hi = Vec3::new(f64::from(cx + r), f64::from(max), f64::from(cz + r));
            out.extend(self.crystals_in(lo, hi).into_iter().map(|c| c.0));
        }
        out
    }

    // Crystals of the respawn sequence that still exist.
    fn respawn_crystal_ids(&self, f: &Fight) -> Vec<i32> {
        if f.respawn_crystals.is_empty() {
            return Vec::new();
        }
        self.entities
            .ids()
            .into_iter()
            .filter(|&id| {
                self.ent(id).is_some_and(|e| {
                    !e.removed
                        && e.kind.name == "minecraft:end_crystal"
                        && f.respawn_crystals.contains(&e.uuid)
                })
            })
            .collect()
    }

    // Looks for a crystal on each side of the portal and starts the respawn.
    fn try_respawn(&mut self, f: &mut Fight) {
        if !f.dragon_killed || f.stage.is_some() {
            return;
        }
        let o = match f.exit_portal {
            Some(o) => o,
            None => {
                if self.find_exit_portal(f).is_none() {
                    self.spawn_exit_portal(f, true);
                }
                match f.exit_portal {
                    Some(o) => o,
                    None => return,
                }
            }
        };
        let center = [o[0], o[1] + 1, o[2]];
        let mut crystals = Vec::new();
        for (dx, dz) in [(0, -3), (3, 0), (0, 3), (-3, 0)] {
            let found = self.crystals_at([center[0] + dx, center[1], center[2] + dz]);
            if found.is_empty() {
                return;
            }
            crystals.extend(found.into_iter().map(|c| c.1));
        }
        self.respawn_dragon(f, crystals);
    }

    /// Starts the respawn sequence with these crystals.
    pub(crate) fn respawn_dragon(&mut self, f: &mut Fight, crystals: Vec<Uuid>) {
        if !f.dragon_killed || f.stage.is_some() {
            return;
        }
        let stone = magnetite_block::state::default_of("minecraft:end_stone");
        let bedrock = magnetite_block::state::default_of("minecraft:bedrock");
        let portal = magnetite_block::state::default_of("minecraft:end_portal");
        while let Some(o) = self.find_exit_portal(f) {
            self.with_level(|level| {
                for x in -3..=3 {
                    for y in -1..=3 {
                        for z in -3..=3 {
                            let p = [o[0] + x, o[1] + y, o[2] + z];
                            let s = magnetite_block::Level::block(level, p);
                            if s == bedrock || s == portal {
                                set_block(level, p, stone, flags::ALL);
                            }
                        }
                    }
                }
            });
            // The column search would find nothing new once the bedrock is gone.
            if self.podium_at(o) {
                break;
            }
        }
        f.stage = Some(Stage::Start);
        f.respawn_time = 0;
        self.spawn_exit_portal(f, false);
        f.respawn_crystals = crystals;
        f.dirty = true;
    }

    // Points the beams of crystals at a block.
    fn beam(&mut self, ids: &[i32], target: Option<[i32; 3]>) {
        let value = MetaValue::OptionalBlockPos(target.map(|p| BlockPos {
            x: p[0],
            y: p[1],
            z: p[2],
        }));
        for &id in ids {
            if let Some(e) = self.entities.get_mut(id) {
                e.meta
                    .set(end_crystal::DATA_BEAM_TARGET.index, value.clone());
                e.needs_sync = true;
            }
        }
    }

    fn set_crystal_invulnerable(&mut self, id: i32, on: bool) {
        if let Some(e) = self.entities.get_mut(id) {
            e.nbt_rest
                .get_or_insert_with(Default::default)
                .insert("Invulnerable".into(), Tag::from(on));
        }
    }

    /// Frees the spike crystals of their beams and invulnerability.
    pub(crate) fn reset_spike_crystals(&mut self) {
        let ids = self.spike_crystals();
        for &id in &ids {
            self.set_crystal_invulnerable(id, false);
        }
        self.beam(&ids, None);
    }

    fn abort_respawn(&mut self, f: &mut Fight) {
        f.stage = None;
        f.respawn_time = 0;
        self.reset_spike_crystals();
        self.spawn_exit_portal(f, true);
        f.dirty = true;
    }

    /// Moves the sequence to a stage. The end stage brings the dragon.
    pub(crate) fn set_stage(&mut self, f: &mut Fight, stage: Stage) {
        f.respawn_time = 0;
        if stage == Stage::End {
            f.stage = None;
            f.dragon_killed = false;
            if let Some(dragon) = self.create_dragon(f) {
                let seen: Vec<i32> = f.bar.shown.iter().copied().collect();
                self.summoned_for(dragon, &seen);
            }
        } else {
            f.stage = Some(stage);
        }
        f.dirty = true;
    }

    // One tick of a respawn stage.
    fn stage_tick(&mut self, f: &mut Fight, stage: Stage, crystals: &[i32], time: i32) {
        let above = [0, DRAGON_SPAWN_Y, 0];
        match stage {
            Stage::Start => {
                self.beam(crystals, Some(above));
                self.set_stage(f, Stage::Preparing);
            }
            Stage::Preparing => {
                if time < 100 {
                    if time == 0 || time == 50 || time == 51 || time == 52 || time >= 95 {
                        self.entity_level_event(3001, above, 0);
                    }
                } else {
                    self.set_stage(f, Stage::Pillars);
                }
            }
            Stage::Pillars => {
                let start = time % 40 == 0;
                let end = time % 40 == 39;
                if !(start || end) {
                    return;
                }
                let spikes =
                    magnetite_worldgen::feature::end_spikes(self.world_seed(self.dims.active));
                let index = (time / 40) as usize;
                match spikes.get(index) {
                    Some(&(cx, cz, r, h, guarded)) => {
                        if start {
                            self.beam(crystals, Some([cx, h + 1, cz]));
                        } else {
                            self.rebuild_spike(cx, cz, r, h, guarded);
                        }
                    }
                    None if start => self.set_stage(f, Stage::Summoning),
                    None => {}
                }
            }
            Stage::Summoning => {
                if time >= 100 {
                    self.set_stage(f, Stage::End);
                    self.reset_spike_crystals();
                    for &id in crystals {
                        self.beam(&[id], None);
                        if let Some(pos) = self.ent(id).map(|e| e.pos) {
                            let ex = magnetite_entity::Explosion {
                                pos,
                                power: 6.0,
                                fire: false,
                                breaks_blocks: false,
                                source: Some(id),
                                direct: None,
                                by_player: false,
                                damage_kind: magnetite_entity::DamageSource::kind_of(
                                    "minecraft:explosion",
                                ),
                                interaction: magnetite_entity::ExplosionInteraction::None,
                                block: None,
                            };
                            self.explode_checked(ex, None, true);
                        }
                        self.remove_entity(id, Gone::Explode);
                    }
                } else if time >= 80 {
                    self.entity_level_event(3001, above, 0);
                } else if time == 0 {
                    self.beam(crystals, Some(above));
                } else if time < 5 {
                    self.entity_level_event(3001, above, 0);
                }
            }
            Stage::End => {}
        }
    }

    // Clears a spike.
    fn rebuild_spike(&mut self, cx: i32, cz: i32, r: i32, h: i32, guarded: bool) {
        for x in (cx - 10)..=(cx + 10) {
            for z in (cz - 10)..=(cz + 10) {
                self.ensure_chunk(chunk_of([x, 0, z]));
            }
        }
        self.with_level(|level| {
            for x in (cx - 10)..=(cx + 10) {
                for y in (h - 10)..=(h + 10) {
                    for z in (cz - 10)..=(cz + 10) {
                        set_block(level, [x, y, z], 0, flags::ALL);
                    }
                }
            }
        });
        let ex = magnetite_entity::Explosion {
            pos: Vec3::new(f64::from(cx) + 0.5, f64::from(h), f64::from(cz) + 0.5),
            power: 5.0,
            fire: false,
            breaks_blocks: true,
            source: None,
            direct: None,
            by_player: false,
            damage_kind: magnetite_entity::DamageSource::kind_of("minecraft:explosion"),
            interaction: magnetite_entity::ExplosionInteraction::Block,
            block: None,
        };
        self.explode_checked(ex, None, false);
        self.place_spike(cx, cz, r, h, guarded);
    }

    // Builds a spike with a crystal aiming at the arena center.
    fn place_spike(&mut self, cx: i32, cz: i32, r: i32, h: i32, guarded: bool) {
        let obsidian = magnetite_block::state::default_of("minecraft:obsidian");
        let bars = magnetite_block::state::default_of("minecraft:iron_bars");
        let min = magnetite_data::dims::type_of(self.dims.active).min_y;
        self.with_level(|level| {
            for x in (cx - r)..=(cx + r) {
                for z in (cz - r)..=(cz + r) {
                    let (dx, dz) = (f64::from(x - cx), f64::from(z - cz));
                    let inside = dx * dx + dz * dz <= f64::from(r * r + 1);
                    for y in min..=(h + 10) {
                        if inside && y < h {
                            set_block(level, [x, y, z], obsidian, flags::ALL);
                        } else if y > 65 {
                            set_block(level, [x, y, z], 0, flags::ALL);
                        }
                    }
                }
            }
            if guarded {
                use magnetite_block::state::with_flag;
                for dx in -2i32..=2 {
                    for dz in -2i32..=2 {
                        for dy in 0..=3 {
                            let (xs, zs, top) = (dx.abs() == 2, dz.abs() == 2, dy == 3);
                            if !(xs || zs || top) {
                                continue;
                            }
                            let xe = dx == -2 || dx == 2 || top;
                            let ze = dz == -2 || dz == 2 || top;
                            let mut s = with_flag(bars, "north", xe && dz != -2);
                            s = with_flag(s, "south", xe && dz != 2);
                            s = with_flag(s, "west", ze && dx != -2);
                            s = with_flag(s, "east", ze && dx != 2);
                            set_block(level, [cx + dx, h + dy, cz + dz], s, flags::ALL);
                        }
                    }
                }
            }
        });
        let mut tag = Compound::new();
        tag.insert("Invulnerable".into(), Tag::from(true));
        tag.insert(
            "beam_target".into(),
            Tag::IntArray(vec![0, DRAGON_SPAWN_Y, 0]),
        );
        let at = Vec3::new(f64::from(cx) + 0.5, f64::from(h + 1), f64::from(cz) + 0.5);
        if let Some(mut e) =
            magnetite_entity::nbt::entity_from_nbt("minecraft:end_crystal", at, &tag, 0)
        {
            e.yaw = magnetite_entity::entity_rng().next_float() * 360.0;
            e.uuid = Uuid::new_v4();
            let mut ge: GameEntity = magnetite_entity::spawned(e);
            ge.dim = self.dims.active;
            self.add_entity(ge);
        }
        let fire = magnetite_block::state::default_of("minecraft:fire");
        let bedrock = magnetite_block::state::default_of("minecraft:bedrock");
        self.with_level(|level| {
            set_block(level, [cx, h, cz], bedrock, flags::ALL);
            set_block(level, [cx, h + 1, cz], fire, flags::ALL);
        });
    }
}

impl Game {
    /// Builds the podium around its center block with the exit portal open or closed.
    pub(crate) fn place_podium(&mut self, o: [i32; 3], active: bool) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                self.ensure_chunk(ChunkPos::new(dx, dz));
            }
        }
        let bedrock = magnetite_block::state::default_of("minecraft:bedrock");
        let (stone, portal) = (
            magnetite_block::state::default_of("minecraft:end_stone"),
            magnetite_block::state::default_of("minecraft:end_portal"),
        );
        let torch = magnetite_block::state::default_of("minecraft:wall_torch");
        self.with_level(|level| {
            let close = |p: [i32; 3], r: f64| {
                let d: f64 = (0..3).map(|i| ((p[i] - o[i]) as f64).powi(2)).sum();
                d < r * r
            };
            for x in o[0] - 4..=o[0] + 4 {
                for yy in o[1] - 1..=o[1] + 32 {
                    for z in o[2] - 4..=o[2] + 4 {
                        let p = [x, yy, z];
                        let rim = close(p, 2.5);
                        if !(rim || close(p, 3.5)) {
                            continue;
                        }
                        let st = if yy < o[1] {
                            if rim { bedrock } else { stone }
                        } else if yy > o[1] {
                            0
                        } else if !rim {
                            bedrock
                        } else if active {
                            portal
                        } else {
                            0
                        };
                        set_block(level, p, st, flags::ALL);
                    }
                }
            }
            for dy in 0..4 {
                set_block(level, [o[0], o[1] + dy, o[2]], bedrock, flags::ALL);
            }
            for (dx, dz, facing) in [
                (0, -1, "north"),
                (0, 1, "south"),
                (-1, 0, "west"),
                (1, 0, "east"),
            ] {
                let st = magnetite_block::state::with(torch, "facing", facing);
                set_block(level, [dx, o[1] + 2, dz], st, flags::ALL);
            }
        });
    }

    /// Builds a gateway frame with its block entity.
    pub(crate) fn spawn_gateway(&mut self, o: [i32; 3], exit: Option<[i32; 3]>) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                self.ensure_chunk(chunk_of([o[0] + dx, 0, o[2] + dz]));
            }
        }
        let bedrock = magnetite_block::state::default_of("minecraft:bedrock");
        let gate = magnetite_block::state::default_of("minecraft:end_gateway");
        self.with_level(|level| {
            for x in -1..=1 {
                for y in -2..=2i32 {
                    for z in -1..=1 {
                        let (sx, sy, sz) = (x == 0, y == 0, z == 0);
                        let end = y.abs() == 2;
                        let st = if sx && sy && sz {
                            gate
                        } else if sy {
                            0
                        } else if (end && sx && sz) || ((sx || sz) && !end) {
                            bedrock
                        } else {
                            0
                        };
                        set_block(level, [o[0] + x, o[1] + y, o[2] + z], st, flags::ALL);
                    }
                }
            }
        });
        let mut data = Compound::new();
        data.insert("Age".into(), Tag::Long(0));
        if let Some(e) = exit {
            data.insert("exit_portal".into(), Tag::IntArray(e.to_vec()));
            data.insert("ExactTeleport".into(), Tag::Byte(1));
        }
        if let Some(c) = self.chunks.get_mut(&chunk_of(o)) {
            let be = BlockEntity {
                kind: "minecraft:end_gateway".into(),
                data,
            };
            c.inner_mut()
                .set_block_entity(o[0] & 15, o[1], o[2] & 15, be);
        }
    }

    /// Where a gateway sends entities.
    pub(crate) fn gateway_exit(&mut self, gate: [i32; 3]) -> Option<[f64; 3]> {
        let saved = self.chunks.get_mut(&chunk_of(gate)).and_then(|c| {
            c.inner_mut()
                .block_entity(gate[0] & 15, gate[1], gate[2] & 15)
                .cloned()
        });
        if let Some(Tag::IntArray(a)) = saved.as_ref().and_then(|b| b.data.get("exit_portal"))
            && a.len() == 3
        {
            let exact = saved
                .as_ref()
                .and_then(|b| b.data.get("ExactTeleport"))
                .and_then(Tag::as_i64)
                .is_some_and(|v| v != 0);
            let mut at = [a[0], a[1], a[2]];
            if !exact {
                at = self.gateway_landing(at);
            }
            return Some([
                f64::from(at[0]) + 0.5,
                f64::from(at[1]),
                f64::from(at[2]) + 0.5,
            ]);
        }
        // Only the end looks for an exit of its own.
        if !fight_here(self) {
            return None;
        }
        // Walk out from the gateway toward the outer islands until there is end stone.
        let (dx, dz) = (gate[0] as f64, gate[2] as f64);
        let len = (dx * dx + dz * dz).sqrt().max(1.0);
        let dir = [dx / len, dz / len];
        let stone = magnetite_block::state::default_of("minecraft:end_stone");
        let has_stone = |g: &mut Game, p: [f64; 2]| {
            let c = ChunkPos::new((p[0].floor() as i32) >> 4, (p[1].floor() as i32) >> 4);
            g.ensure_chunk(c);
            (0..16).any(|i| {
                (0..16).any(|j| {
                    (0..256)
                        .step_by(4)
                        .any(|y| g.bs([c.x * 16 + i, y, c.z * 16 + j]) == stone)
                })
            })
        };
        let mut at = [dir[0] * 1024.0, dir[1] * 1024.0];
        let mut steps = 15;
        while !has_stone(self, at) && steps > 0 {
            at = [at[0] - dir[0] * 16.0, at[1] - dir[1] * 16.0];
            steps -= 1;
        }
        let mut best = ([at[0].floor() as i32, 0, at[1].floor() as i32], -1);
        let c = ChunkPos::new(best.0[0] >> 4, best.0[2] >> 4);
        for i in 0..16 {
            for j in 0..16 {
                for y in (0..256).rev() {
                    let p = [c.x * 16 + i, y, c.z * 16 + j];
                    if self.bs(p) == stone {
                        if y > best.1 {
                            best = (p, y);
                        }
                        break;
                    }
                }
            }
        }
        let exit = [best.0[0], best.1.max(60) + 10, best.0[2]];
        self.spawn_gateway(exit, Some(gate));
        // Remember the exit on the entry gateway.
        if let Some(c) = self.chunks.get_mut(&chunk_of(gate))
            && let Some(be) = c
                .inner_mut()
                .block_entity_mut(gate[0] & 15, gate[1], gate[2] & 15)
        {
            be.data
                .insert("exit_portal".into(), Tag::IntArray(exit.to_vec()));
        }
        Some([exit[0] as f64 + 0.5, exit[1] as f64, exit[2] as f64 + 0.5])
    }
}

impl Game {
    // The place on top of the highest full block around an exit.
    fn gateway_landing(&mut self, exit: [i32; 3]) -> [i32; 3] {
        let around = [exit[0], exit[1] + 2, exit[2]];
        for cx in ((around[0] - 5) >> 4)..=((around[0] + 5) >> 4) {
            for cz in ((around[2] - 5) >> 4)..=((around[2] + 5) >> 4) {
                self.ensure_chunk(ChunkPos::new(cx, cz));
            }
        }
        let ty = magnetite_data::dims::type_of(self.dims.active);
        let (min, max) = (ty.min_y, ty.min_y + ty.height);
        let bedrock = magnetite_block::state::default_of("minecraft:bedrock");
        let mut tallest: Option<[i32; 3]> = None;
        for dx in -5..=5 {
            for dz in -5..=5 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                let low = tallest.map_or(min, |t| t[1]);
                let top = (low + 1..max).rev().find(|&y| {
                    let s = self.bs([around[0] + dx, y, around[2] + dz]);
                    s != bedrock
                        && magnetite_data::blocks::collision_boxes(s)
                            == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
                });
                if let Some(y) = top {
                    tallest = Some([around[0] + dx, y, around[2] + dz]);
                }
            }
        }
        let t = tallest.unwrap_or(around);
        [t[0], t[1] + 1, t[2]]
    }
}

/// Kinds of op 137.
mod kind {
    pub const GET: i32 = 0;
    pub const GENERATE_PORTAL: i32 = 1;
    pub const SET_KILLED: i32 = 2;
    pub const RESPAWN: i32 = 3;
    pub const SET_PHASE: i32 = 4;
    pub const RESET_CRYSTALS: i32 = 5;
    pub const NEW_GATEWAY: i32 = 6;
    pub const GATEWAY_AT: i32 = 7;
    pub const BAR_SET: i32 = 8;
    pub const BAR_PLAYER: i32 = 9;
    pub const BAR_CLEAR: i32 = 10;
}

impl crate::host::GameHost {
    /// The dragon fight of an end world. Everything runs in the main window.
    pub(crate) fn dragon_call(
        &self,
        world: i32,
        r: &mut magnetite_jvm::wire::WireReader<'_>,
        w: &mut magnetite_jvm::wire::WireWriter,
    ) -> Result<(), i32> {
        let dim = self.world_dim(world).ok_or(-1)?;
        let kind = r.int().ok_or(-1)?;
        let mut args = Vec::new();
        let mut text = String::new();
        match kind {
            kind::RESPAWN => {
                let n = r.int().ok_or(-1)?;
                args.push(n);
                for _ in 0..n.max(0) {
                    args.push(r.int().ok_or(-1)?);
                }
            }
            kind::BAR_SET => {
                let field = r.int().ok_or(-1)?;
                args.push(field);
                if field == 0 {
                    text = r.str().ok_or(-1)?.to_owned();
                } else {
                    args.push(r.int().ok_or(-1)?);
                }
            }
            kind::GATEWAY_AT => {
                for _ in 0..3 {
                    args.push(r.int().ok_or(-1)?);
                }
            }
            kind::GENERATE_PORTAL | kind::SET_KILLED | kind::SET_PHASE => {
                args.push(r.int().ok_or(-1)?);
            }
            kind::BAR_PLAYER => {
                args.push(r.int().ok_or(-1)?);
                args.push(r.int().ok_or(-1)?);
            }
            kind::GET | kind::RESET_CRYSTALS | kind::NEW_GATEWAY | kind::BAR_CLEAR => {}
            _ => return Err(-1),
        }
        crate::world_access::game_mut(|g| {
            g.with_dim(dim, |g| {
                g.with_fight(|g, f| g.dragon_kind(f, kind, &args, &text, w))
                    .unwrap_or(Err(-1))
            })
        })
        .ok_or(crate::host_ops::NOT_NOW)?
        .ok_or(-1)?
    }
}

impl Game {
    fn dragon_kind(
        &mut self,
        f: &mut Fight,
        kind: i32,
        args: &[i32],
        text: &str,
        w: &mut magnetite_jvm::wire::WireWriter,
    ) -> Result<(), i32> {
        match kind {
            kind::GET => {
                let dragon = self.fight_dragon(f).unwrap_or(-1);
                w.int(dragon);
                match f.exit_portal {
                    Some(p) => w.int(1).int(p[0]).int(p[1]).int(p[2]),
                    None => w.int(0),
                };
                w.int(i32::from(f.previously_killed))
                    .int(f.stage.map_or(5, Stage::id))
                    .int((GATEWAY_COUNT - f.gateways.len().min(GATEWAY_COUNT)) as i32);
                let respawn = self.respawn_crystal_ids(f);
                w.int(respawn.len() as i32);
                for id in respawn {
                    w.int(id);
                }
                let healing = self.spike_crystals();
                w.int(healing.len() as i32);
                for id in healing {
                    w.int(id);
                }
                let b = &f.bar;
                w.str(&b.name.to_json().to_string())
                    .int(b.color)
                    .int(b.overlay)
                    .int(i32::from(b.flags))
                    .int(b.progress.to_bits() as i32)
                    .int(i32::from(b.visible))
                    .int(b.players.len() as i32);
                for &p in &b.players {
                    w.int(p);
                }
            }
            kind::GENERATE_PORTAL => {
                if f.exit_portal.is_some() && self.find_exit_portal(f).is_some() {
                    w.int(0);
                } else {
                    self.spawn_exit_portal(f, args[0] != 0);
                    w.int(1);
                }
            }
            kind::SET_KILLED => {
                f.previously_killed = args[0] != 0;
                f.dirty = true;
            }
            kind::RESPAWN => {
                // A living dragon or a running respawn blocks it.
                if !f.previously_killed || !f.dragon_killed || f.stage.is_some() {
                    w.int(0);
                    return Ok(());
                }
                if f.exit_portal.is_none() && self.find_exit_portal(f).is_none() {
                    self.spawn_exit_portal(f, true);
                }
                let crystals: Vec<Uuid> = if args[0] < 0 {
                    Vec::new()
                } else {
                    args[1..]
                        .iter()
                        .filter_map(|&id| {
                            self.ent(id)
                                .filter(|e| e.kind.name == "minecraft:end_crystal")
                                .map(|e| e.uuid)
                        })
                        .collect()
                };
                self.respawn_dragon(f, crystals);
                w.int(i32::from(f.stage.is_some()));
            }
            kind::SET_PHASE => {
                let stage = Stage::of_id(args[0]).ok_or(-1)?;
                if f.stage.is_none() {
                    w.int(0);
                } else {
                    self.set_stage(f, stage);
                    w.int(1);
                }
            }
            kind::RESET_CRYSTALS => self.reset_spike_crystals(),
            kind::NEW_GATEWAY => {
                w.int(i32::from(self.spawn_next_gateway(f)));
            }
            kind::GATEWAY_AT => self.gateway_at([args[0], args[1], args[2]]),
            kind::BAR_SET => {
                let b = &mut f.bar;
                match args[0] {
                    0 => b.name = Component::from_json_str(text),
                    1 => b.color = args[1].clamp(0, 6),
                    2 => b.overlay = args[1].clamp(0, 4),
                    3 => b.flags = (args[1] & 7) as u8,
                    4 => b.progress = f32::from_bits(args[1] as u32).clamp(0.0, 1.0),
                    5 => b.visible = args[1] != 0,
                    _ => return Err(-1),
                }
                self.sync_bar(f);
            }
            kind::BAR_PLAYER => {
                if args[1] != 0 {
                    f.bar.players.insert(args[0]);
                } else {
                    f.bar.players.remove(&args[0]);
                }
                self.sync_bar(f);
            }
            kind::BAR_CLEAR => {
                f.bar.players.clear();
                self.sync_bar(f);
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_data::dims::{END, OVERWORLD};

    #[test]
    fn a_fight_counts_only_what_is_in_its_world() {
        let mut s = crate::game::test_server::TestServer::new("fight-own-world");
        let seed = s.game.world_seed(END);
        let (x, z, ..) = magnetite_worldgen::feature::end_spikes(seed)[0];
        let at = [f64::from(x) + 0.5, 100.0, f64::from(z) + 0.5];
        let kinds = ["minecraft:end_crystal", "minecraft:ender_dragon"];
        let mut put = |dim: u8| {
            let g = &mut s.game;
            kinds.map(|k| g.with_dim(dim, |g| g.summon(k, at)).flatten().expect(k))
        };
        let far = put(OVERWORLD);
        let near = put(END);
        for (dim, [crystal, dragon]) in [(OVERWORLD, far), (END, near)] {
            s.game.with_dim(dim, |g| {
                let dragons: Vec<i32> = g.dragons().iter().map(|d| d.0).collect();
                let area = [-1.0, 3.0].map(|d| Vec3::from_array(at.map(|c| c + d)));
                let crystals = g.crystals_in(area[0], area[1]);
                assert_eq!(dragons, [dragon]);
                assert_eq!(crystals.iter().map(|c| c.0).collect::<Vec<_>>(), [crystal]);
            });
        }
    }

    #[test]
    fn gateways_shuffle_like_vanilla_init() {
        let g = shuffled(12345);
        let mut sorted = g.clone();
        sorted.sort();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());
        assert_eq!(g, shuffled(12345));
        assert_ne!(g, shuffled(54321));
    }

    #[test]
    fn saved_fight_round_trips() {
        let mut f = Fight::read(None, 7);
        assert!(f.needs_state_scanning);
        f.previously_killed = true;
        f.dragon_killed = true;
        f.stage = Some(Stage::Pillars);
        f.respawn_time = 33;
        f.exit_portal = Some([0, 64, 0]);
        let u = Uuid::from_u128(0x1234_5678_9abc_def0_0fed_cba9_8765_4321);
        f.dragon_uuid = Some(u);
        f.respawn_crystals = vec![u];
        let back = Fight::read(Some(&f.write()), 7);
        assert!(back.previously_killed && back.dragon_killed);
        assert_eq!(back.stage, Some(Stage::Pillars));
        assert_eq!(back.respawn_time, 33);
        assert_eq!(back.exit_portal, Some([0, 64, 0]));
        assert_eq!(back.dragon_uuid, Some(u));
        assert_eq!(back.respawn_crystals, vec![u]);
        assert_eq!(back.gateways, f.gateways);
        assert_eq!(Stage::of_id(2), Some(Stage::Pillars));
        assert_eq!(Stage::Summoning.id(), 3);
    }

    use crate::game::test_server::TestServer;
    use magnetite_entity::DamageSource;

    // The fight dragon of a world whose only player stands in the end.
    fn fight(name: &str) -> (TestServer, i32, i32) {
        let (mut s, player, _) = crate::mob_world::tests::world(name);
        s.game
            .run_console_capture("execute in minecraft:the_end run tp @a 0 90 0");
        let dragon = |s: &TestServer| {
            let mut found = s.game.entities.ids().into_iter();
            found.find(|id| s.game.ent(*id).is_some_and(|e| e.is_dragon()))
        };
        for _ in 0..200 {
            s.tick();
            s.drain();
            if let Some(id) = dragon(&s) {
                s.tick();
                return (s, player, id);
            }
        }
        panic!("no dragon came");
    }

    fn health(s: &TestServer, id: i32) -> f32 {
        let mob = s.game.ent(id).and_then(|e| e.mob());
        mob.map_or(0.0, |m| m.health)
    }

    #[test]
    fn a_crystal_heals_its_dragon_and_hurts_it_when_it_breaks() {
        let (mut s, player, dragon) = fight("end-crystal");
        assert_eq!(
            s.game
                .ent(dragon)
                .and_then(|e| e.dragon())
                .map(|d| d.phase()),
            Some(Phase::Hold)
        );
        // Only the crystal of this test is near.
        for id in s.game.entities.ids() {
            let tower = |e: &GameEntity| e.kind.name == "minecraft:end_crystal";
            if s.game.ent(id).is_some_and(tower) {
                s.game.with_dim(END, |g| g.remove_entity(id, Gone::Quiet));
            }
        }
        let m = s.game.entities.get_mut(dragon).and_then(|e| e.mob_mut());
        m.expect("the dragon").health = 150.0;
        let mut healer = None;
        for _ in 0..600 {
            let at = s.game.ent(dragon).expect("the dragon").pos;
            let crystal = s.game.with_dim(END, |g| {
                g.summon("minecraft:end_crystal", [at.x, at.y - 8.0, at.z])
            });
            s.tick();
            s.drain();
            healer = s
                .game
                .ent(dragon)
                .and_then(|e| e.dragon())
                .and_then(|d| d.crystal());
            if healer.is_some() {
                break;
            }
            if let Some(id) = crystal.flatten() {
                s.game.with_dim(END, |g| g.remove_entity(id, Gone::Quiet));
            }
        }
        let healer = healer.expect("a crystal heals the dragon");
        let before = health(&s, dragon);
        let at = s.game.ent(healer).expect("the crystal").pos;
        let mut arrow = DamageSource::projectile("minecraft:arrow", Some(player), true, at);
        arrow.by_player = true;
        s.game.with_dim(END, |g| g.hurt_entity(healer, arrow, 5.0));
        assert!(s.game.ent(healer).is_none_or(|e| e.removed));
        // The blast and the crystal add up to ten with some rounding.
        let lost = before - health(&s, dragon);
        assert!(lost > 9.99, "the dragon lost {lost}");
    }

    #[test]
    fn the_death_of_the_dragon_opens_the_portal() {
        let (mut s, player, dragon) = fight("end-death");
        let at = s.game.ent(dragon).expect("the dragon").pos;
        let blow = DamageSource::player_attack(player, at);
        s.game
            .with_dim(END, |g| g.hurt_entity_hit(dragon + 1, blow, 5000.0));
        let phase = s.game.ent(dragon).and_then(|e| e.dragon());
        assert_eq!(phase.map(|d| d.phase()), Some(Phase::Dying));
        assert_eq!(health(&s, dragon), 1.0, "it flies home first");
        let killed = |s: &mut TestServer| {
            s.game
                .with_dim(END, |g| g.with_fight(|_, f| f.previously_killed))
                .flatten()
        };
        assert_eq!(killed(&mut s), Some(false));
        for _ in 0..1200 {
            s.tick();
            s.drain();
            if s.game.ent(dragon).is_none() {
                break;
            }
        }
        assert!(s.game.ent(dragon).is_none(), "the dragon is gone");
        assert_eq!(killed(&mut s), Some(true));
        let xp: i32 = s
            .game
            .entities
            .ids()
            .into_iter()
            .filter_map(|id| s.game.ent(id)?.orb().map(|o| o.value * o.count))
            .sum();
        assert!(xp > 0, "it leaves experience");
        let open = s
            .game
            .with_dim(END, |g| g.with_fight(|g, f| g.has_active_exit_portal(f)));
        assert_eq!(open.flatten(), Some(true));
    }
}
