// Paper and Bukkit state of entities and mob fields plugins use.

use super::nav;
use super::path::{Path, numbered};
use crate::entity::{Entity, Level};
use crate::item_nbt::{uuid_from_tag, uuid_tag};
use crate::math::Vec3;
use magnetite_nbt::{Compound, Tag};
use std::collections::BTreeSet;
use uuid::Uuid;

// Save key of the player who fed an animal.
const LOVE_CAUSE: &str = "LoveCause";

/// Plugin facing entity state that vanilla lacks or keeps elsewhere.
#[derive(Debug, Clone)]
pub struct PluginState {
    /// Saved with its chunk.
    pub persist: bool,
    /// Collides with other entities.
    pub collidable: bool,
    /// Entities it collides with the other way around.
    pub exempt: BTreeSet<Uuid>,
    /// Passes through blocks when a plugin chose so.
    pub no_physics: Option<bool>,
    /// Minus one unset, zero off and one on.
    pub visual_fire: i8,
    /// Freeze ticks stay as they are.
    pub freeze_locked: bool,
    /// Minus one unset, zero for no friction and one for friction.
    pub friction: i8,
    /// Stays invisible once the effect ends.
    pub invisible: bool,
    /// Ticks of immunity after a full hit.
    pub max_no_damage: i32,
    /// The pose stays as a plugin set it.
    pub fixed_pose: bool,
    /// Ticks until an arrow leaves the body.
    pub arrow_timer: i32,
    /// Ticks until a bee stinger leaves the body.
    pub stinger_timer: i32,
    /// Ticks of immunity left for an entity with no mind.
    pub no_damage: i32,
    /// The last hit on an entity with no mind.
    pub last_hurt: f32,
    /// Ticks since an entity with no mind acted.
    pub no_action: i32,
    /// An entity with no mind wants to jump.
    pub jumping: bool,
    /// A wither travels through portals.
    pub portals: bool,
    /// The class a plugin wrote for the entity.
    pub own: crate::own::Own,
}

impl Default for PluginState {
    fn default() -> Self {
        Self {
            persist: true,
            collidable: true,
            exempt: BTreeSet::new(),
            no_physics: None,
            visual_fire: -1,
            freeze_locked: false,
            friction: -1,
            invisible: false,
            max_no_damage: 20,
            fixed_pose: false,
            arrow_timer: 0,
            stinger_timer: 0,
            no_damage: 0,
            last_hurt: 0.0,
            no_action: 0,
            jumping: false,
            portals: false,
            own: Default::default(),
        }
    }
}

/// Saved key of the Bukkit awareness flag.
const AWARE: &str = "Bukkit.Aware";
/// Saved key of the Bukkit air supply limit.
const MAX_AIR: &str = "Bukkit.MaxAirSupply";
/// Saved key of the vanilla absorption amount.
const ABSORPTION: &str = "AbsorptionAmount";
/// Saved key of the vanilla death loot table.
const LOOT_TABLE: &str = "DeathLootTable";
/// Saved key of the vanilla death loot table seed.
const LOOT_SEED: &str = "DeathLootTableSeed";

/// Saved key of the visual fire.
const FIRE: &str = "Paper.FireOverride";
/// Saved key of the friction.
const FRICTION: &str = "Paper.FrictionState";
/// Saved key of the freeze lock.
const FREEZE_LOCK: &str = "Paper.FreezeLock";
/// Saved key of lasting invisibility.
const INVISIBLE: &str = "Bukkit.invisible";

// The saved name of a choice of a plugin.
fn choice_tag(v: i8) -> Option<Tag> {
    (v >= 0).then(|| Tag::from(if v == 1 { "TRUE" } else { "FALSE" }))
}

/// Reads a choice of a plugin from a save.
pub fn choice(tag: &Compound, key: &str) -> i8 {
    match tag.get(key).and_then(Tag::as_str) {
        Some("TRUE") => 1,
        Some("FALSE") => 0,
        _ => -1,
    }
}

