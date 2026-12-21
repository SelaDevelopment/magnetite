// World side of the ender dragon and the wither.

use crate::game::Game;
use crate::survival::effects;
use crate::vehicles::potions::apply_effect;
use magnetite_block::items::stack::in_tag;
use magnetite_entity::entity_events::{
    EffectCause, Who, cause, listening_target, reason, target_who,
};
use magnetite_entity::gameevent::{Emission, GameEvent, Source};
use magnetite_entity::mob::BossBar;
use magnetite_entity::mob::feud::Call;
use magnetite_entity::{
    Aabb, DamageSource, Effect, EffectApply, EffectSpec, GameOp, Gone, Vec3, mth,
};
use magnetite_protocol::packets::play::{BossEvent, BossEventOp};
use magnetite_text::Component;
use std::collections::{BTreeSet, HashMap, HashSet};
use uuid::Uuid;

/// The level event of a wither that breaks blocks.
const WITHER_BREAK: i32 = 1022;

/// The block a broken block leaves.
pub(crate) fn fluid_left(state: u32) -> u32 {
    use magnetite_data::blocks::{Fluid, fluid};
    let name = match fluid(state) {
        Fluid::Water => "minecraft:water",
        Fluid::Lava => "minecraft:lava",
        Fluid::None => "minecraft:air",
    };
    magnetite_block::state::default_of(name)
}

// Block ids a block tag protects.
fn immune_ids(tag: &str) -> HashSet<i32> {
    magnetite_data::network::tags()
        .get("minecraft:block")
        .and_then(|t| t.get(tag))
        .map(|v| v.iter().copied().collect())
        .unwrap_or_default()
}

