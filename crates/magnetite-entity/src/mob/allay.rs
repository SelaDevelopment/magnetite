// Allays fetch the item they hold, dance to jukebox music and duplicate with an amethyst shard.

use crate::entity::{Effect, Entity, Level};
use crate::math::{Aabb, Vec3};
use crate::mob::brain::center;
use magnetite_data::entity_data::allay;
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Ticks before an allay may duplicate again, five minutes.
const DUPLICATION_COOLDOWN: i64 = 6000;
/// Ticks an allay keeps a note block it heard as its delivery point.
const NOTE_COOLDOWN: i32 = 600;
/// Range a jukebox is heard from, the jukebox play notification radius.
const JUKEBOX_RANGE: f64 = 10.0;
/// Farthest a liked note block may be, in blocks.
const NOTE_REACH: f64 = 1024.0;
/// Farthest a liked player may be.
const PLAYER_REACH: f64 = 64.0;

/// Dancing, duplication and note block memory of an allay.
#[derive(Debug, Clone, Default)]
pub struct AllayState {
    /// The dance flag clients animate.
    pub dancing: bool,
    /// Jukebox the allay dances to.
    pub jukebox: Option<[i32; 3]>,
    /// Ticks until the allay may duplicate.
    pub duplication_cooldown: i64,
    /// Note block the allay brings items to.
    pub note_block: Option<[i32; 3]>,
    /// Ticks the note block stays liked.
    pub note_cooldown: i32,
}