/// Writes the visual fire a plugin chose.
pub fn save_visual_fire(tag: &mut Compound, v: i8) {
    if v == 1 {
        tag.insert("HasVisualFire".into(), Tag::from(true));
    }
    if let Some(name) = choice_tag(v) {
        tag.insert(FIRE.into(), name);
    }
}

/// Reads the visual fire a plugin chose.
pub fn load_visual_fire(tag: &Compound) -> i8 {
    let shown = tag.get("HasVisualFire").and_then(Tag::as_i64) == Some(1);
    choice(tag, FIRE).max(if shown { 1 } else { -1 })
}

impl PluginState {
    /// Writes what outlives a restart.
    pub(crate) fn save(&self, tag: &mut Compound) {
        save_visual_fire(tag, self.visual_fire);
        if let Some(name) = choice_tag(self.friction) {
            tag.insert(FRICTION.into(), name);
        }
        for (on, key) in [
            (self.freeze_locked, FREEZE_LOCK),
            (self.invisible, INVISIBLE),
        ] {
            if on {
                tag.insert(key.into(), Tag::from(true));
            }
        }
    }
}

/// A path of a mob as plugins see it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PluginPath {
    path: Path,
    next: usize,
}

impl PluginPath {
    /// Nodes that are left of it.
    pub fn left(&self) -> usize {
        self.path.nodes.len().saturating_sub(self.next)
    }

    /// Its next node and whether it gets to its target and then the target and each node with its kind.
    pub fn numbers(&self) -> Vec<i32> {
        let mut out = vec![self.next as i32, i32::from(self.path.reached)];
        out.extend(self.path.target);
        for (n, kind) in self.path.nodes.iter().zip(&self.path.kinds) {
            out.extend(n);
            out.push(*kind as i32);
        }
        out
    }

    /// The path that its numbers stand for.
    pub fn of_numbers(n: &[i32]) -> Option<Self> {
        let (head, nodes) = n.split_first_chunk::<5>()?;
        let nodes = nodes.chunks_exact(4);
        Some(Self {
            path: Path {
                nodes: nodes.clone().map(|c| [c[0], c[1], c[2]]).collect(),
                kinds: nodes.map(|c| numbered(c[3])).collect(),
                target: [head[2], head[3], head[4]],
                reached: head[1] != 0,
            },
            next: usize::try_from(head[0]).ok()?,
        })
    }
}

impl<P> Entity<P> {
    /// Reads what plugins chose for the entity before a restart.
    pub(crate) fn load_plugin_state(&mut self, tag: &Compound) {
        let on = |key: &str| tag.get(key).and_then(Tag::as_i64) == Some(1);
        let (fire, friction) = (load_visual_fire(tag), choice(tag, FRICTION));
        if fire >= 0 || friction >= 0 || on(FREEZE_LOCK) || on(INVISIBLE) {
            let state = self.plugin_state_mut();
            state.visual_fire = fire;
            state.friction = friction;
            state.freeze_locked = on(FREEZE_LOCK);
            state.invisible = on(INVISIBLE);
        }
        if fire == 1 {
            self.set_shared_flag(0, true);
        }
        if on(INVISIBLE) {
            self.set_shared_flag(5, true);
        }
    }

    /// True when the entity keeps its speed instead of slowing down.
    pub(crate) fn discards_friction(&self) -> bool {
        match self.plugin.as_ref().map_or(-1, |p| p.friction) {
            0 => true,
            1 => false,
            _ => self.breeze_discards_friction() || self.mob().is_some_and(|m| m.x.leaps),
        }
    }

    /// The plugin state.
    pub fn plugin_state(&self) -> Option<&PluginState> {
        self.plugin.as_deref()
    }

    /// The plugin state.
    pub fn plugin_state_mut(&mut self) -> &mut PluginState {
        self.plugin.get_or_insert_with(Default::default)
    }