impl Game {
    /// Carries out a world change that a boss asked for.
    pub(crate) fn game_op(&mut self, op: GameOp) {
        match op {
            GameOp::Comparators(at) => self.with_level(|level| {
                magnetite_block::update_neighbour_for_output_signal(level, at, 0);
            }),
            GameOp::DragonKilled(uuid) => self.fight_dragon_died(uuid),
            GameOp::Award(award) => self.award(award),
            GameOp::SkullDropped(creeper) => {
                let creeper = self.entities.get_mut(creeper);
                if let Some(m) = creeper.and_then(|e| e.mob_mut()) {
                    m.x.skull_dropped = true;
                }
            }
            GameOp::Reputation { villager, by, deed } => self.reputation(villager, by, deed),
            GameOp::CrystalBroke { id, uuid, pos, src } => {
                self.crystal_broke((id, uuid), pos, &src);
            }
            GameOp::Singe { id } => self.singe(id),
            GameOp::GlobalEvent { event, pos } => self.global_level_event(event, pos),
            GameOp::PlaceSnow { pos, by } => self.place_snow(pos, by),
            GameOp::JoinOwner(pet) => self.join_owner(pet),
            GameOp::OpenBook { player, hand } => self.open_book(player, hand),
            GameOp::ShowProfile { player, avatar } => self.show_profile(player, avatar),
            GameOp::FindTreasure(dolphin) => self.find_treasure(dolphin),
            GameOp::PearlLanded { pearl, owner, to } => self.pearl_landed(pearl, owner, to),
            GameOp::Stray {
                id,
                diameter,
                directed,
            } => self.stray(id, diameter, directed),
            GameOp::RidersFall { id, fall } => self.riders_fall(id, fall),
            GameOp::DealtLess {
                by,
                resisted,
                absorbed,
            } => {
                if let Some(p) = self.entities.get_mut(by).filter(|p| p.is_player()) {
                    for (stat, amount) in [
                        ("minecraft:damage_dealt_resisted", resisted),
                        ("minecraft:damage_dealt_absorbed", absorbed),
                    ] {
                        if amount > 0.0 {
                            crate::stats::damage(p, stat, amount);
                        }
                    }
                }
            }
            GameOp::NoteVictim { attacker, victim } => {
                let tick = self.tick;
                if let Some(a) = self.entities.get_mut(attacker) {
                    crate::combat::note_victim(a, Some(victim), tick);
                }
            }
            GameOp::Reinforce { zombie, target } => {
                crate::mob_world::reinforce(self, zombie, target);
            }
            GameOp::Graze { pos } => self.graze(pos),
            GameOp::LightningEnd { bolt, pos } => self.lightning_end(bolt, pos),
            GameOp::LightningFire {
                bolt,
                pos,
                first,
                lights,
            } => {
                self.lightning_fire(bolt, pos.to_array(), first, lights);
            }
            GameOp::EyeOfEnder { player, hand } => self.eye_request(player, hand),
            GameOp::CureZombieVillager { zombie } => self.cure_zombie_villager(zombie),
            GameOp::HorseTamed { horse, player } => self.horse_tamed(horse, player),
            GameOp::VillagerGossip { villager, target } => self.villager_gossip(villager, target),
            GameOp::LevelEvent { event, pos, data } => self.entity_level_event(event, pos, data),
            GameOp::Sting {
                fish,
                target,
                state,
            } => self.sting(fish, target, state),
            GameOp::Hiss { cat } => {
                let mut fx = Vec::new();
                if let Some(e) = self.entities.get_mut(cat) {
                    e.hiss(&mut fx);
                }
                self.apply_effects(fx);
            }
            GameOp::AxolotlSaves { axolotl, prey } => self.axolotl_thanks(axolotl, prey),
            GameOp::Tongue { frog, prey, bite } => self.frog_tongue(frog, prey, bite),
            GameOp::ElderCurse { mob } => self.elder_curse(mob),
            GameOp::Wololo { sheep } => self.wololo(sheep),
            GameOp::RaidLeader { mob } => self.raids.lead(mob),
            GameOp::Rally { mob, target, angry } => {
                self.retarget(mob, target, reason::FOLLOW_LEADER);
                if angry && let Some(e) = self.entities.get_mut(mob) {
                    e.raise_weapon();
                }
            }
            GameOp::JoinRaid { mob, leader } => crate::raids::enlist(self, mob, leader),
            GameOp::FollowPatrol { mob, to } => {
                if let Some(e) = self.entities.get_mut(mob) {
                    e.set_patrol_target(to);
                }
            }
            GameOp::UniversalAnger { mob } => self.universal_anger(mob),
            GameOp::Feud { mob, call } => self.feud_call(mob, call),
            GameOp::HuntHoglin { piglin, hoglin } => self.hunt_hoglin(piglin, hoglin),
            GameOp::Robbery { player, seen } => self.robbery(player, seen),
            GameOp::Shove { by, area, step } => self.shove(by, &area, step),
            GameOp::Unframe { map, frame, block } => {
                if let Some(m) = self.maps.lock().get(map) {
                    m.unframe(frame, block);
                }
            }
            GameOp::PlayerDied { uuid, pos } => self.forgive_dead_player(uuid, pos),
            GameOp::GeyserLift {
                target,
                sulfur,
                mouth,
                most,
            } => self.geyser_lift(target, sulfur, mouth, most),
            GameOp::LieDown { player, bed } => self.lie_down(player, bed),
            GameOp::LeaveBed { player, bed } => self.leave_bed(player, bed),
            GameOp::BedTaken { player, bed } => self.bed_taken(player, bed),
            GameOp::ClickPortal { player, at } => self.click_portal(player, at),
            GameOp::CreakingHurt { heart } => self.with_level(|lvl| {
                magnetite_block::blocks::creaking_hurt(lvl, heart);
            }),
            GameOp::PrimeSulfur {
                cube,
                imminent,
                powered_only,
            } => crate::sulfur::prime(self, cube, imminent, powered_only),
            GameOp::WindBurst {
                pos,
                source,
                owner,
                breeze,
                size,
                ..
            } => self.wind_burst(crate::wind::Burst {
                pos,
                source,
                owner,
                breeze,
                size: Some(size),
                custom: None,
            }),
            GameOp::BreakBlocks {
                area,
                immune,
                drops,
                by,
            } => self.break_blocks(area, immune, drops, by),
            GameOp::DestroyBlock { pos, from, by } => self.destroy_by_mob(pos, from, by),
            op @ (GameOp::PoiTake { .. }
            | GameOp::PoiRelease { .. }
            | GameOp::VillagerNote { .. }
            | GameOp::SetBlock { .. }
            | GameOp::BedOccupied { .. }
            | GameOp::DoorOpen { .. }
            | GameOp::Harvest { .. }
            | GameOp::RingBell { .. }
            | GameOp::VillagerBreed { .. }
            | GameOp::SummonGolem { .. }) => self.villager_op(op),
            op @ (GameOp::Redirect { .. } | GameOp::SkullHit { .. } | GameOp::Kindle { .. }) => {
                self.fireball_op(op)
            }
            GameOp::Melee {
                attacker,
                target,
                damage,
            } => crate::combat::mob_melee(self, attacker, target, damage),
            GameOp::Charge { mob, used } => crate::combat::mob_charge(self, mob, used),
            GameOp::MobWork(w) => crate::mob_gear::mob_work(self, w),
            GameOp::Convert { mob, how } => self.convert_mob(mob, how),
            GameOp::Grief(g) => self.grief(g),
            GameOp::Herd(op) => self.herd(op),
        }
    }

