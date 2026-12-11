// Paper and Bukkit state of entities and mob fields plugins use, saved under the Paper keys.

use super::{Mob, nav};
use crate::entity::{Entity, Level};
use crate::math::Vec3;
use magnetite_nbt::Tag;

/// Plugin facing entity state that vanilla lacks or keeps elsewhere.
#[derive(Debug, Clone)]
pub struct PluginState {
    /// Saved with its chunk, like the Bukkit persist flag.
    pub persist: bool,
    /// Collides with other entities, like the Bukkit collides flag.
    pub collidable: bool,
    /// Moves through blocks, like Entity noPhysics.
    pub no_physics: bool,
    /// Minus one unset, zero off and one on, like the Paper visual fire.
    pub visual_fire: i8,
    /// Freeze ticks stay as they are.
    pub freeze_locked: bool,
    /// Ticks of immunity after a full hit, like the Paper invulnerableDuration.
    pub max_no_damage: i32,
    /// The pose stays as a plugin set it.
    pub fixed_pose: bool,
    /// Ticks until an arrow leaves the body.
    pub arrow_timer: i32,
    /// Ticks until a bee stinger leaves the body.
    pub stinger_timer: i32,
}

impl Default for PluginState {
    fn default() -> Self {
        Self {
            persist: true,
            collidable: true,
            no_physics: false,
            visual_fire: -1,
            freeze_locked: false,
            max_no_damage: 20,
            fixed_pose: false,
            arrow_timer: 0,
            stinger_timer: 0,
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

impl<P> Entity<P> {
    /// The plugin state, none while no plugin set any.
    pub fn plugin_state(&self) -> Option<&PluginState> {
        self.plugin.as_deref()
    }

    /// The plugin state, made on first use.
    pub fn plugin_state_mut(&mut self) -> &mut PluginState {
        self.plugin.get_or_insert_with(Default::default)
    }

    /// One kept save field.
    pub fn kept(&self, key: &str) -> Option<&Tag> {
        self.nbt_rest.as_ref()?.get(key)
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

    /// True unless a plugin made the mob unaware, like Mob aware.
    pub fn plugin_aware(&self) -> bool {
        self.kept(AWARE)
            .and_then(Tag::as_i64)
            .is_none_or(|v| v != 0)
    }

    /// Makes the mob think and move on its own or not, saved like CraftBukkit.
    pub fn set_plugin_aware(&mut self, aware: bool) {
        self.set_kept(AWARE, (!aware).then(|| Tag::from(false)));
    }

    /// Air of a full breath a plugin chose, like the Bukkit maxAirTicks.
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

    /// Absorption hearts of a living entity, like getAbsorptionAmount.
    pub fn absorption(&self) -> f32 {
        match self.kept(ABSORPTION) {
            Some(Tag::Float(f)) => f.max(0.0),
            Some(Tag::Double(d)) => (*d as f32).max(0.0),
            _ => 0.0,
        }
    }

    /// Sets the absorption, clamped to the max absorption attribute like setAbsorptionAmount.
    pub fn set_absorption(&mut self, amount: f32) {
        let max = self
            .mob_attribute("max_absorption")
            .map_or(0.0, |(_, v)| v as f32);
        let v = amount.clamp(0.0, max.max(0.0));
        self.set_kept(ABSORPTION, (v > 0.0).then_some(Tag::Float(v)));
    }

    /// Sets the absorption a plugin chose, which the plugin side clamped to the max it sees.
    pub fn set_plugin_absorption(&mut self, amount: f32) {
        let v = amount.max(0.0);
        self.set_kept(ABSORPTION, (v > 0.0).then_some(Tag::Float(v)));
    }

    /// Takes damage from the absorption first and returns what is left for health.
    pub(crate) fn absorb_damage(&mut self, amount: f32) -> f32 {
        let have = self.absorption();
        if have <= 0.0 {
            return amount;
        }
        let left = (amount - have).max(0.0);
        let v = (have - (amount - left)).max(0.0);
        self.set_kept(ABSORPTION, (v > 0.0).then_some(Tag::Float(v)));
        left
    }

    /// The death loot table a plugin or the save set, none for the table of the type.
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

    /// Seed of the death loot table, zero for a random one.
    pub fn death_loot_seed(&self) -> i64 {
        self.kept(LOOT_SEED).and_then(Tag::as_i64).unwrap_or(0)
    }

    /// Sets the seed of the death loot table.
    pub fn set_death_loot_seed(&mut self, seed: i64) {
        self.set_kept(LOOT_SEED, (seed != 0).then_some(Tag::Long(seed)));
    }

    /// Ticks the mob stays immune after a hit, like invulnerableTime.
    pub fn no_damage_ticks(&self) -> i32 {
        self.mob().map_or(0, |m| m.damage_cooldown)
    }

    /// Sets the ticks of immunity left.
    pub fn set_no_damage_ticks(&mut self, ticks: i32) {
        if let Some(m) = self.mob_mut() {
            m.damage_cooldown = ticks;
        }
    }

    /// The damage of the last hit, like lastHurt.
    pub fn last_hurt_amount(&self) -> f32 {
        self.mob().map_or(0.0, |m| m.last_hurt)
    }

    /// Sets the damage of the last hit.
    pub fn set_last_hurt_amount(&mut self, amount: f32) {
        if let Some(m) = self.mob_mut() {
            m.last_hurt = amount;
        }
    }

    /// The player that counts as the killer, like getKiller.
    pub fn killer(&self) -> Option<i32> {
        let m = self.mob()?;
        if m.hurt_by_player_time > 0 {
            m.last_hurt_by_player
        } else {
            None
        }
    }

    /// Sets the killer for the next hundred ticks, like the Paper setKiller.
    pub fn set_killer(&mut self, player: Option<i32>) {
        if let Some(m) = self.mob_mut() {
            m.last_hurt_by_player = player;
            m.hurt_by_player_time = if player.is_some() { 100 } else { 0 };
        }
    }

    /// True while the mob wants to jump.
    pub fn mob_jumping(&self) -> bool {
        self.mob().is_some_and(|m| m.jumping)
    }

    /// Makes the mob jump or stop jumping, like setJumping.
    pub fn set_mob_jumping(&mut self, on: bool) {
        if let Some(m) = self.mob_mut() {
            m.jumping = on;
            m.jump_requested = on;
        }
    }

    /// Forward and sideways movement input, like zza and xxa.
    pub fn mob_movement(&self) -> (f32, f32) {
        self.mob().map_or((0.0, 0.0), |m| (m.zza, m.xxa))
    }

    /// Ticks since the mob last acted, like noActionTime.
    pub fn no_action_ticks(&self) -> i32 {
        self.mob().map_or(0, |m| m.no_action_time)
    }

    /// Sets the ticks since the mob last acted.
    pub fn set_no_action_ticks(&mut self, ticks: i32) {
        if let Some(m) = self.mob_mut() {
            m.no_action_time = ticks;
        }
    }

    /// The ambient, hurt and death sounds of the mob, empty when it makes none.
    pub fn mob_sounds(&self) -> [&str; 3] {
        self.mob().map_or(["", "", ""], |m: &Mob| {
            [
                m.sounds.ambient.as_str(),
                m.sounds.hurt.as_str(),
                m.sounds.death.as_str(),
            ]
        })
    }

    /// Volume of the voice of the mob, like getSoundVolume.
    pub fn mob_sound_volume(&self) -> f32 {
        self.mob().map_or(1.0, |m| m.species.sound_volume())
    }

    /// Experience a player kill gives, like getBaseExperienceReward without the random part.
    pub fn mob_xp_reward(&mut self) -> i32 {
        let Some((species, name)) = self.mob().map(|m| (m.species, m.x.name)) else {
            return 0;
        };
        let baby = self.is_young();
        super::state::base_xp(species, name, baby, &mut self.rng)
    }

    /// Melee damage of the mob, the attack damage attribute.
    pub fn melee_damage(&self) -> f32 {
        self.mob_attribute("attack_damage")
            .map_or_else(|| self.mob().map_or(0.0, |m| m.x.attack), |(_, v)| v as f32)
    }

    /// Raises or lowers the arms of an attacking mob, like setAggressive.
    pub fn set_mob_aggressive(&mut self, on: bool) {
        if self.mob().is_some() {
            self.set_aggressive(on);
        }
    }

    /// Turns the head toward a point at a speed, like LookControl setLookAt.
    pub fn plugin_look_at(&mut self, at: Vec3, yaw_speed: f32, pitch_speed: f32) {
        if let Some(m) = self.mob_mut() {
            m.look.set_look_at(at);
            m.look.y_max = yaw_speed;
            m.look.x_max = pitch_speed;
        }
    }

    /// Plans a path to a point without walking it, like PathNavigation createPath.
    pub fn plugin_find_path(&mut self, level: &impl Level, to: Vec3) -> Option<Vec<[i32; 3]>> {
        self.mob()?;
        nav::plan(self, level, to)
    }

    /// Walks a path at a speed, like PathNavigation moveTo with a path.
    pub fn plugin_follow_path(&mut self, path: Vec<[i32; 3]>, speed: f64) -> bool {
        if self.mob().is_none() || path.is_empty() {
            return false;
        }
        nav::follow_path(self, path, speed);
        true
    }

    /// The nodes of the current path and the index of the next one.
    pub fn plugin_path(&self) -> Option<(&[[i32; 3]], usize)> {
        let (path, next) = self.mob()?.nav.debug_path();
        (next < path.len()).then_some((path, next))
    }

    /// Stops walking the current path.
    pub fn plugin_stop_path(&mut self) {
        if let Some(m) = self.mob_mut() {
            m.nav.stop();
        }
    }
}