    /// One kept save field.
    pub fn kept(&self, key: &str) -> Option<&Tag> {
        self.nbt_rest.as_ref()?.get(key)
    }

    /// The player whose food brought an animal in love.
    pub fn love_cause(&self) -> Option<Uuid> {
        uuid_from_tag(self.kept(LOVE_CAUSE)?)
    }

    /// Remembers the player who fed an animal.
    pub fn set_love_cause(&mut self, player: Uuid) {
        self.set_kept(LOVE_CAUSE, Some(uuid_tag(&player)));
    }

    /// Sets or clears one kept save field.
    pub fn set_kept(&mut self, key: &str, value: Option<Tag>) {
        match value {
            Some(v) => {
                self.nbt_rest
                    .get_or_insert_with(Default::default)
                    .insert(key.into(), v);
            }
            None => {
                if let Some(rest) = self.nbt_rest.as_mut() {
                    rest.shift_remove(key);
                    if rest.is_empty() {
                        self.nbt_rest = None;
                    }
                }
            }
        }
    }

    /// True unless a plugin keeps the entity out of the save.
    pub fn persists(&self) -> bool {
        self.plugin.as_ref().is_none_or(|p| p.persist)
    }

    /// True unless a plugin made the mob unaware.
    pub fn plugin_aware(&self) -> bool {
        self.kept(AWARE)
            .and_then(Tag::as_i64)
            .is_none_or(|v| v != 0)
    }

    /// Makes the mob think and move on its own or not.
    pub fn set_plugin_aware(&mut self, aware: bool) {
        self.set_kept(AWARE, (!aware).then(|| Tag::from(false)));
    }

    /// Air of a full breath a plugin chose.
    pub fn plugin_max_air(&self) -> Option<i32> {
        self.kept(MAX_AIR)
            .and_then(Tag::as_i64)
            .map(|v| v.clamp(0, i64::from(i32::MAX)) as i32)
    }

    /// Sets or clears the air of a full breath.
    pub fn set_plugin_max_air(&mut self, air: Option<i32>) {
        self.set_kept(MAX_AIR, air.map(Tag::Int));
    }

    /// Ticks of immunity after a full hit.
    pub fn max_no_damage_ticks(&self) -> i32 {
        self.plugin.as_ref().map_or(20, |p| p.max_no_damage)
    }

    /// The fire overlay with the plugin visual fire applied.
    pub fn fire_shown(&self, burning: bool) -> bool {
        match self.plugin.as_ref().map_or(-1, |p| p.visual_fire) {
            1 => true,
            0 => false,
            _ => burning,
        }
    }

    /// Absorption hearts of a living entity.
    pub fn absorption(&self) -> f32 {
        self.kept(ABSORPTION)
            .and_then(Tag::as_f64)
            .map_or(0.0, |v| (v as f32).max(0.0))
    }

    /// Sets the absorption.
    pub fn set_absorption(&mut self, amount: f32) {
        let max = self
            .mob_attribute("max_absorption")
            .map_or(0.0, |(_, v)| v as f32);
        let v = amount.clamp(0.0, max.max(0.0));
        self.set_kept(ABSORPTION, (v > 0.0).then_some(Tag::Float(v)));
    }

    /// Sets the absorption a plugin chose.
    pub fn set_plugin_absorption(&mut self, amount: f32) {
        let v = amount.max(0.0);
        self.set_kept(ABSORPTION, (v > 0.0).then_some(Tag::Float(v)));
    }

    /// Takes some of the absorption away.
    pub(crate) fn lose_absorption(&mut self, amount: f32) {
        if amount > 0.0 {
            self.set_plugin_absorption(self.absorption() - amount);
        }
    }