    // A frog pulls its prey closer or swallows it.
    fn frog_tongue(&mut self, frog: i32, prey: i32, bite: Option<f32>) {
        let Some(at) = self.ent(frog).map(|f| f.pos) else {
            return;
        };
        let Some(t) = self.entities.get_mut(prey).filter(|t| t.is_alive()) else {
            return;
        };
        let Some(damage) = bite else {
            t.vel = (at - t.pos).normalize() * 0.75;
            t.needs_sync = true;
            return;
        };
        crate::combat::mob_melee(self, frog, prey, damage);
        if self.ent(prey).is_some_and(|t| !t.is_alive()) {
            self.apply_effects(vec![Effect::Remove(prey, Gone::Death)]);
        }
    }

    /// A mob goes after an entity when plugins agree.
    pub(crate) fn retarget(&mut self, mob: i32, target: i32, why: &str) {
        let Some(t) = self.ent(target).filter(|t| t.is_alive()) else {
            return;
        };
        let Some(m) = self.ent(mob).filter(|m| m.is_alive()) else {
            return;
        };
        if m.mob().is_some_and(|x| x.x.target == Some(target)) {
            return;
        }
        let next = if listening_target() {
            match target_who(Who::of(m), Some(Who::of(t)), why) {
                Some(next) => next,
                None => return,
            }
        } else {
            Some(target)
        };
        if let Some(x) = self.entities.get_mut(mob).and_then(|m| m.mob_mut()) {
            x.x.target = next;
        }
    }

    /// Mobs still without a target take on the attacker.
    pub(crate) fn alert_others(&mut self, from: i32, target: i32, mobs: Vec<i32>) {
        let Some(t) = self.ent(target).filter(|t| t.is_alive()) else {
            return;
        };
        let attacker = Who::of(t);
        let teams = Some(&self.world.cmd.scoreboard);
        // Pets only come to the help of pets of the same owner.
        let owner = self.ent(from).and_then(|f| f.owner_uuid());
        let friend = |id: &i32| {
            self.ent(*id)
                .is_none_or(|m| m.owner_uuid() != owner || crate::combat::allied(teams, m, t))
        };
        let mobs: Vec<i32> = mobs.into_iter().filter(|id| !friend(id)).collect();
        for id in mobs {
            let Some(m) = self.entities.get_mut(id) else {
                continue;
            };
            if m.removed || !m.is_alive() || m.mob().is_none_or(|x| x.x.target.is_some()) {
                continue;
            }
            let next = if listening_target() {
                let why = reason::TARGET_ATTACKED_NEARBY_ENTITY;
                match target_who(Who::of(m), Some(attacker), why) {
                    Some(next) => next,
                    None => continue,
                }
            } else {
                Some(target)
            };
            if let Some(x) = m.mob_mut() {
                x.x.target = next;
            }
        }
    }

    // A neutral mob forgets its target and turns on every player.
    fn universal_anger(&mut self, mob: i32) {
        let now = self.world.game_time;
        if let Some(m) = self.entities.get_mut(mob).filter(|m| m.is_alive()) {
            m.refresh_universal_anger(now);
        }
    }

    // Nobody is called to a hoglin that must not be hunted.
    fn feud_call(&mut self, mob: i32, call: Call) {
        if let Call::Attack(target) = call
            && let Some(h) = self.ent(target)
            && h.kind.name == "minecraft:hoglin"
            && !h.huntable()
        {
            return;
        }
        if let Some(m) = self.entities.get_mut(mob).filter(|m| m.is_alive()) {
            m.hear(call);
        }
    }

    // Piglins hunt together when none of them hunted lately.
    fn hunt_hoglin(&mut self, piglin: i32, hoglin: i32) {
        if !self
            .ent(hoglin)
            .is_some_and(|h| h.huntable() && h.is_alive())
        {
            return;
        }
        let Some(party) = self.ent(piglin).map(|p| p.hunting_party()) else {
            return;
        };
        let tired = |id: &i32| self.ent(*id).is_some_and(|p| p.rests_from_hunting());
        if party.iter().any(tired) {
            return;
        }
        self.feud_call(piglin, Call::Hunt(hoglin));
        for other in party {
            self.feud_call(other, Call::Attack(hoglin));
            self.feud_call(other, Call::Rest);
        }
    }

