// Item frames, paintings and leash knots.

use crate::Gone;
use crate::drop_rules::{entity_drops, mob_griefing};
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level};
use crate::ext::{Ext, make};
use crate::gameevent::{Emission, GameEvent, Source};
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::physics::BlockView;
use crate::vehicle_events::{FrameChange, Ref, frame_change};
use magnetite_data::blocks;
use magnetite_protocol::types::{ComponentValue, Holder, ItemStack, MetaValue};
use std::convert::Infallible;

const DIRECTION: u8 = 8;
const FRAME_ITEM: u8 = 9;
const FRAME_ROTATION: u8 = 10;
const PAINTING_VARIANT: u8 = 9;
const CHECK_INTERVAL: i32 = 100;

/// Unit steps of the six directions by their network id.
pub const STEPS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

/// Item frame state.
#[derive(Debug, Clone)]
pub struct FrameData {
    /// Glow item frame.
    pub glow: bool,
    /// Block the frame occupies.
    pub block: [i32; 3],
    /// Direction the frame faces.
    pub dir: u8,
    /// Held item.
    pub item: ItemStack,
    /// Item rotation in eighths of a turn.
    pub rotation: i32,
    /// Chance the item drops.
    pub drop_chance: f32,
    /// Hidden frame.
    pub invisible: bool,
    /// Cannot be changed.
    pub fixed: bool,
    /// Ticks since the last support check.
    pub check: i32,
}

/// Painting state.
#[derive(Debug, Clone)]
pub struct PaintingData {
    /// Block the painting occupies.
    pub block: [i32; 3],
    /// Direction the painting faces.
    pub dir: u8,
    /// Variant registry id.
    pub variant: i32,
    /// Width in blocks.
    pub width: i32,
    /// Height in blocks.
    pub height: i32,
    /// Ticks since the last support check.
    pub check: i32,
}

/// Center of the attached face of a block.
fn attach_center(block: [i32; 3], dir: u8) -> Vec3 {
    let s = STEPS[dir as usize];
    Vec3::new(
        block[0] as f64 + 0.5 - s[0] as f64 * 0.46875,
        block[1] as f64 + 0.5 - s[1] as f64 * 0.46875,
        block[2] as f64 + 0.5 - s[2] as f64 * 0.46875,
    )
}

fn set_facing<P>(e: &mut Entity<P>, dir: u8) {
    match dir {
        0 => {
            e.pitch = 90.0;
            e.yaw = 0.0;
        }
        1 => {
            e.pitch = -90.0;
            e.yaw = 0.0;
        }
        _ => {
            e.pitch = 0.0;
            // North south west east to south zero.
            e.yaw = match dir {
                3 => 0.0,
                4 => 90.0,
                2 => 180.0,
                _ => 270.0,
            };
        }
    }
    e.head_yaw = e.yaw;
    e.spawn_data = dir as i32;
}

/// Box of an item frame.
pub fn frame_box(block: [i32; 3], dir: u8, map: bool) -> Aabb {
    let c = attach_center(block, dir);
    let w = if map { 1.0 } else { 0.75 };
    let axis = STEPS[dir as usize];
    let size = Vec3::new(
        if axis[0] != 0 { 0.0625 } else { w },
        if axis[1] != 0 { 0.0625 } else { w },
        if axis[2] != 0 { 0.0625 } else { w },
    );
    Aabb::new(c - size * 0.5, c + size * 0.5)
}

// Counter clockwise horizontal step.
fn left_of(dir: u8) -> [i32; 3] {
    match dir {
        2 => STEPS[4],
        3 => STEPS[5],
        4 => STEPS[3],
        _ => STEPS[2],
    }
}

/// Box of a painting of a size.
pub fn painting_box(block: [i32; 3], dir: u8, w: i32, h: i32) -> Aabb {
    let c = attach_center(block, dir);
    let off = |n: i32| if n % 2 == 0 { 0.5 } else { 0.0 };
    let l = left_of(dir);
    let center = Vec3::new(
        c.x + l[0] as f64 * off(w),
        c.y + off(h),
        c.z + l[2] as f64 * off(w),
    );
    let s = STEPS[dir as usize];
    let size = Vec3::new(
        if s[0] != 0 { 0.0625 } else { w as f64 },
        h as f64,
        if s[2] != 0 { 0.0625 } else { w as f64 },
    );
    Aabb::new(center - size * 0.5, center + size * 0.5)
}