fn block_of(p: Vec3) -> [i32; 3] {
    [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
}

fn block_dist_sqr(a: [i32; 3], b: [i32; 3]) -> f64 {
    (0..3).map(|i| ((a[i] - b[i]) as f64).powi(2)).sum()
}

impl<P> Entity<P> {
    fn allay(&mut self) -> &mut AllayState {
        self.m().x.allay.get_or_insert_with(Box::default)
    }

    fn allay_state(&self) -> Option<&AllayState> {
        self.mob().and_then(|m| m.x.allay.as_deref())
    }

    /// True while the allay dances.
    pub fn allay_dancing(&self) -> bool {
        self.allay_state().is_some_and(|a| a.dancing)
    }

    fn set_dancing(&mut self, on: bool) {
        // A panicking allay does not start dancing, like vanilla setDancing.
        if on && self.m().hurt_time > 0 {
            return;
        }
        self.allay().dancing = on;
        self.meta
            .set(allay::DATA_DANCING.index, MetaValue::Boolean(on));
    }

    fn set_duplication_cooldown(&mut self, ticks: i64) {
        self.allay().duplication_cooldown = ticks;
        self.meta.set(
            allay::DATA_CAN_DUPLICATE.index,
            MetaValue::Boolean(ticks == 0),
        );
    }

    /// A jukebox nearby started or stopped playing, like vanilla setJukeboxPlaying.
    pub fn allay_jukebox(&mut self, jukebox: [i32; 3], playing: bool) {
        if playing {
            if !self.allay_dancing() {
                self.allay().jukebox = Some(jukebox);
                self.set_dancing(true);
            }
        } else {
            let cur = self.allay_state().and_then(|a| a.jukebox);
            if cur.is_none() || cur == Some(jukebox) {
                self.allay().jukebox = None;
                self.set_dancing(false);
            }
        }
    }

    /// True when the allay listens to a note block at a position, like canReceiveVibration.
    pub fn allay_listens(&self, note: [i32; 3]) -> bool {
        if self.mob().is_none_or(|m| m.x.no_ai) {
            return false;
        }
        match self.allay_state().and_then(|a| a.note_block) {
            None => true,
            Some(liked) => {
                block_dist_sqr(liked, block_of(self.pos)) < NOTE_REACH * NOTE_REACH && liked == note
            }
        }
    }

    /// The allay heard a note block, like vanilla AllayAi hearNoteblock.
    pub fn allay_hears_note(&mut self, note: [i32; 3]) {
        let a = self.allay();
        match a.note_block {
            None => {
                a.note_block = Some(note);
                a.note_cooldown = NOTE_COOLDOWN;
            }
            Some(liked) if liked == note => a.note_cooldown = NOTE_COOLDOWN,
            Some(_) => {}
        }
    }

    /// A player gives a dancing allay an amethyst shard, which duplicates it like vanilla.
    pub fn allay_duplicate(&mut self, item: &ItemStack, fx: &mut Vec<Effect>) -> bool {
        let can = self
            .allay_state()
            .is_none_or(|a| a.duplication_cooldown == 0);
        let shard = !item.is_empty()
            && magnetite_data::network::tags()
                .get("minecraft:item")
                .and_then(|t| t.get("minecraft:duplicates_allays"))
                .is_some_and(|ids| ids.contains(&item.item));
        if !self.allay_dancing() || !shard || !can {
            return false;
        }
        if let Some(twin) = self.duplicate_allay() {
            fx.push(Effect::Spawn(Box::new(twin)));
        }
        self.broadcast_event(18, fx);
        self.play_sound("minecraft:block.amethyst_block.chime", 2.0, 1.0, fx);
        true
    }

    /// A twin of the allay for the world, both waiting out the cooldown. None for other mobs.
    pub fn duplicate_allay(&mut self) -> Option<Entity<std::convert::Infallible>> {
        if self.kind.name != "minecraft:allay" {
            return None;
        }
        let mut twin = super::new_mob(0, self.kind, self.pos, crate::entity::entity_rng())?;
        twin.yaw = self.yaw;
        twin.pitch = self.pitch;
        twin.m().x.persistent = true;
        twin.set_duplication_cooldown(DUPLICATION_COOLDOWN);
        self.set_duplication_cooldown(DUPLICATION_COOLDOWN);
        Some(twin)
    }

    /// An allay takes the item a player gives it, as the item to look for.
    pub fn allay_accept(&mut self, player: i32, item: &ItemStack, fx: &mut Vec<Effect>) -> bool {
        if !self.equipment(super::equip::MAINHAND).is_empty() {
            return false;
        }
        let mut one = item.clone();
        one.count = 1;
        self.set_equipment(super::equip::MAINHAND, one);
        self.m().x.owner = Some(player);
        self.play_sound("minecraft:entity.allay.item_given", 2.0, 1.0, fx);
        true
    }

    /// Healing, dance end and cooldowns of an allay, like vanilla Allay aiStep.
    pub(crate) fn tick_allay(&mut self, level: &impl Level) {
        if self.age.is_multiple_of(10) {
            self.heal_mob(1.0, crate::entity_events::regain::CUSTOM);
        }
        let Some(a) = self.allay_state().cloned() else {
            return;
        };
        if a.dancing && self.age.is_multiple_of(20) {
            let gone = match a.jukebox {
                None => true,
                Some(j) => {
                    center(j).distance_sqr(self.pos) >= JUKEBOX_RANGE * JUKEBOX_RANGE
                        || magnetite_data::blocks::block_of_state(level.block(j[0], j[1], j[2]))
                            .is_none_or(|b| b.name != "minecraft:jukebox")
                }
            };
            if gone {
                self.set_dancing(false);
                self.allay().jukebox = None;
            }
        }
        if a.dancing && self.m().hurt_time > 0 {
            self.set_dancing(false);
        }
        if a.duplication_cooldown > 0 {
            self.set_duplication_cooldown(a.duplication_cooldown - 1);
        }
        if a.note_cooldown > 0 {
            self.allay().note_cooldown = a.note_cooldown - 1;
        }
    }

    // Where items go, the liked note block while it is fresh, else the liked player.
    fn allay_deposit(&mut self, level: &impl Level) -> Option<Vec3> {
        if let Some(note) = self.allay_state().and_then(|a| a.note_block) {
            let fresh = self.allay_state().is_some_and(|a| a.note_cooldown > 0);
            let is_note =
                magnetite_data::blocks::block_of_state(level.block(note[0], note[1], note[2]))
                    .is_some_and(|b| b.name == "minecraft:note_block");
            let near = block_dist_sqr(note, block_of(self.pos)) < NOTE_REACH * NOTE_REACH;
            if fresh && is_note && near {
                return Some(center([note[0], note[1] + 1, note[2]]));
            }
            self.allay().note_block = None;
        }
        let liked = self.m().x.owner.and_then(|o| level.player(o))?;
        (liked.pos.distance_sqr(self.pos) < PLAYER_REACH * PLAYER_REACH)
            .then(|| liked.pos + Vec3::new(0.0, liked.eye_height, 0.0))
    }

    /// One tick of allay behaviour.
    pub(crate) fn allay_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let held = self.equipment(super::equip::MAINHAND);
        let deposit = self.allay_deposit(level);
        if held.is_empty() {
            if let Some(at) = deposit
                && at.distance_sqr(self.pos) > 36.0
            {
                self.m().x.fly_to = Some(at + Vec3::new(0.0, 0.5, 0.0));
            }
            return;
        }
        let mut items = Vec::new();
        let area = Aabb::new(self.pos, self.pos).inflate(32.0, 16.0, 32.0);
        if self.age.is_multiple_of(10) {
            level.items_near(&area, &mut items);
        }
        let pos = self.pos;
        let best = items
            .iter()
            .filter(|i| i.2 == held.item)
            .min_by(|a, b| a.1.distance_sqr(pos).total_cmp(&b.1.distance_sqr(pos)));
        if let Some(&(id, at, _)) = best {
            if at.distance_sqr(pos) < 2.25 {
                // Paper asks the pickup event first, a cancel leaves the item where it lies.
                if crate::projectile_hooks::mob_item_listening()
                    && let Some(stack) = level.item_stack(id)
                    && self.pickup_cancelled_of((id, at), &stack, 0)
                {
                    return;
                }
                self.m().x.carry += 1;
                fx.push(Effect::Remove(id));
            } else {
                self.m().x.fly_to = Some(at);
            }
            return;
        }
        let carry = self.m().x.carry;
        if carry > 0
            && let Some(at) = deposit
        {
            if at.distance_sqr(pos) < 9.0 {
                let mut stack = held.clone();
                stack.count = carry;
                let it = crate::item::new_item(
                    0,
                    self.pos,
                    stack,
                    None,
                    10,
                    crate::entity::entity_rng(),
                );
                self.drop_by(it, fx);
                self.m().x.carry = 0;
            } else {
                self.m().x.fly_to = Some(at);
            }
        }
    }

    /// Saves the allay fields, like vanilla addAdditionalSaveData.
    pub(crate) fn save_allay(&self, tag: &mut magnetite_nbt::Compound) {
        let cd = self.allay_state().map_or(0, |a| a.duplication_cooldown);
        tag.insert("DuplicationCooldown".into(), magnetite_nbt::Tag::Long(cd));
    }

    /// Loads the allay fields and their synched data.
    pub(crate) fn load_allay(&mut self, tag: &magnetite_nbt::Compound) {
        let cd = tag
            .get("DuplicationCooldown")
            .and_then(magnetite_nbt::Tag::as_i64)
            .unwrap_or(0);
        self.set_duplication_cooldown(cd.max(0));
    }
}
