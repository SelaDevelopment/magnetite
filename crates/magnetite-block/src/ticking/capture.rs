// A level that keeps block writes apart.

use crate::level::{
    BeesOut, Dir, EntityRef, EntityUse, Level, PistonPush, PlayerFacts, Pos, TrackedEntity,
    TrialMob,
};
use magnetite_entity::birth::SpawnReason;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

/// Changed blocks with their states.
pub(crate) type Captured = (Vec<(Pos, u32)>, Vec<(String, Pos)>);

/// Block writes and features held back from the world.
pub(crate) struct Capture<'a> {
    inner: &'a mut dyn Level,
    changes: Vec<(Pos, u32)>,
    features: Vec<(String, Pos)>,
}

impl<'a> Capture<'a> {
    /// Starts capturing over a level.
    pub(crate) fn new(inner: &'a mut dyn Level) -> Self {
        Self {
            inner,
            changes: Vec::new(),
            features: Vec::new(),
        }
    }

    /// The changed blocks in the order they first changed.
    pub(crate) fn finish(self) -> Captured {
        (self.changes, self.features)
    }
}

impl Level for Capture<'_> {
    fn block(&self, pos: Pos) -> u32 {
        self.changes
            .iter()
            .find(|(p, _)| *p == pos)
            .map_or_else(|| self.inner.block(pos), |(_, s)| *s)
    }

    fn write(&mut self, pos: Pos, state: u32) -> Option<u32> {
        if !self.inner.is_loaded(pos) {
            return None;
        }
        let old = self.block(pos);
        match self.changes.iter_mut().find(|(p, _)| *p == pos) {
            Some(c) => c.1 = state,
            None => self.changes.push((pos, state)),
        }
        Some(old)
    }

    fn is_loaded(&self, pos: Pos) -> bool {
        self.inner.is_loaded(pos)
    }

    fn block_entity(&self, pos: Pos) -> Option<&BlockEntity> {
        self.inner.block_entity(pos)
    }

    fn block_entity_mut(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.inner.block_entity_mut(pos)
    }

    fn set_block_entity(&mut self, pos: Pos, be: BlockEntity) {
        self.inner.set_block_entity(pos, be);
    }

    fn remove_block_entity(&mut self, pos: Pos) -> Option<BlockEntity> {
        self.inner.remove_block_entity(pos)
    }

    fn game_time(&self) -> i64 {
        self.inner.game_time()
    }

    fn max_chained_neighbor_updates(&self) -> i32 {
        self.inner.max_chained_neighbor_updates()
    }

    fn neighbor_chain_cut(&mut self, first_skipped: Pos) {
        self.inner.neighbor_chain_cut(first_skipped);
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        self.inner.next_int(bound)
    }

    fn next_float(&mut self) -> f32 {
        self.inner.next_float()
    }

    fn next_double(&mut self) -> f64 {
        self.inner.next_double()
    }

    fn schedule_tick(&mut self, pos: Pos, block: u32, delay: i32, priority: i8) {
        self.inner.schedule_tick(pos, block, delay, priority);
    }

    fn schedule_fluid_tick(&mut self, pos: Pos, fluid: u32, delay: i32) {
        self.inner.schedule_fluid_tick(pos, fluid, delay);
    }

    fn has_scheduled_tick(&self, pos: Pos, block: u32) -> bool {
        self.inner.has_scheduled_tick(pos, block)
    }

    fn level_event(&mut self, event: i32, pos: Pos, data: i32) {
        self.inner.level_event(event, pos, data);
    }

    fn block_event(&mut self, pos: Pos, block: u32, b0: u8, b1: u8) {
        self.inner.block_event(pos, block, b0, b1);
    }

    fn sound(&mut self, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.inner.sound(pos, sound, volume, pitch);
    }

    fn record_sound(&mut self, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.inner.record_sound(pos, sound, volume, pitch);
    }

    fn finish_map(&mut self, item: &mut ItemStack) {
        self.inner.finish_map(item);
    }

    fn cart_success(&self, id: i32) -> i32 {
        self.inner.cart_success(id)
    }

    fn sound_by(&mut self, by: Option<i32>, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.inner.sound_by(by, pos, sound, volume, pitch);
    }

    fn level_event_by(&mut self, by: Option<i32>, event: i32, pos: Pos, data: i32) {
        self.inner.level_event_by(by, event, pos, data);
    }

    fn spawn_item(&mut self, pos: [f64; 3], item: ItemStack) {
        self.inner.spawn_item(pos, item);
    }

    fn spawn_entity(&mut self, kind: &str, pos: [f64; 3], data: magnetite_nbt::Compound) {
        self.inner.spawn_entity(kind, pos, data);
    }

    fn award_xp(&mut self, award: magnetite_entity::Award) {
        self.inner.award_xp(award);
    }

    fn trigger(
        &mut self,
        who: crate::Audience,
        trigger: &'static str,
        args: Vec<(&'static str, magnetite_entity::TArg)>,
    ) {
        self.inner.trigger(who, trigger, args);
    }

    fn place_feature(&mut self, feature: &str, pos: Pos) -> bool {
        self.features.push((feature.to_owned(), pos));
        true
    }

    fn in_border(&self, pos: Pos) -> bool {
        self.inner.in_border(pos)
    }

    fn plugin_event(&mut self, kind: u16, pos: Pos, other: Pos) -> bool {
        self.inner.plugin_event(kind, pos, other)
    }

    fn plugin_move_item(
        &mut self,
        from: crate::asks::Holder,
        to: crate::asks::Holder,
        by_source: bool,
        item: &ItemStack,
    ) -> Option<ItemStack> {
        self.inner.plugin_move_item(from, to, by_source, item)
    }

    fn plugin_piston(&mut self, piston: Pos, dir: Dir, extending: bool, moved: &[Pos]) -> bool {
        self.inner.plugin_piston(piston, dir, extending, moved)
    }

    fn dimension(&self) -> &str {
        self.inner.dimension()
    }

    fn dim_type(&self) -> &'static magnetite_data::dims::DimType {
        self.inner.dim_type()
    }

    fn in_build_height(&self, y: i32) -> bool {
        self.inner.in_build_height(y)
    }

    fn raw_brightness(&self, pos: Pos) -> i32 {
        self.inner.raw_brightness(pos)
    }

    fn is_raining_at(&self, pos: Pos) -> bool {
        self.inner.is_raining_at(pos)
    }

    fn entities_in_box(&self, min: [f64; 3], max: [f64; 3]) -> Vec<EntityRef> {
        self.inner.entities_in_box(min, max)
    }

    fn player_facts(&self, id: i32) -> Option<PlayerFacts> {
        self.inner.player_facts(id)
    }

    fn loot_party(&self, id: i32) -> Option<magnetite_entity::loot::KillerGear> {
        self.inner.loot_party(id)
    }

    fn trial_omen(&mut self, player: i32) {
        self.inner.trial_omen(player);
    }

    fn award_stat(&mut self, player: i32, stat: &'static str) {
        self.inner.award_stat(player, stat);
    }

    fn tracked_entity(&self, id: i32, uuid: u128) -> Option<TrackedEntity> {
        self.inner.tracked_entity(id, uuid)
    }

    fn find_uuids(&self, uuids: &[u128]) -> Vec<Option<TrackedEntity>> {
        self.inner.find_uuids(uuids)
    }

    fn trial_spot(&mut self, kind: &str, block: Pos) -> bool {
        self.inner.trial_spot(kind, block)
    }

    fn spawn_trial_mob(&mut self, mob: TrialMob<'_>) -> Option<i32> {
        self.inner.spawn_trial_mob(mob)
    }

    fn spawn_mob(&mut self, kind: &str, at: [f64; 3], reason: SpawnReason, egg: &ItemStack) {
        self.inner.spawn_mob(kind, at, reason, egg);
    }

    fn spawn_creaking(&mut self, at: [f64; 3], heart: Pos) -> Option<(i32, u128)> {
        self.inner.spawn_creaking(at, heart)
    }

    fn drop_preserved_equipment(&mut self, id: i32) {
        self.inner.drop_preserved_equipment(id);
    }

    fn world_seed(&self) -> i64 {
        self.inner.world_seed()
    }

    fn discard_entity(&mut self, id: i32, why: magnetite_entity::Gone) {
        self.inner.discard_entity(id, why);
    }

    fn creaking_twitch(&mut self, id: i32, cause: Option<i32>, explosion: bool) {
        self.inner.creaking_twitch(id, cause, explosion);
    }

    fn unpack_container_entity(&mut self, id: i32) -> bool {
        self.inner.unpack_container_entity(id)
    }

    fn container_entities_in_box(
        &self,
        min: [f64; 3],
        max: [f64; 3],
    ) -> Vec<(i32, Vec<ItemStack>)> {
        self.inner.container_entities_in_box(min, max)
    }

    fn player_within(&self, pos: Pos, distance: i32) -> bool {
        self.inner.player_within(pos, distance)
    }

    fn player_near_for_spawning(&self, pos: Pos) -> bool {
        self.inner.player_near_for_spawning(pos)
    }

    fn set_container_entity(&mut self, id: i32, items: Vec<ItemStack>) {
        self.inner.set_container_entity(id, items);
    }

    fn item_frame_signal(&self, pos: Pos, dir: Dir) -> Option<i32> {
        self.inner.item_frame_signal(pos, dir)
    }

    fn item_entities_in_box(&self, min: [f64; 3], max: [f64; 3]) -> Vec<(i32, ItemStack)> {
        self.inner.item_entities_in_box(min, max)
    }

    fn set_item_entity(&mut self, id: i32, stack: Option<ItemStack>) {
        self.inner.set_item_entity(id, stack);
    }

    fn piston_push(&mut self, push: PistonPush) {
        self.inner.piston_push(push);
    }

    fn release_bees(&mut self, pos: Pos, out: BeesOut) {
        self.inner.release_bees(pos, out);
    }

    fn entity_to_use_on(&self, pos: Pos, item: &ItemStack, how: EntityUse) -> Option<i32> {
        self.inner.entity_to_use_on(pos, item, how)
    }

    fn use_on_entity(&mut self, from: Pos, pos: Pos, item: &ItemStack, how: EntityUse) -> bool {
        self.inner.use_on_entity(from, pos, item, how)
    }

    fn explode(
        &mut self,
        at: [f64; 3],
        power: f32,
        fire: bool,
        damage: &'static str,
        shield: Option<Pos>,
        gone: (Pos, u32),
    ) {
        self.inner.explode(at, power, fire, damage, shield, gone);
    }

    fn sky_light(&self, pos: Pos) -> i32 {
        self.inner.sky_light(pos)
    }

    fn sky_darken(&self) -> i32 {
        self.inner.sky_darken()
    }

    fn sun_angle(&self) -> f32 {
        self.inner.sun_angle()
    }

    fn will_tick_this_tick(&self, pos: Pos, block: u32) -> bool {
        self.inner.will_tick_this_tick(pos, block)
    }

    fn handling_tick(&self) -> bool {
        self.inner.handling_tick()
    }

    fn is_thundering(&self) -> bool {
        self.inner.is_thundering()
    }

    fn game_event(&mut self, event: magnetite_entity::gameevent::Emission) {
        self.inner.game_event(event);
    }

    fn particles(
        &mut self,
        particle: magnetite_protocol::types::Particle,
        pos: [f64; 3],
        count: i32,
        spread: [f32; 3],
        speed: f32,
    ) {
        self.inner.particles(particle, pos, count, spread, speed);
    }

    fn block_entity_quiet(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.inner.block_entity_quiet(pos)
    }

    fn sculk(&mut self, call: crate::sculk::SculkCall) {
        self.inner.sculk(call);
    }

    fn master(&mut self, call: crate::blocks::MasterCall) {
        self.inner.master(call);
    }

    fn push_entities_up(&mut self, pos: Pos, old: u32, new: u32) {
        self.inner.push_entities_up(pos, old, new);
    }

    fn run_command_block(&mut self, pos: Pos) {
        self.inner.run_command_block(pos);
    }

    fn day_time(&self) -> i64 {
        self.inner.day_time()
    }

    fn rule(&self, name: &str) -> i32 {
        self.inner.rule(name)
    }

    fn has_precipitation(&self, pos: Pos) -> bool {
        self.inner.has_precipitation(pos)
    }

    fn warm_enough_to_rain(&self, pos: Pos) -> bool {
        self.inner.warm_enough_to_rain(pos)
    }

    fn block_light(&self, pos: Pos) -> i32 {
        self.inner.block_light(pos)
    }

    fn is_raining(&self) -> bool {
        self.inner.is_raining()
    }

    fn flower_feature(&mut self, pos: Pos) -> Option<String> {
        self.inner.flower_feature(pos)
    }

    fn biome(&self, pos: Pos) -> Option<String> {
        self.inner.biome(pos)
    }

    fn attribute_check(&self, check: &serde_json::Value, at: [f64; 3]) -> Option<bool> {
        self.inner.attribute_check(check, at)
    }

    fn attribute_number(&self, name: &str, at: [f64; 3]) -> Option<f32> {
        self.inner.attribute_number(name, at)
    }

    fn increased_fire_burnout(&self, pos: Pos) -> bool {
        self.inner.increased_fire_burnout(pos)
    }

    fn sea_level(&self) -> i32 {
        self.inner.sea_level()
    }

    fn motion_blocking_y(&self, x: i32, z: i32) -> i32 {
        self.inner.motion_blocking_y(x, z)
    }
}