    /// The death loot table a plugin or the save set.
    pub fn death_loot_table(&self) -> Option<String> {
        self.kept(LOOT_TABLE)
            .and_then(Tag::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    /// Sets or clears the death loot table.
    pub fn set_death_loot_table(&mut self, table: Option<&str>) {
        self.set_kept(LOOT_TABLE, table.map(Tag::from));
        if table.is_none() {
            self.set_kept(LOOT_SEED, None);
        }
    }

    /// Seed of the death loot table.
    pub fn death_loot_seed(&self) -> i64 {
        self.kept(LOOT_SEED).and_then(Tag::as_i64).unwrap_or(0)
    }

    /// Sets the seed of the death loot table.
    pub fn set_death_loot_seed(&mut self, seed: i64) {
        self.set_kept(LOOT_SEED, (seed != 0).then_some(Tag::Long(seed)));
    }

    // Plugin values of an entity with no mind.
    fn still(&self) -> PluginState {
        self.plugin_state().cloned().unwrap_or_default()
    }

    /// Ticks the mob stays immune after a hit.
    pub fn no_damage_ticks(&self) -> i32 {
        self.mob()
            .map_or_else(|| self.still().no_damage, |m| m.damage_cooldown)
    }

    /// Sets the ticks of immunity left.
    pub fn set_no_damage_ticks(&mut self, ticks: i32) {
        if let Some(m) = self.mob_mut() {
            m.damage_cooldown = ticks;
        } else {
            self.plugin_state_mut().no_damage = ticks;
        }
    }

    /// The damage of the last hit.
    pub fn last_hurt_amount(&self) -> f32 {
        self.mob()
            .map_or_else(|| self.still().last_hurt, |m| m.last_hurt)
    }

    /// Sets the damage of the last hit.
    pub fn set_last_hurt_amount(&mut self, amount: f32) {
        if let Some(m) = self.mob_mut() {
            m.last_hurt = amount;
        } else {
            self.plugin_state_mut().last_hurt = amount;
        }
    }

    /// The player that counts as the killer.
    pub fn killer(&self) -> Option<i32> {
        let m = self.mob()?;
        if m.hurt_by_player_time > 0 {
            m.last_hurt_by_player
        } else {
            None
        }
    }

    /// Sets the killer for the next hundred ticks.
    pub fn set_killer(&mut self, player: Option<i32>) {
        if let Some(m) = self.mob_mut() {
            m.last_hurt_by_player = player;
            m.hurt_by_player_time = if player.is_some() { 100 } else { 0 };
        }
    }

    /// True while the mob wants to jump.
    pub fn mob_jumping(&self) -> bool {
        self.mob()
            .map_or_else(|| self.still().jumping, |m| m.jumping)
    }

    /// Makes the mob jump or stop jumping.
    pub fn set_mob_jumping(&mut self, on: bool) {
        if let Some(m) = self.mob_mut() {
            m.jumping = on;
            m.jump_requested = on;
        } else {
            self.plugin_state_mut().jumping = on;
        }
    }

    /// Forward and sideways movement input.
    pub fn mob_movement(&self) -> (f32, f32) {
        self.mob().map_or((0.0, 0.0), |m| (m.zza, m.xxa))
    }

    /// Ticks since the mob last acted.
    pub fn no_action_ticks(&self) -> i32 {
        self.mob()
            .map_or_else(|| self.still().no_action, |m| m.no_action_time)
    }

    /// Sets the ticks since the mob last acted.
    pub fn set_no_action_ticks(&mut self, ticks: i32) {
        if let Some(m) = self.mob_mut() {
            m.no_action_time = ticks;
        } else {
            self.plugin_state_mut().no_action = ticks;
        }
    }

    /// Experience a player kill gives.
    pub fn mob_xp_reward(&mut self) -> i32 {
        if self.mob().is_some() {
            self.base_xp()
        } else {
            0
        }
    }

    /// Melee damage of the mob.
    pub fn melee_damage(&self) -> f32 {
        self.mob_attribute("attack_damage")
            .map_or_else(|| self.mob().map_or(0.0, |m| m.x.attack), |(_, v)| v as f32)
    }

    /// Raises or lowers the arms of an attacking mob.
    pub fn set_mob_aggressive(&mut self, on: bool) {
        if self.mob().is_some() {
            self.set_aggressive(on);
        }
    }

    /// Turns the head toward a point at a speed.
    pub fn plugin_look_at(&mut self, at: Vec3, yaw_speed: f32, pitch_speed: f32) {
        if let Some(m) = self.mob_mut() {
            m.look.set_look_at(at);
            m.look.y_max = yaw_speed;
            m.look.x_max = pitch_speed;
        }
    }

    /// Plans a path close to a block or the entity in it without walking it.
    pub fn plugin_find_path(
        &mut self,
        level: &impl Level,
        to: [i32; 3],
        of: Option<i32>,
        reach: i32,
    ) -> Option<PluginPath> {
        self.mob()?;
        let path = nav::plan_for(self, level, to, of, reach)?;
        Some(PluginPath { path, next: 0 })
    }

    /// Walks a path at a speed.
    pub fn plugin_follow_path(&mut self, level: &impl Level, p: PluginPath, speed: f64) -> bool {
        if p.left() == 0 || self.mob().is_none() {
            return false;
        }
        let new = self.m().nav.path().nodes != p.path.nodes;
        let goes = nav::follow_path(self, level, p.path, speed);
        if new {
            self.m().nav.skip_to(p.next);
        }
        goes
    }

    /// The path the mob follows.
    pub fn plugin_path(&self) -> Option<PluginPath> {
        let nav = &self.mob()?.nav;
        let (path, next) = (nav.path().clone(), nav.debug_path().1);
        Some(PluginPath { path, next }).filter(|p| p.left() > 0)
    }

    /// Nodes that are left of the path of a mob.
    pub fn plugin_path_left(&self) -> usize {
        let path = self.mob().map(|m| m.nav.debug_path());
        path.map_or(0, |(nodes, next)| nodes.len().saturating_sub(next))
    }

    /// Whether a mob opens doors and walks through open ones and stays at the surface of water.
    pub fn plugin_path_rules(&self) -> Option<[bool; 3]> {
        let nav = &self.mob()?.nav;
        Some([nav.opens_doors, nav.passes_doors, nav.floats])
    }

    /// Changes one of the path rules of a mob.
    pub fn set_plugin_path_rule(&mut self, rule: usize, on: bool) {
        let Some(m) = self.mob_mut() else {
            return;
        };
        match rule {
            0 => m.nav.opens_doors = on,
            1 => m.nav.passes_doors = on,
            _ => m.nav.floats = on,
        }
    }

    /// Stops walking the current path.
    /// The player behind the last hit it took.
    pub fn last_player_to_hit(&self) -> Option<i32> {
        let (src, _) = self.mob()?.last_damage?;
        src.attacker.filter(|_| src.by_player)
    }

    /// The entity that hurt it last with the tick.
    pub fn plugin_hurt_by(&self) -> Option<(i32, u64)> {
        self.mob()?.last_hurt_by
    }

    /// Walks straight to a place at a speed.
    pub fn plugin_steer(&mut self, to: Vec3, speed: f64) {
        if let Some(m) = self.mob_mut() {
            m.move_ctl.set_wanted(to, speed);
        }
    }

    /// Steps forward and to its left in its next tick without turning.
    pub fn plugin_strafe(&mut self, forward: f32, left: f32) {
        if let Some(m) = self.mob_mut() {
            m.move_ctl.strafe(forward, left);
        }
    }

    /// Jumps in its next tick.
    pub fn plugin_jump(&mut self) {
        if let Some(m) = self.mob_mut() {
            m.jump_requested = true;
        }
    }

    /// Ends the path it follows.
    pub fn plugin_stop_path(&mut self) {
        if let Some(m) = self.mob_mut() {
            m.nav.stop();
        }
    }
}