    // Piglins around a player mind what it does to their gold.
    fn robbery(&mut self, player: i32, seen: bool) {
        let Some(area) = self
            .ent(player)
            .filter(|p| p.is_player())
            .map(|p| p.bbox().inflate(16.0, 16.0, 16.0))
        else {
            return;
        };
        for id in self.ids_in(&area) {
            let near = |m: &&mut crate::game::GameEntity| {
                m.kind.name == "minecraft:piglin" && m.bbox().intersects(&area)
            };
            if let Some(m) = self.entities.get_mut(id).filter(near) {
                m.hear(Call::Robbed { player, seen });
            }
        }
    }

    // Neutral mobs around a dead player calm down when the rule says so.
    fn forgive_dead_player(&mut self, uuid: uuid::Uuid, pos: Vec3) {
        let rule = magnetite_command::rules::id::FORGIVE_DEAD_PLAYERS;
        if !self.world.cmd.rules.bool(rule) {
            return;
        }
        let corner = Vec3::new(pos.x.floor(), pos.y.floor(), pos.z.floor());
        let area = Aabb::new(corner, corner + Vec3::new(1.0, 1.0, 1.0)).inflate(32.0, 10.0, 32.0);
        for id in self.ids_in(&area) {
            if let Some(m) = self.entities.get_mut(id) {
                m.forgive(uuid);
            }
        }
    }

    // An evoker spell turns a blue sheep red.
    fn wololo(&mut self, sheep: i32) {
        const RED: u8 = 14;
        let Some(e) = self.entities.get_mut(sheep) else {
            return;
        };
        if !e.is_alive() {
            return;
        }
        let Some(m) = e.mob_mut() else {
            return;
        };
        m.sheep_color = RED;
        let sheared = m.sheared;
        e.meta.set(
            magnetite_data::entity_data::sheep::DATA_WOOL_ID.index,
            magnetite_protocol::types::MetaValue::Byte(RED as i8 | if sheared { 0x10 } else { 0 }),
        );
    }

    // Vanilla EatBlockGoal tick. The goal already checked mob griefing through the change event.
    fn graze(&mut self, p: [i32; 3]) {
        let here = self.bs(p);
        let below = [p[0], p[1] - 1, p[2]];
        self.with_level(|level| {
            if magnetite_block::ticking::in_tag(here, "minecraft:edible_for_sheep") {
                magnetite_block::destroy_block(level, p, false, magnetite_block::flags::LIMIT);
            } else if magnetite_block::state::is(
                magnetite_block::Level::block(level, below),
                "minecraft:grass_block",
            ) {
                let grass = magnetite_block::state::default_of("minecraft:grass_block");
                magnetite_block::Level::level_event(level, 2001, below, grass as i32);
                let dirt = magnetite_block::state::default_of("minecraft:dirt");
                magnetite_block::set_block(level, below, dirt, 2);
            }
        });
    }

    fn place_snow(&mut self, p: [i32; 3], by: i32) {
        if !self.world_info().rules.is_none_or(|r| r.mob_griefing) {
            return;
        }
        let snow = magnetite_block::state::default_of("minecraft:snow");
        let fits = magnetite_data::blocks::is_air_state(self.bs(p))
            && self.with_level(|l| magnetite_block::behaviour(snow).can_survive(l, snow, p));
        if fits && self.form_block(by, p, snow) {
            let at = p.map(|v| f64::from(v) + 0.5);
            self.queue_game_event(
                Emission::new(GameEvent::BlockPlace, at).by(Some(Source::by_id(by))),
            );
        }
    }

