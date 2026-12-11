// Mannequins, player shaped living entities without a mind, like Mannequin and Avatar.

use crate::entity::Entity;
use magnetite_data::entity_data::{avatar, entity, mannequin};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{
    MetaValue, PartialProfile, ProfileData, ResolvableProfile, SkinPatch,
};
use magnetite_text::Component;

/// The label a mannequin shows under its name, like DEFAULT_DESCRIPTION.
pub const DEFAULT_DESCRIPTION: &str = "entity.minecraft.mannequin.label";

/// Every skin layer shown, like ALL_LAYERS.
const ALL_LAYERS: i8 = 0x7f;
/// Skin layer names with their bits, like PlayerModelPart.
const LAYERS: [(&str, i8); 7] = [
    ("cape", 1),
    ("jacket", 2),
    ("left_sleeve", 4),
    ("right_sleeve", 8),
    ("left_pants_leg", 16),
    ("right_pants_leg", 32),
    ("hat", 64),
];
/// Poses a mannequin may hold, like VALID_POSES.
pub const POSES: [(&str, i32); 5] = [
    ("standing", 0),
    ("fall_flying", 1),
    ("sleeping", 2),
    ("swimming", 3),
    ("crouching", 5),
];

impl<P> Entity<P> {
    /// Sets up a new mannequin with all skin layers shown.
    pub(crate) fn init_mannequin(&mut self) {
        self.meta.init(
            avatar::DATA_PLAYER_MODE_CUSTOMISATION.index,
            MetaValue::Byte(ALL_LAYERS),
        );
        if let Some(m) = self.mob_mut() {
            m.x.no_ai = true;
            m.x.persistent = true;
        }
    }

    /// True when a mannequin may not be moved.
    pub fn mannequin_immovable(&self) -> bool {
        // Other mobs use the same data slot for their own flags.
        self.kind.name == "minecraft:mannequin"
            && matches!(
                self.meta.get(mannequin::DATA_IMMOVABLE.index),
                Some(MetaValue::Boolean(true))
            )
    }

    /// Reads the profile, layers, hand, pose and label of a mannequin.
    pub(crate) fn load_mannequin(&mut self, tag: &Compound) {
        if let Some(p) = tag
            .get("profile")
            .and_then(crate::item_nbt::profile_from_nbt)
        {
            self.meta.init(
                mannequin::DATA_PROFILE.index,
                MetaValue::ResolvableProfile(p),
            );
        }
        if let Some(Tag::List(hidden)) = tag.get("hidden_layers") {
            let mut mask = ALL_LAYERS;
            for name in hidden.iter().filter_map(Tag::as_str) {
                let short = name.strip_prefix("minecraft:").unwrap_or(name);
                if let Some((_, bit)) = LAYERS.iter().find(|(n, _)| *n == short) {
                    mask &= !bit;
                }
            }
            self.meta.init(
                avatar::DATA_PLAYER_MODE_CUSTOMISATION.index,
                MetaValue::Byte(mask),
            );
        }
        if tag.get("main_hand").and_then(Tag::as_str) == Some("left") {
            self.meta.init(
                avatar::DATA_PLAYER_MAIN_HAND.index,
                MetaValue::HumanoidArm(0),
            );
        }
        if let Some(pose) = tag
            .get("pose")
            .and_then(Tag::as_str)
            .and_then(|n| POSES.iter().find(|(p, _)| *p == n))
            .filter(|(_, id)| *id != 0)
        {
            self.meta
                .init(entity::DATA_POSE.index, MetaValue::Pose(pose.1));
        }
        if tag
            .get("immovable")
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0)
        {
            self.meta
                .init(mannequin::DATA_IMMOVABLE.index, MetaValue::Boolean(true));
        }
        let hide = tag
            .get("hide_description")
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0);
        if hide {
            self.meta.init(
                mannequin::DATA_DESCRIPTION.index,
                MetaValue::OptionalComponent(None),
            );
        } else if let Some(d) = tag.get("description") {
            self.meta.init(
                mannequin::DATA_DESCRIPTION.index,
                MetaValue::OptionalComponent(Some(crate::item_nbt::text_from_tag(d))),
            );
        }
    }

    /// The profile of a mannequin, the empty one when none was set, like DEFAULT_PROFILE.
    pub fn mannequin_profile(&self) -> ResolvableProfile {
        match self.meta.get(mannequin::DATA_PROFILE.index) {
            Some(MetaValue::ResolvableProfile(p)) => p.clone(),
            _ => ResolvableProfile {
                profile: ProfileData::Partial(PartialProfile {
                    name: None,
                    id: None,
                    properties: Vec::new(),
                }),
                skin: SkinPatch::default(),
            },
        }
    }

    /// The label under the name of a mannequin, none when it is hidden.
    pub fn mannequin_description(&self) -> Option<Component> {
        match self.meta.get(mannequin::DATA_DESCRIPTION.index) {
            Some(MetaValue::OptionalComponent(d)) => d.clone(),
            _ => Some(Component::translate(DEFAULT_DESCRIPTION, Vec::new())),
        }
    }

    /// Writes the profile, layers, hand, pose, lock and label of a mannequin like vanilla.
    pub(crate) fn save_mannequin(&self, tag: &mut Compound) {
        if let Some(p) = crate::item_nbt::profile_to_nbt(&self.mannequin_profile()) {
            tag.insert("profile".into(), p);
        }
        let mask = match self.meta.get(avatar::DATA_PLAYER_MODE_CUSTOMISATION.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => ALL_LAYERS,
        };
        let hidden = LAYERS
            .iter()
            .filter(|(_, bit)| mask & bit == 0)
            .map(|(n, _)| Tag::from(*n))
            .collect();
        tag.insert("hidden_layers".into(), Tag::List(hidden));
        let left = matches!(
            self.meta.get(avatar::DATA_PLAYER_MAIN_HAND.index),
            Some(MetaValue::HumanoidArm(0))
        );
        tag.insert(
            "main_hand".into(),
            Tag::from(if left { "left" } else { "right" }),
        );
        let pose = match self.meta.get(entity::DATA_POSE.index) {
            Some(MetaValue::Pose(p)) => *p,
            _ => 0,
        };
        // A pose a mannequin may not hold is left out, like a failed POSE_CODEC store.
        if let Some((name, _)) = POSES.iter().find(|(_, id)| *id == pose) {
            tag.insert("pose".into(), Tag::from(*name));
        }
        tag.insert("immovable".into(), Tag::from(self.mannequin_immovable()));
        match self.mannequin_description() {
            Some(d) if d != Component::translate(DEFAULT_DESCRIPTION, Vec::new()) => {
                tag.insert("description".into(), d.to_nbt());
            }
            Some(_) => {}
            None => {
                tag.insert("hide_description".into(), Tag::from(true));
            }
        }
    }
}