/// An item frame on the face of a block.
pub fn new_frame(id: i32, glow: bool, block: [i32; 3], dir: u8, rng: Rng) -> Entity<Infallible> {
    let name = if glow {
        "minecraft:glow_item_frame"
    } else {
        "minecraft:item_frame"
    };
    let data = FrameData {
        glow,
        block,
        dir,
        item: ItemStack::empty(),
        rotation: 0,
        drop_chance: 1.0,
        invisible: false,
        fixed: false,
        check: 0,
    };
    let mut e = make(
        name,
        id,
        attach_center(block, dir),
        rng,
        Ext::Frame(Box::new(data)),
    );
    set_facing(&mut e, dir);
    e.meta.init(DIRECTION, MetaValue::Direction(dir as i32));
    e.meta
        .init(FRAME_ITEM, MetaValue::ItemStack(ItemStack::empty()));
    e.meta.init(FRAME_ROTATION, MetaValue::Int(0));
    e
}

/// A painting of a variant with its size.
pub fn new_painting(
    id: i32,
    block: [i32; 3],
    dir: u8,
    variant: i32,
    size: [i32; 2],
    rng: Rng,
) -> Entity<Infallible> {
    let data = PaintingData {
        block,
        dir,
        variant,
        width: size[0],
        height: size[1],
        check: 0,
    };
    let b = painting_box(block, dir, size[0], size[1]);
    let mut e = make(
        "minecraft:painting",
        id,
        (b.min + b.max) * 0.5,
        rng,
        Ext::Painting(Box::new(data)),
    );
    set_facing(&mut e, dir);
    e.meta.init(DIRECTION, MetaValue::Direction(dir as i32));
    e.meta.init(
        PAINTING_VARIANT,
        MetaValue::PaintingVariant(Box::new(Holder::Reference(variant))),
    );
    e
}

/// A leash knot on a fence block.
pub fn new_knot(id: i32, block: [i32; 3], rng: Rng) -> Entity<Infallible> {
    make(
        "minecraft:leash_knot",
        id,
        Vec3::new(
            block[0] as f64 + 0.5,
            block[1] as f64 + 0.375,
            block[2] as f64 + 0.5,
        ),
        rng,
        Ext::Knot,
    )
}

fn is_diode(state: u32) -> bool {
    blocks::block_of_state(state)
        .is_some_and(|b| matches!(b.name, "minecraft:repeater" | "minecraft:comparator"))
}

fn supports(state: u32) -> bool {
    blocks::is_solid(state) || is_diode(state)
}

/// True for a block that frames and paintings hang on.
pub fn hangs_on(state: u32) -> bool {
    supports(state)
}

impl<P> Entity<P> {
    /// Hanging data of frames and paintings.
    pub fn hanging(&self) -> Option<([i32; 3], u8, Aabb)> {
        match self.ext()? {
            Ext::Frame(f) => Some((f.block, f.dir, frame_box(f.block, f.dir, has_map(&f.item)))),
            Ext::Painting(p) => Some((
                p.block,
                p.dir,
                painting_box(p.block, p.dir, p.width, p.height),
            )),
            _ => None,
        }
    }