    // A mob breaks a block with its drops when it is still there.
    fn changer(&mut self, by: Option<i32>) -> Option<Who<'static>> {
        if !magnetite_entity::entity_events::listening_change_block() {
            return None;
        }
        self.entities.get(by?).map(Who::of)
    }

    fn destroy_by_mob(&mut self, pos: [i32; 3], from: u32, by: Option<i32>) {
        if self.bs(pos) != from {
            return;
        }
        // The block becomes the fluid it held.
        if let Some(who) = self.changer(by)
            && magnetite_entity::entity_events::change_block(who, pos, fluid_left(from))
        {
            return;
        }
        self.with_level(|level| {
            magnetite_block::destroy_block_by(level, pos, true, by, 512);
        });
    }

    fn break_blocks(&mut self, area: Aabb, immune: &str, drops: bool, by: Option<i32>) {
        if !self.world_info().rules.is_none_or(|r| r.mob_griefing) {
            return;
        }
        let who = self.changer(by);
        let tag = immune_ids(immune);
        let mut broke = false;
        let (x0, x1) = (mth::floor(area.min.x), mth::floor(area.max.x));
        let (y0, y1) = (mth::floor(area.min.y), mth::floor(area.max.y));
        let (z0, z1) = (mth::floor(area.min.z), mth::floor(area.max.z));
        self.with_level(|level| {
            use magnetite_block::Level;
            for x in x0..=x1 {
                for y in y0..=y1 {
                    for z in z0..=z1 {
                        let s = level.block([x, y, z]);
                        let Some(info) = magnetite_data::blocks::block_of_state(s) else {
                            continue;
                        };
                        let id = magnetite_data::registries::BLOCK
                            .id(info.name)
                            .map_or(-1, |i| i as i32);
                        if magnetite_data::blocks::is_air_state(s) || tag.contains(&id) {
                            continue;
                        }
                        let p = [x, y, z];
                        if let Some(w) = who
                            && magnetite_entity::entity_events::change_block(w, p, fluid_left(s))
                        {
                            continue;
                        }
                        magnetite_block::destroy_block_by(level, p, drops, by, 512);
                        broke = true;
                    }
                }
            }
        });
        let wither = by.and_then(|id| self.ent(id));
        if let Some(e) = wither.filter(|e| broke && e.kind.name == "minecraft:wither")
            && !e.is_silent()
        {
            let pos = [e.pos.x, e.pos.y, e.pos.z].map(mth::floor);
            self.game_op(GameOp::LevelEvent {
                event: WITHER_BREAK,
                pos,
                data: 0,
            });
        }
    }
}

/// True when a wither shrugs off a hit by its own kind.
pub(crate) fn wither_spared(game: &Game, target: i32, src: &DamageSource) -> bool {
    let kind = |id: i32| game.entities.published(id).map(|p| p.read().kind);
    let wither =
        |k: u32| magnetite_data::entities::by_id(k).map(|k| k.name) == Some("minecraft:wither");
    if !kind(target).is_some_and(wither) {
        return false;
    }
    src.attacker.and_then(kind).is_some_and(|k| {
        wither(k)
            || in_tag(
                "minecraft:entity_type",
                "minecraft:wither_friends",
                k as i32,
            )
    })
}

/// What the players got of one boss bar.
#[derive(Default)]
pub(crate) struct Sent {
    // Players that have the bar now.
    shown: BTreeSet<i32>,
    look: Option<(Component, f32, i32, i32, u8)>,
    // Players that tracked the wither at the last look.
    trackers: BTreeSet<i32>,
    // The custom name the title last followed.
    named: Option<Option<Component>>,
    // The bar id the players got.
    id: Option<Uuid>,
}

/// The boss bars of the withers in the world.
#[derive(Default)]
pub(crate) struct BossBars {
    withers: HashMap<i32, Sent>,
}

impl BossBars {
    /// Notes a new entity.
    pub(crate) fn added(&mut self, id: i32, kind: &str) {
        if kind == "minecraft:wither" {
            self.withers.entry(id).or_default();
        }
    }
}

/// Sends the boss bars of the withers on.
pub(crate) fn tick(game: &mut Game) {
    if game.boss_bars.withers.is_empty() {
        return;
    }
    let ids: Vec<i32> = game.boss_bars.withers.keys().copied().collect();
    for id in ids {
        sync_wither(game, id);
    }
}

fn custom_name(e: &crate::game::GameEntity) -> Option<Component> {
    match e
        .meta
        .get(magnetite_data::entity_data::entity::DATA_CUSTOM_NAME.index)
    {
        Some(magnetite_protocol::types::MetaValue::OptionalComponent(c)) => c.clone(),
        _ => None,
    }
}

/// Brings the bar of one wither to its players as trackers join and leave.
pub(crate) fn sync_wither(game: &mut Game, id: i32) {
    let Some(sent) = game.boss_bars.withers.get_mut(&id) else {
        return;
    };
    let live = game.entities.get_mut(id).filter(|e| !e.removed);
    let Some(e) = live else {
        for p in std::mem::take(&mut sent.shown) {
            if let Some((bar, v)) = sent_bar(sent, p, &game.views) {
                v.link.send(&BossEvent {
                    id: bar,
                    op: BossEventOp::Remove,
                });
            }
        }
        game.boss_bars.withers.remove(&id);
        return;
    };
    let name = custom_name(e);
    let Some(b) = e
        .mob_mut()
        .and_then(|m| m.x.boss.as_deref_mut())
        .map(|b| &mut b.bar)
    else {
        return;
    };
    let trackers: BTreeSet<i32> = game
        .views
        .iter()
        .filter(|(_, v)| v.tracks(id))
        .map(|(p, _)| *p)
        .collect();
    for p in trackers.difference(&sent.trackers) {
        b.players.insert(*p);
    }
    for p in sent.trackers.difference(&trackers) {
        b.players.remove(p);
    }
    sent.trackers = trackers;
    // Players that left the server leave the bar.
    b.players.retain(|p| game.views.contains_key(p));
    if sent.named.as_ref() != Some(&name) {
        if sent.named.is_some() || name.is_some() {
            b.name = name
                .clone()
                .unwrap_or_else(|| Component::translate("entity.minecraft.wither", Vec::new()));
        }
        sent.named = Some(name);
    }
    show(&game.views, b, sent);
}

/// Tells players what changed on a boss bar since the last look.
pub(crate) fn show(views: &HashMap<i32, crate::view::View>, b: &BossBar, sent: &mut Sent) {
    let want: BTreeSet<i32> = if b.visible {
        b.players.clone()
    } else {
        BTreeSet::new()
    };
    let look = (b.name.clone(), b.progress, b.color, b.overlay, b.flags);
    let send = |p: i32, op: BossEventOp| {
        if let Some(v) = views.get(&p) {
            v.link.send(&BossEvent { id: b.id, op });
        }
    };
    for &p in sent.shown.difference(&want) {
        send(p, BossEventOp::Remove);
    }
    for &p in want.difference(&sent.shown) {
        send(
            p,
            BossEventOp::Add {
                name: look.0.clone(),
                progress: look.1,
                color: look.2,
                overlay: look.3,
                flags: look.4,
            },
        );
    }
    if let Some(old) = &sent.look {
        for &p in want.intersection(&sent.shown) {
            if old.0 != look.0 {
                send(p, BossEventOp::UpdateName(look.0.clone()));
            }
            if old.1 != look.1 {
                send(p, BossEventOp::UpdateProgress(look.1));
            }
            if (old.2, old.3) != (look.2, look.3) {
                send(
                    p,
                    BossEventOp::UpdateStyle {
                        color: look.2,
                        overlay: look.3,
                    },
                );
            }
            if old.4 != look.4 {
                send(p, BossEventOp::UpdateProperties(look.4));
            }
        }
    }
    sent.look = Some(look);
    sent.shown = want;
    sent.id = Some(b.id);
}

// The bar id and the view of a player that has the bar of a wither that is gone.
fn sent_bar<'a>(
    sent: &Sent,
    p: i32,
    views: &'a HashMap<i32, crate::view::View>,
) -> Option<(Uuid, &'a crate::view::View)> {
    Some((sent.id?, views.get(&p)?))
}

impl Game {
    // An axolotl helps the player that killed its prey.
    fn axolotl_thanks(&mut self, axolotl: i32, prey: i32) {
        let dead = self
            .entities
            .get(prey)
            .filter(|e| e.mob().is_some_and(|m| m.is_dead_or_dying()));
        let Some(player) = dead.and_then(|e| e.last_player_to_hit()) else {
            return;
        };
        let Some(area) = self
            .entities
            .get(axolotl)
            .map(|e| e.bbox().inflate(20.0, 20.0, 20.0))
        else {
            return;
        };
        let Some(p) = self
            .entities
            .get(player)
            .filter(|p| area.intersects(&p.bbox()))
        else {
            return;
        };
        let left = effects::effect_of(p, "regeneration").map(|f| f.duration);
        if left.is_none_or(|left| (0..=2399).contains(&left))
            && let Some(spec) =
                EffectSpec::named("regeneration", 0, (100 + left.unwrap_or(0)).min(2400))
        {
            let help = EffectApply {
                target: player,
                spec,
                scale: 1.0,
                source: Some(axolotl),
                origin: Some(axolotl),
                cause: cause::AXOLOTL,
            };
            apply_effect(self, help);
        }
        if let Some(p) = self.entities.get_mut(player) {
            effects::remove_effect(p, "mining_fatigue", EffectCause::of(cause::AXOLOTL));
        }
    }
}

#[cfg(test)]
#[path = "bosses_tests.rs"]
mod tests;