    /// True when a painting or frame of this size could hang at a spot.
    pub fn can_hang(
        view: &impl BlockView,
        block: [i32; 3],
        dir: u8,
        size: Option<[i32; 2]>,
    ) -> bool {
        let pop = match size {
            Some([w, h]) => painting_box(block, dir, w, h),
            None => frame_box(block, dir, false),
        };
        if !crate::physics::collect_boxes(view, &pop).is_empty() {
            return false;
        }
        if size.is_some() {
            let s = STEPS[dir as usize];
            let b = pop
                .move_by(Vec3::new(
                    s[0] as f64 * -0.5,
                    s[1] as f64 * -0.5,
                    s[2] as f64 * -0.5,
                ))
                .deflate(1.0e-7);
            for x in mth::floor(b.min.x)..=mth::floor(b.max.x) {
                for y in mth::floor(b.min.y)..=mth::floor(b.max.y) {
                    for z in mth::floor(b.min.z)..=mth::floor(b.max.z) {
                        if !supports(view.block(x, y, z)) {
                            return false;
                        }
                    }
                }
            }
            true
        } else {
            let s = STEPS[dir as usize];
            let behind = view.block(block[0] - s[0], block[1] - s[1], block[2] - s[2]);
            blocks::is_solid(behind) || (dir >= 2 && is_diode(behind))
        }
    }

    /// Item drop of a hanging entity at its face.
    fn drop_at_face(&mut self, name: &str, stack: Option<ItemStack>, fx: &mut Vec<Effect>) {
        let dir = match self.ext() {
            Some(Ext::Frame(f)) => f.dir,
            Some(Ext::Painting(p)) => p.dir,
            _ => 3,
        };
        let s = STEPS[dir as usize];
        let at = Vec3::new(
            self.pos.x + s[0] as f64 * 0.15,
            self.pos.y,
            self.pos.z + s[2] as f64 * 0.15,
        );
        let stack = stack.or_else(|| self.own_item(name));
        if let Some(stack) = stack.filter(|s| !s.is_empty()) {
            let drop =
                crate::item::new_item(0, at, stack, None, 10, Rng::new(self.age as u64 + 11));
            self.drop_by(drop, fx);
        }
    }

    pub(crate) fn tick_frame(
        &mut self,
        view: &impl Level,
        f: &mut FrameData,
        fx: &mut Vec<Effect>,
    ) {
        f.check += 1;
        if f.check < CHECK_INTERVAL {
            return;
        }
        f.check = 0;
        let crowded = view.hanging_conflict(
            &frame_box(f.block, f.dir, false),
            f.dir,
            false,
            true,
            self.id,
        );
        if !f.fixed
            && (!self.hanging_survives_frame(view, f) || crowded)
            && !self.kept_by_plugins(view, f.block)
        {
            self.unframe(f, false, fx);
            self.frame_changed(None, fx);
            self.break_frame(f, entity_drops(), Gone::Drop, fx);
        }
    }

    // Asks plugins about a hanging entity that no longer fits. True when a listener kept it.
    fn kept_by_plugins(&self, view: &impl BlockView, at: [i32; 3]) -> bool {
        use crate::vehicle_events::{Ref, hanging_break, remove_cause};
        if !crate::plugin_hooks::listening(crate::plugin_hooks::ids::HANGING) {
            return false;
        }
        let cause = if blocks::is_air_state(view.block(at[0], at[1], at[2])) {
            remove_cause::PHYSICS
        } else {
            remove_cause::OBSTRUCTION
        };
        hanging_break(Ref::of(self), cause, None, "")
    }

    fn hanging_survives_frame(&self, view: &impl BlockView, f: &FrameData) -> bool {
        let pop = frame_box(f.block, f.dir, false);
        if !crate::physics::collect_boxes(view, &pop).is_empty() {
            return false;
        }
        let s = STEPS[f.dir as usize];
        let behind = view.block(f.block[0] - s[0], f.block[1] - s[1], f.block[2] - s[2]);
        blocks::is_solid(behind) || (f.dir >= 2 && is_diode(behind))
    }

    pub(crate) fn tick_painting(
        &mut self,
        view: &impl Level,
        p: &mut PaintingData,
        fx: &mut Vec<Effect>,
    ) {
        p.check += 1;
        if p.check < CHECK_INTERVAL {
            return;
        }
        p.check = 0;
        let crowded = view.hanging_conflict(
            &painting_box(p.block, p.dir, p.width, p.height),
            p.dir,
            true,
            false,
            self.id,
        );
        let ok = Self::can_hang(view, p.block, p.dir, Some([p.width, p.height])) && !crowded;
        if !ok && !self.kept_by_plugins(view, p.block) {
            self.break_painting(entity_drops(), Gone::Drop, fx);
        }
    }

    pub(crate) fn tick_knot(&mut self, view: &impl Level, fx: &mut Vec<Effect>) {
        // A knot lives while a fence or wall is at its position.
        if self.age % 100 != 99 {
            return;
        }
        let state = view.block(
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        );
        let name = blocks::block_of_state(state).map_or("", |b| b.name);
        let at = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ];
        let holds =
            name.ends_with("_fence") || name.ends_with("_wall") || name.ends_with("fence_gate");
        if !holds && !self.kept_by_plugins(view, at) {
            self.discard(Gone::Drop, fx);
        }
    }

    // Removes a painting.
    fn break_painting(&mut self, drops: bool, why: Gone, fx: &mut Vec<Effect>) {
        if drops {
            self.drop_at_face("painting", None, fx);
        }
        if entity_drops() {
            self.play_hanging_sound("minecraft:entity.painting.break", fx);
        }
        self.end_by(why, fx);
    }

    /// Breaks a fixture that something moves. True for a fixture.
    pub fn jolt(&mut self, fx: &mut Vec<Effect>) -> bool {
        use crate::vehicle_events::{hanging_break, remove_cause};
        let fixture = matches!(
            self.ext(),
            Some(Ext::Frame(_) | Ext::Painting(_) | Ext::Knot)
        );
        if !fixture {
            return self.jolt_cushion(fx);
        }
        if self.removed {
            return true;
        }
        self.with_ext(|e, x| {
            if matches!(x, Ext::Frame(f) if f.fixed)
                || hanging_break(Ref::of(e), remove_cause::PHYSICS, None, "")
            {
                return;
            }
            match x {
                Ext::Frame(f) => {
                    e.unframe(f, false, fx);
                    e.frame_changed(None, fx);
                    e.break_frame(f, entity_drops(), Gone::Death, fx);
                }
                Ext::Painting(_) => e.break_painting(entity_drops(), Gone::Death, fx),
                _ => e.end_by(Gone::Death, fx),
            }
        });
        true
    }

    /// True when a mob may not break fixtures and items.
    pub(crate) fn spared(src: &DamageSource) -> bool {
        src.attacker.is_some() && !src.by_player && !mob_griefing()
    }

    /// The marker of a framed map leaves the map. It stays when a culprit leaves no drops.
    pub(crate) fn unframe(&self, f: &FrameData, culprit: bool, fx: &mut Vec<Effect>) {
        let map = match crate::item_info::component(&f.item, "minecraft:map_id") {
            Some(ComponentValue::VarInt(id)) => *id,
            _ => return,
        };
        if !culprit || entity_drops() {
            let (frame, block) = (self.id, f.block);
            fx.push(Effect::Game(GameOp::Unframe { map, frame, block }));
        }
    }

    // Removes the frame.
    fn break_frame(&mut self, f: &mut FrameData, drops: bool, why: Gone, fx: &mut Vec<Effect>) {
        let item = std::mem::replace(&mut f.item, ItemStack::empty());
        if drops {
            let name = if f.glow {
                "glow_item_frame"
            } else {
                "item_frame"
            };
            self.drop_at_face(name, None, fx);
        }
        if drops && !item.is_empty() && self.rng.next_float() < f.drop_chance {
            self.drop_at_face("", Some(item), fx);
        }
        self.play_hanging_sound("minecraft:entity.item_frame.break", fx);
        self.end_by(why, fx);
    }

    // Tells game event listeners who changed the frame.
    fn frame_changed(&self, by: Option<i32>, fx: &mut Vec<Effect>) {
        self.wake_comparators(fx);
        let e = Emission::new(GameEvent::BlockChange, self.pos.to_array());
        fx.push(Effect::GameEvent(Box::new(e.by(by.map(Source::by_id)))));
    }

    // Comparators read the item and its rotation again.
    fn wake_comparators(&self, fx: &mut Vec<Effect>) {
        let at = crate::gameevent::containing(self.pos.to_array());
        fx.push(Effect::Game(GameOp::Comparators(at)));
    }

    /// Plays the sound of hanging it up.
    pub fn play_place_sound(&mut self, fx: &mut Vec<Effect>) {
        let name = match self.ext() {
            Some(Ext::Frame(f)) if f.glow => "minecraft:entity.glow_item_frame.place",
            Some(Ext::Frame(_)) => "minecraft:entity.item_frame.place",
            Some(Ext::Painting(_)) => "minecraft:entity.painting.place",
            _ => return,
        };
        self.play_hanging_sound(name, fx);
    }

    fn play_hanging_sound(&mut self, name: &str, fx: &mut Vec<Effect>) {
        let seed = self.rng.next_long();
        if let Some(packet) =
            crate::sound::sound_packet(name, crate::sound::NEUTRAL, self.pos, 1.0, 1.0, seed)
        {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
    }

    pub(crate) fn hurt_frame(
        &mut self,
        f: &mut FrameData,
        src: &DamageSource,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.removed || f.fixed || Self::spared(src) {
            return false;
        }
        let drops = entity_drops() && !src.creative;
        if !src.is("minecraft:is_explosion") && !f.item.is_empty() {
            let mut item = f.item.clone();
            if let (Some(player), true) = (src.attacker, src.by_player) {
                let frame = Ref::of(self);
                match frame_change(frame, player, FrameChange::Remove, item) {
                    Some(left) => item = left,
                    None => return true,
                }
            }
            self.unframe(f, src.attacker.is_some(), fx);
            f.item = ItemStack::empty();
            self.set_frame_meta(f);
            if drops && !item.is_empty() && self.rng.next_float() < f.drop_chance {
                self.drop_at_face("", Some(item), fx);
            }
            self.frame_changed(src.attacker, fx);
            self.play_hanging_sound("minecraft:entity.item_frame.remove_item", fx);
            return true;
        }
        if crate::vehicle_events::hanging_hurt(Ref::of(self), src) {
            return true;
        }
        self.unframe(f, src.attacker.is_some(), fx);
        self.frame_changed(src.attacker, fx);
        self.break_frame(f, drops, Gone::Death, fx);
        true
    }

    pub(crate) fn hurt_hanging(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) -> bool {
        if self.removed || Self::spared(src) {
            return false;
        }
        if crate::vehicle_events::hanging_hurt(Ref::of(self), src) {
            return true;
        }
        if matches!(self.ext(), Some(Ext::Painting(_))) {
            self.break_painting(entity_drops() && !src.creative, Gone::Death, fx);
        } else {
            self.end_by(Gone::Death, fx);
        }
        true
    }

    /// Puts one of an item in a frame.
    pub fn set_frame_item(&mut self, item: ItemStack, sound: bool, fx: &mut Vec<Effect>) -> bool {
        self.with_ext(|e, x| {
            let Ext::Frame(f) = x else {
                return false;
            };
            let mut one = item;
            if !one.is_empty() {
                one.count = 1;
            }
            let add = !one.is_empty() && sound;
            f.item = one;
            e.set_frame_meta(f);
            e.wake_comparators(fx);
            if add {
                let name = if f.glow {
                    "minecraft:entity.glow_item_frame.add_item"
                } else {
                    "minecraft:entity.item_frame.add_item"
                };
                e.play_hanging_sound(name, fx);
            }
            true
        })
        .unwrap_or(false)
    }

    /// Sets the rotation of the item in a frame in eighths of a turn.
    pub fn set_frame_rotation(&mut self, rotation: i32, fx: &mut Vec<Effect>) -> bool {
        self.with_ext(|e, x| {
            let Ext::Frame(f) = x else {
                return false;
            };
            f.rotation = rotation.rem_euclid(8);
            e.set_frame_meta(f);
            e.wake_comparators(fx);
            true
        })
        .unwrap_or(false)
    }

    /// Turns a frame or painting to face a direction from the same block.
    pub fn set_hanging_facing(&mut self, dir: u8) -> bool {
        if dir > 5 {
            return false;
        }
        let pos = match self.ext_mut() {
            Some(Ext::Frame(f)) => {
                f.dir = dir;
                attach_center(f.block, dir)
            }
            Some(Ext::Painting(p)) if dir >= 2 => {
                p.dir = dir;
                let b = painting_box(p.block, dir, p.width, p.height);
                (b.min + b.max) * 0.5
            }
            _ => return false,
        };
        self.pos = pos;
        set_facing(self, dir);
        self.meta.set(DIRECTION, MetaValue::Direction(dir as i32));
        self.needs_sync = true;
        true
    }

    /// Changes the variant and size of a painting.
    pub fn set_painting_variant(&mut self, variant: i32, size: [i32; 2]) -> bool {
        let pos = match self.ext_mut() {
            Some(Ext::Painting(p)) => {
                p.variant = variant;
                p.width = size[0];
                p.height = size[1];
                let b = painting_box(p.block, p.dir, p.width, p.height);
                (b.min + b.max) * 0.5
            }
            _ => return false,
        };
        self.pos = pos;
        self.meta.set(
            PAINTING_VARIANT,
            MetaValue::PaintingVariant(Box::new(Holder::Reference(variant))),
        );
        self.needs_sync = true;
        true
    }

    fn set_frame_meta(&mut self, f: &FrameData) {
        self.meta
            .set(FRAME_ITEM, MetaValue::ItemStack(f.item.clone()));
        self.meta
            .set(FRAME_ROTATION, MetaValue::Int(f.rotation % 8));
    }

    /// Right click on a frame. Returns true when the held item was consumed.
    pub fn frame_use(
        &mut self,
        player: i32,
        held: &ItemStack,
        fx: &mut Vec<Effect>,
    ) -> Option<bool> {
        self.with_ext(|e, x| {
            let Ext::Frame(f) = x else {
                return None;
            };
            if f.fixed || e.removed {
                return None;
            }
            if f.item.is_empty() {
                if held.is_empty() {
                    return None;
                }
                let frame = Ref::of(e);
                let Some(mut one) = frame_change(frame, player, FrameChange::Place, held.clone())
                else {
                    return Some(false);
                };
                one.count = one.count.min(1);
                f.item = one;
                e.set_frame_meta(f);
                e.frame_changed(Some(player), fx);
                e.play_hanging_sound(
                    if f.glow {
                        "minecraft:entity.glow_item_frame.add_item"
                    } else {
                        "minecraft:entity.item_frame.add_item"
                    },
                    fx,
                );
                Some(true)
            } else {
                let frame = Ref::of(e);
                let change = frame_change(frame, player, FrameChange::Rotate, f.item.clone());
                let Some(item) = change else {
                    return Some(false);
                };
                f.item = item;
                f.rotation = (f.rotation + 1) % 8;
                e.set_frame_meta(f);
                e.frame_changed(Some(player), fx);
                e.play_hanging_sound(
                    if f.glow {
                        "minecraft:entity.glow_item_frame.rotate_item"
                    } else {
                        "minecraft:entity.item_frame.rotate_item"
                    },
                    fx,
                );
                Some(false)
            }
        })
        .flatten()
    }

    /// Comparator signal of an item frame.
    pub fn frame_signal(&self) -> Option<i32> {
        match self.ext()? {
            Ext::Frame(f) => Some(if f.item.is_empty() {
                0
            } else {
                f.rotation % 8 + 1
            }),
            _ => None,
        }
    }

    /// Facing and block of an item frame.
    pub fn frame_facing(&self) -> Option<([i32; 3], u8)> {
        match self.ext()? {
            Ext::Frame(f) => Some((f.block, f.dir)),
            _ => None,
        }
    }
}

fn has_map(item: &ItemStack) -> bool {
    crate::item_info::patched(item, "map_id").is_some()
}

/// Largest painting variants that fit.
pub fn pick_painting(fits: &[(i32, [i32; 2])], rng: &mut Rng) -> Option<(i32, [i32; 2])> {
    let best = fits.iter().map(|f| f.1[0] * f.1[1]).max()?;
    let top: Vec<_> = fits.iter().filter(|f| f.1[0] * f.1[1] == best).collect();
    let i = rng.next_int(top.len() as i32) as usize;
    Some(*top[i])
}
