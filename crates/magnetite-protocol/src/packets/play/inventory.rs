// Containers, items and inventory packets.

use crate::samples::Sample;
use crate::types::{
    ArmorTrim, AttackRange, AttributeDisplay, AttributeEntry, BannerLayer, BannerPatternDef,
    BeeOccupant, BlockPos, BlockPredicate, BlocksAttacks, ComponentMatchers, ComponentPatch,
    ComponentValue, Consumable, ConsumeEffect, CustomModelData, DamageReduction, EffectDetails,
    EnchantmentLevel, Equippable, Filterable, FireworkExplosion, Fireworks, FoodProperties,
    FuelProperties, GameProfile, GlobalPos, HashedPatchMap, HashedStack, Holder, HolderIdSet,
    InstrumentDef, ItemCost, ItemDamageFunction, ItemStack, ItemStackTemplate, JukeboxSongDef,
    KineticCondition, KineticWeapon, LodestoneTracker, MerchantOffer, MobVisibility, PaintingDef,
    PartialPredicate, PartialProfile, PiercingWeapon, PotDecorations, PotionContents, ProfileData,
    PropertyMatcher, ResolvableFloat, ResolvableInt, ResolvableProfile, SignLines, SignText,
    SkinPatch, SoundDef, StatusEffectInstance, StewEffect, SwingAnimation, Tool, ToolRule,
    TooltipDisplay, TrimMaterialDef, TrimPatternDef, TypedComponent, TypedEntityData,
    UntrustedItemStack, UseCooldown, UseEffects, ValueMatcher, VarInt, Weapon, WrittenBookContent,
};
use crate::{Decode, DecodeResult, Encode, packet, read_varint, write_varint};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};
use magnetite_nbt::{Tag, compound};
use magnetite_text::Component;
use uuid::Uuid;

/// Closes a container window.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ContainerClose {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
}
packet!(ContainerClose, Play, Clientbound, cb::CONTAINER_CLOSE);

/// Full contents of a container.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ContainerSetContent {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
    #[mc(varint)]
    pub state_id: i32,
    /// All slots.
    pub items: Vec<ItemStack>,
    /// Stack on the cursor.
    pub carried: ItemStack,
}
packet!(
    ContainerSetContent,
    Play,
    Clientbound,
    cb::CONTAINER_SET_CONTENT
);

/// Sets a container property such as furnace progress.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ContainerSetData {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
    /// Property id.
    pub id: i16,
    /// Property value.
    pub value: i16,
}
packet!(ContainerSetData, Play, Clientbound, cb::CONTAINER_SET_DATA);

/// Sets one container slot.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ContainerSetSlot {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
    #[mc(varint)]
    pub state_id: i32,
    /// Slot index.
    pub slot: i16,
    /// New stack.
    pub item: ItemStack,
}
packet!(ContainerSetSlot, Play, Clientbound, cb::CONTAINER_SET_SLOT);

/// Starts an item cooldown.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Cooldown {
    /// Cooldown group id.
    pub group: String,
    /// Duration in ticks.
    #[mc(varint)]
    pub duration: i32,
}
packet!(Cooldown, Play, Clientbound, cb::COOLDOWN);

/// Villager trades.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MerchantOffers {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
    pub offers: Vec<MerchantOffer>,
    /// Merchant level.
    #[mc(varint)]
    pub level: i32,
    /// Merchant experience.
    #[mc(varint)]
    pub xp: i32,
    /// Show the progress bar.
    pub show_progress: bool,
    /// Offers restock.
    pub can_restock: bool,
}
packet!(MerchantOffers, Play, Clientbound, cb::MERCHANT_OFFERS);

/// Opens a mount inventory screen.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MountScreenOpen {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
    /// Inventory columns.
    #[mc(varint)]
    pub columns: i32,
    /// Mount entity id.
    pub entity_id: i32,
}
packet!(MountScreenOpen, Play, Clientbound, cb::MOUNT_SCREEN_OPEN);

/// Opens the book in a hand.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct OpenBook {
    /// Hand id.
    #[mc(varint)]
    pub hand: i32,
}
packet!(OpenBook, Play, Clientbound, cb::OPEN_BOOK);

/// Opens a container screen.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct OpenScreen {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
    /// Menu type registry id.
    #[mc(varint)]
    pub menu: i32,
    pub title: Component,
}
packet!(OpenScreen, Play, Clientbound, cb::OPEN_SCREEN);

/// Sets the stack on the cursor.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetCursorItem {
    /// Stack.
    pub item: ItemStack,
}
packet!(SetCursorItem, Play, Clientbound, cb::SET_CURSOR_ITEM);

/// Equipment of an entity.
#[derive(Debug, Clone, PartialEq)]
pub struct SetEquipment {
    pub entity_id: i32,
    /// Slot ordinals with stacks.
    pub slots: Vec<(u8, ItemStack)>,
}
packet!(SetEquipment, Play, Clientbound, cb::SET_EQUIPMENT);

impl Encode for SetEquipment {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.entity_id);
        let last = self.slots.len().saturating_sub(1);
        for (i, (slot, stack)) in self.slots.iter().enumerate() {
            w.push(if i != last { slot | 0x80 } else { *slot });
            stack.encode(w);
        }
    }
}

impl Decode for SetEquipment {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let entity_id = read_varint(r)?;
        let mut slots = Vec::new();
        loop {
            let b = u8::decode(r)?;
            slots.push((b & 0x7F, ItemStack::decode(r)?));
            if b & 0x80 == 0 {
                break;
            }
        }
        Ok(Self { entity_id, slots })
    }
}

/// Selected hotbar slot.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetHeldSlot {
    /// Slot 0 to 8.
    #[mc(varint)]
    pub slot: i32,
}
packet!(SetHeldSlot, Play, Clientbound, cb::SET_HELD_SLOT);

/// Sets one slot of the player inventory.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetPlayerInventory {
    /// Slot index.
    #[mc(varint)]
    pub slot: i32,
    /// Stack.
    pub item: ItemStack,
}
packet!(
    SetPlayerInventory,
    Play,
    Clientbound,
    cb::SET_PLAYER_INVENTORY
);

/// An item entity flies to a collector.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TakeItemEntity {
    /// Item entity id.
    #[mc(varint)]
    pub item_id: i32,
    /// Collector entity id.
    #[mc(varint)]
    pub collector_id: i32,
    /// Amount taken.
    #[mc(varint)]
    pub amount: i32,
}
packet!(TakeItemEntity, Play, Clientbound, cb::TAKE_ITEM_ENTITY);

/// Selects an item inside a bundle.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SelectBundleItem {
    /// Slot of the bundle.
    #[mc(varint)]
    pub slot_id: i32,
    /// Selected index or minus one.
    #[mc(varint)]
    pub selected_item_index: i32,
}
packet!(
    SelectBundleItem,
    Play,
    Serverbound,
    sb::BUNDLE_ITEM_SELECTED
);

/// Clicks a container button.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ContainerButtonClick {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
    #[mc(varint)]
    pub button_id: i32,
}
packet!(
    ContainerButtonClick,
    Play,
    Serverbound,
    sb::CONTAINER_BUTTON_CLICK
);

/// Clicks a container slot.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ContainerClick {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
    #[mc(varint)]
    pub state_id: i32,
    /// Clicked slot.
    pub slot: i16,
    pub button: i8,
    /// Click input id.
    #[mc(varint)]
    pub input: i32,
    /// Slots the client changed.
    #[mc(list = 128)]
    pub changed_slots: Vec<(i16, HashedStack)>,
    /// Cursor stack.
    pub carried: HashedStack,
}
packet!(ContainerClick, Play, Serverbound, sb::CONTAINER_CLICK);

/// Closes a container window.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ContainerCloseIn {
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
}
packet!(ContainerCloseIn, Play, Serverbound, sb::CONTAINER_CLOSE);

/// A slot toggle changed.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ContainerSlotStateChanged {
    #[mc(varint)]
    pub slot_id: i32,
    /// Window id.
    #[mc(varint)]
    pub container_id: i32,
    pub new_state: bool,
}
packet!(
    ContainerSlotStateChanged,
    Play,
    Serverbound,
    sb::CONTAINER_SLOT_STATE_CHANGED
);

/// Edits or signs a book.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct EditBook {
    /// Inventory slot.
    #[mc(varint)]
    pub slot: i32,
    #[mc(list = 100)]
    pub pages: Vec<String>,
    /// Title when signing.
    pub title: Option<String>,
}
packet!(EditBook, Play, Serverbound, sb::EDIT_BOOK);

/// Picks the block under the crosshair.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PickItemFromBlock {
    /// Block position.
    pub pos: BlockPos,
    /// Include block entity data.
    pub include_data: bool,
}
packet!(
    PickItemFromBlock,
    Play,
    Serverbound,
    sb::PICK_ITEM_FROM_BLOCK
);

/// Picks the entity under the crosshair.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PickItemFromEntity {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    /// Include entity data.
    pub include_data: bool,
}
packet!(
    PickItemFromEntity,
    Play,
    Serverbound,
    sb::PICK_ITEM_FROM_ENTITY
);

/// New anvil item name.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RenameItem {
    pub name: String,
}
packet!(RenameItem, Play, Serverbound, sb::RENAME_ITEM);

/// Selects a villager trade.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SelectTrade {
    /// Trade index.
    #[mc(varint)]
    pub item: i32,
}
packet!(SelectTrade, Play, Serverbound, sb::SELECT_TRADE);

/// Selects a hotbar slot.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetCarriedItem {
    /// Slot 0 to 8.
    pub slot: i16,
}
packet!(SetCarriedItem, Play, Serverbound, sb::SET_CARRIED_ITEM);

/// Creative mode inventory change.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetCreativeModeSlot {
    /// Slot index.
    pub slot: i16,
    /// Stack.
    pub item: UntrustedItemStack,
}
packet!(
    SetCreativeModeSlot,
    Play,
    Serverbound,
    sb::SET_CREATIVE_MODE_SLOT
);

// Sample data. Registry names are looked up so ids stay right if the registries change.

fn reg(r: &magnetite_data::registry::Registry, name: &str) -> i32 {
    r.id(name)
        .unwrap_or_else(|| panic!("unknown {} {name}", r.key)) as i32
}

fn synced(registry: &str, name: &str) -> i32 {
    magnetite_data::network::registry(registry)
        .unwrap_or_else(|| panic!("no registry {registry}"))
        .id_of(name)
        .unwrap_or_else(|| panic!("no {registry} entry {name}")) as i32
}

fn item(name: &str) -> i32 {
    reg(&magnetite_data::registries::ITEM, name)
}

fn effect(name: &str) -> i32 {
    reg(&magnetite_data::registries::MOB_EFFECT, name)
}

fn sound(name: &str) -> Holder<SoundDef> {
    Holder::Reference(reg(&magnetite_data::registries::SOUND_EVENT, name))
}

fn text(s: &str) -> Component {
    Component::text(s)
}

fn tmpl(name: &str, count: i32) -> ItemStackTemplate {
    ItemStackTemplate::new(item(name), count)
}

fn effect_instance(name: &str, hidden: bool) -> StatusEffectInstance {
    let inner = EffectDetails {
        amplifier: 0,
        duration: 100,
        ambient: false,
        show_particles: true,
        show_icon: true,
        hidden: None,
    };
    StatusEffectInstance {
        effect: effect(name),
        details: EffectDetails {
            amplifier: 1,
            duration: 600,
            ambient: true,
            show_particles: false,
            show_icon: true,
            hidden: if hidden { Some(Box::new(inner)) } else { None },
        },
    }
}

fn plain_stack(
    item_name: &str,
    count: i32,
    comps: Vec<TypedComponent>,
    removed: &[&str],
) -> ItemStack {
    ItemStack {
        count,
        item: item(item_name),
        components: ComponentPatch {
            added: comps,
            removed: removed
                .iter()
                .map(|n| reg(&magnetite_data::registries::DATA_COMPONENT_TYPE, n))
                .collect(),
        },
    }
}

fn tc(name: &str, v: ComponentValue) -> TypedComponent {
    TypedComponent::named(name, v)
}

fn ids(r: &magnetite_data::registry::Registry, names: &[&str]) -> HolderIdSet {
    HolderIdSet::Ids(names.iter().map(|n| reg(r, n)).collect())
}

/// One valid value for every network synchronized data component.
pub(crate) fn one_of_each_component() -> Vec<TypedComponent> {
    use ComponentValue as V;
    let reg_item = &magnetite_data::registries::ITEM;
    let reg_block = &magnetite_data::registries::BLOCK;
    let var = |name: &str, v: i32| tc(name, V::VarInt(v));
    let diamond = tmpl("minecraft:diamond", 2);
    let mut sword = tmpl("minecraft:diamond_sword", 1);
    sword
        .components
        .added
        .push(tc("minecraft:damage", V::VarInt(12)));
    let sounds_pair = (
        sound("minecraft:entity.generic.eat"),
        sound("minecraft:item.shield.block"),
    );
    let explosion = FireworkExplosion {
        shape: 2,
        colors: vec![0xFF0000, 0x00FF00],
        fade_colors: vec![0x0000FF],
        has_trail: true,
        has_twinkle: false,
    };
    let kinetic_cond = KineticCondition {
        max_duration_ticks: 60,
        min_speed: 0.5,
        min_relative_speed: 0.25,
    };

    vec![
        tc(
            "minecraft:custom_data",
            V::Nbt(Tag::Compound(compound! {"key" => 5i32})),
        ),
        var("minecraft:max_stack_size", 16),
        var("minecraft:max_damage", 250),
        var("minecraft:damage", 7),
        tc("minecraft:unbreakable", V::Unit),
        tc(
            "minecraft:use_effects",
            V::UseEffects(UseEffects {
                can_sprint: true,
                interact_vibrations: false,
                speed_multiplier: 0.5,
            }),
        ),
        tc("minecraft:custom_name", V::Text(text("Custom"))),
        tc("minecraft:minimum_attack_charge", V::Float(0.5)),
        var(
            "minecraft:damage_type",
            synced("minecraft:damage_type", "minecraft:arrow"),
        ),
        tc("minecraft:item_name", V::Text(text("Named"))),
        tc("minecraft:item_model", V::Ident("minecraft:diamond".into())),
        tc("minecraft:lore", V::Lore(vec![text("one"), text("two")])),
        var("minecraft:rarity", 2),
        tc(
            "minecraft:enchantments",
            V::Enchantments(vec![EnchantmentLevel {
                enchantment: synced("minecraft:enchantment", "minecraft:sharpness"),
                level: 3,
            }]),
        ),
        tc(
            "minecraft:can_place_on",
            V::AdventurePredicate(vec![BlockPredicate {
                blocks: Some(ids(reg_block, &["minecraft:stone", "minecraft:dirt"])),
                properties: None,
                nbt: None,
                components: ComponentMatchers::default(),
            }]),
        ),
        tc(
            "minecraft:can_break",
            V::AdventurePredicate(vec![BlockPredicate {
                blocks: Some(HolderIdSet::Tag("minecraft:logs".into())),
                properties: Some(vec![
                    PropertyMatcher {
                        name: "axis".into(),
                        value: ValueMatcher::Exact("y".into()),
                    },
                    PropertyMatcher {
                        name: "age".into(),
                        value: ValueMatcher::Ranged {
                            min: Some("1".into()),
                            max: None,
                        },
                    },
                ]),
                nbt: Some(Tag::Compound(compound! {"x" => 1i32})),
                components: ComponentMatchers {
                    exact: vec![tc("minecraft:damage", V::VarInt(3))],
                    partial: vec![],
                },
            }]),
        ),
        tc(
            "minecraft:attribute_modifiers",
            V::AttributeModifiers(vec![
                AttributeEntry {
                    attribute: reg(
                        &magnetite_data::registries::ATTRIBUTE,
                        "minecraft:attack_damage",
                    ),
                    id: "minecraft:base_attack_damage".into(),
                    amount: 7.0,
                    operation: 0,
                    slot: 1,
                    display: AttributeDisplay::Default,
                },
                AttributeEntry {
                    attribute: reg(&magnetite_data::registries::ATTRIBUTE, "minecraft:armor"),
                    id: "minecraft:test".into(),
                    amount: -0.5,
                    operation: 2,
                    slot: 8,
                    display: AttributeDisplay::Hidden,
                },
                AttributeEntry {
                    attribute: reg(
                        &magnetite_data::registries::ATTRIBUTE,
                        "minecraft:max_health",
                    ),
                    id: "minecraft:other".into(),
                    amount: 4.0,
                    operation: 1,
                    slot: 0,
                    display: AttributeDisplay::Override(text("Extra health")),
                },
            ]),
        ),
        tc(
            "minecraft:custom_model_data",
            V::CustomModelData(CustomModelData {
                floats: vec![1.5, 2.5],
                flags: vec![true, false],
                strings: vec!["a".into()],
                colors: vec![0x112233],
            }),
        ),
        tc(
            "minecraft:tooltip_display",
            V::TooltipDisplay(TooltipDisplay {
                split_lines: false,
                hide_tooltip: true,
                hidden: vec![VarInt(reg(
                    &magnetite_data::registries::DATA_COMPONENT_TYPE,
                    "minecraft:lore",
                ))],
            }),
        ),
        var("minecraft:repair_cost", 4),
        tc("minecraft:creative_slot_lock", V::Unit),
        tc("minecraft:enchantment_glint_override", V::Bool(true)),
        tc(
            "minecraft:intangible_projectile",
            V::Nbt(Tag::Compound(compound! {})),
        ),
        tc(
            "minecraft:food",
            V::Food(FoodProperties {
                nutrition: 4,
                saturation: 2.5,
                can_always_eat: true,
            }),
        ),
        tc(
            "minecraft:consumable",
            V::Consumable(Consumable {
                consume_seconds: 1.6,
                animation: 1,
                sound: Some(sounds_pair.0.clone()),
                has_consume_particles: true,
                effects: vec![
                    ConsumeEffect::ApplyEffects {
                        effects: vec![effect_instance("minecraft:speed", true)],
                        probability: 0.5,
                    },
                    ConsumeEffect::RemoveEffects(ids(
                        &magnetite_data::registries::MOB_EFFECT,
                        &["minecraft:poison"],
                    )),
                    ConsumeEffect::ClearAllEffects,
                    ConsumeEffect::TeleportRandomly {
                        diameter: 16.0,
                        directional_particles: true,
                    },
                    ConsumeEffect::PlaySound(sounds_pair.1.clone()),
                ],
            }),
        ),
        tc(
            "minecraft:use_remainder",
            V::ItemTemplate(tmpl("minecraft:bowl", 1)),
        ),
        tc(
            "minecraft:use_cooldown",
            V::UseCooldown(UseCooldown {
                seconds: 2.0,
                group: Some("minecraft:test".into()),
            }),
        ),
        tc(
            "minecraft:damage_resistant",
            V::HolderSet(HolderIdSet::Tag("minecraft:is_fire".into())),
        ),
        tc(
            "minecraft:tool",
            V::Tool(Tool {
                rules: vec![
                    ToolRule {
                        blocks: HolderIdSet::Tag("minecraft:mineable/pickaxe".into()),
                        speed: Some(8.0),
                        correct_for_drops: Some(true),
                    },
                    ToolRule {
                        blocks: ids(reg_block, &["minecraft:cobweb"]),
                        speed: None,
                        correct_for_drops: None,
                    },
                ],
                default_mining_speed: 1.0,
                damage_per_block: 1,
                can_destroy_blocks_in_creative: false,
            }),
        ),
        tc(
            "minecraft:weapon",
            V::Weapon(Weapon {
                item_damage_per_attack: 2,
                disable_blocking_for_seconds: 5.0,
            }),
        ),
        tc(
            "minecraft:attack_range",
            V::AttackRange(AttackRange {
                min_reach: 0.0,
                max_reach: 3.0,
                min_creative_reach: 0.0,
                max_creative_reach: 5.0,
                hitbox_margin: 0.3,
                mob_factor: 1.0,
            }),
        ),
        var("minecraft:enchantable", 15),
        tc(
            "minecraft:equippable",
            V::Equippable(Equippable {
                slot: 5,
                equip_sound: Some(sound("minecraft:item.armor.equip_iron")),
                asset_id: Some("minecraft:iron".into()),
                camera_overlay: Some("minecraft:misc/pumpkinblur".into()),
                allowed_entities: Some(ids(
                    &magnetite_data::registries::ENTITY_TYPE,
                    &["minecraft:zombie"],
                )),
                dispensable: true,
                swappable: false,
                damage_on_hurt: true,
                equip_on_interact: false,
                can_be_sheared: true,
                shearing_sound: Some(sound("minecraft:item.shears.snip")),
            }),
        ),
        tc(
            "minecraft:repairable",
            V::HolderSet(ids(reg_item, &["minecraft:iron_ingot"])),
        ),
        tc("minecraft:glider", V::Unit),
        tc(
            "minecraft:tooltip_style",
            V::Ident("minecraft:custom".into()),
        ),
        tc(
            "minecraft:death_protection",
            V::DeathProtection(vec![
                ConsumeEffect::ClearAllEffects,
                ConsumeEffect::ApplyEffects {
                    effects: vec![effect_instance("minecraft:regeneration", false)],
                    probability: 1.0,
                },
            ]),
        ),
        tc(
            "minecraft:blocks_attacks",
            V::BlocksAttacks(BlocksAttacks {
                block_delay_seconds: 0.25,
                disable_cooldown_scale: 1.0,
                damage_reductions: vec![
                    DamageReduction {
                        horizontal_blocking_angle: 90.0,
                        damage_types: Some(HolderIdSet::Ids(vec![synced(
                            "minecraft:damage_type",
                            "minecraft:arrow",
                        )])),
                        base: 0.0,
                        factor: 1.0,
                    },
                    DamageReduction {
                        horizontal_blocking_angle: 45.0,
                        damage_types: None,
                        base: 1.0,
                        factor: 0.5,
                    },
                ],
                item_damage: ItemDamageFunction {
                    threshold: 3.0,
                    base: 1.0,
                    factor: 1.0,
                },
                bypassed_by: Some(HolderIdSet::Tag("minecraft:bypasses_shield".into())),
                block_sound: Some(sounds_pair.1.clone()),
                disable_sound: Some(sounds_pair.0.clone()),
            }),
        ),
        tc(
            "minecraft:piercing_weapon",
            V::PiercingWeapon(PiercingWeapon {
                deals_knockback: true,
                dismounts: false,
                sound: Some(sounds_pair.0.clone()),
                hit_sound: None,
            }),
        ),
        tc(
            "minecraft:kinetic_weapon",
            V::KineticWeapon(KineticWeapon {
                contact_cooldown_ticks: 10,
                delay_ticks: 5,
                dismount_conditions: Some(kinetic_cond.clone()),
                knockback_conditions: None,
                damage_conditions: Some(kinetic_cond),
                forward_movement: 0.5,
                damage_multiplier: 1.5,
                sound: None,
                hit_sound: Some(sounds_pair.1.clone()),
            }),
        ),
        tc(
            "minecraft:attack_animation",
            V::Swing(SwingAnimation {
                kind: 2,
                duration: 12,
            }),
        ),
        tc(
            "minecraft:interact_animation",
            V::Swing(SwingAnimation {
                kind: 2,
                duration: 8,
            }),
        ),
        var("minecraft:additional_trade_cost", 2),
        var(
            "minecraft:block_transformer",
            synced("minecraft:block_transformer", "minecraft:axe"),
        ),
        var("minecraft:villager_food", 3),
        tc(
            "minecraft:stored_enchantments",
            V::Enchantments(vec![EnchantmentLevel {
                enchantment: synced("minecraft:enchantment", "minecraft:mending"),
                level: 1,
            }]),
        ),
        var("minecraft:dye", 5),
        tc("minecraft:dyed_color", V::Int(0xA06540)),
        var("minecraft:map_id", 12),
        tc(
            "minecraft:map_decorations",
            V::Nbt(Tag::Compound(compound! {})),
        ),
        var("minecraft:map_post_processing", 1),
        tc(
            "minecraft:charged_projectiles",
            V::TemplateList(vec![tmpl("minecraft:arrow", 1), sword.clone()]),
        ),
        tc(
            "minecraft:bundle_contents",
            V::TemplateList(vec![diamond.clone(), tmpl("minecraft:apple", 3)]),
        ),
        tc(
            "minecraft:potion_contents",
            V::PotionContents(PotionContents {
                potion: Some(VarInt(reg(
                    &magnetite_data::registries::POTION,
                    "minecraft:swiftness",
                ))),
                custom_color: Some(0x336699),
                custom_effects: vec![effect_instance("minecraft:strength", false)],
                custom_name: Some("custom".into()),
            }),
        ),
        tc("minecraft:potion_duration_scale", V::Float(0.5)),
        tc(
            "minecraft:suspicious_stew_effects",
            V::StewEffects(vec![StewEffect {
                effect: effect("minecraft:night_vision"),
                duration: 100,
            }]),
        ),
        tc(
            "minecraft:writable_book_content",
            V::WritableBook(vec![
                Filterable {
                    raw: "page one".to_string(),
                    filtered: None,
                },
                Filterable {
                    raw: "page two".to_string(),
                    filtered: Some("page ***".to_string()),
                },
            ]),
        ),
        tc(
            "minecraft:written_book_content",
            V::WrittenBook(WrittenBookContent {
                title: Filterable {
                    raw: "Title".into(),
                    filtered: None,
                },
                author: "Author".into(),
                generation: 1,
                pages: vec![
                    Filterable {
                        raw: text("first"),
                        filtered: None,
                    },
                    Filterable {
                        raw: text("second"),
                        filtered: Some(text("s***")),
                    },
                ],
                resolved: true,
            }),
        ),
        tc(
            "minecraft:trim",
            V::Trim(Box::new(ArmorTrim {
                material: Holder::Reference(synced("minecraft:trim_material", "minecraft:gold")),
                pattern: Holder::Direct(TrimPatternDef {
                    asset: "minecraft:test".into(),
                    description: text("Pattern"),
                    decal: true,
                }),
            })),
        ),
        tc(
            "minecraft:debug_stick_state",
            V::Nbt(Tag::Compound(compound! {})),
        ),
        tc(
            "minecraft:entity_data",
            V::TypedData(TypedEntityData {
                kind: reg(&magnetite_data::registries::ENTITY_TYPE, "minecraft:pig"),
                tag: Tag::Compound(compound! {"Silent" => true}),
            }),
        ),
        tc(
            "minecraft:bucket_entity_data",
            V::Nbt(Tag::Compound(compound! {"Age" => 5i32})),
        ),
        tc(
            "minecraft:block_entity_data",
            V::TypedData(TypedEntityData {
                kind: reg(
                    &magnetite_data::registries::BLOCK_ENTITY_TYPE,
                    "minecraft:chest",
                ),
                tag: Tag::Compound(compound! {"Lock" => "key"}),
            }),
        ),
        tc(
            "minecraft:instrument",
            V::Instrument(Holder::Reference(synced(
                "minecraft:instrument",
                "minecraft:ponder_goat_horn",
            ))),
        ),
        tc(
            "minecraft:provides_trim_material",
            V::TrimMaterial(Holder::Direct(TrimMaterialDef {
                palette: "minecraft:custom".into(),
                description: text("Custom material"),
            })),
        ),
        var("minecraft:ominous_bottle_amplifier", 3),
        tc(
            "minecraft:jukebox_playable",
            V::Jukebox(Holder::Reference(synced(
                "minecraft:jukebox_song",
                "minecraft:cat",
            ))),
        ),
        tc(
            "minecraft:provides_banner_patterns",
            V::HolderSet(HolderIdSet::Ids(vec![synced(
                "minecraft:banner_pattern",
                "minecraft:globe",
            )])),
        ),
        tc(
            "minecraft:recipes",
            V::Nbt(Tag::List(vec![Tag::String("minecraft:stick".into())])),
        ),
        tc(
            "minecraft:lodestone_tracker",
            V::Lodestone(LodestoneTracker {
                target: Some(GlobalPos {
                    dimension: "minecraft:overworld".into(),
                    pos: BlockPos { x: 5, y: 64, z: -9 },
                }),
                tracked: true,
            }),
        ),
        tc(
            "minecraft:firework_explosion",
            V::FireworkExplosion(explosion.clone()),
        ),
        tc(
            "minecraft:fireworks",
            V::Fireworks(Fireworks {
                flight_duration: 2,
                explosions: vec![explosion],
            }),
        ),
        tc(
            "minecraft:profile",
            V::Profile(ResolvableProfile {
                profile: ProfileData::Full(GameProfile {
                    id: Uuid::from_u128(0xABCD),
                    name: "Notch".into(),
                    properties: vec![],
                }),
                skin: SkinPatch::default(),
            }),
        ),
        tc(
            "minecraft:note_block_sound",
            V::Ident("minecraft:custom_head".into()),
        ),
        tc(
            "minecraft:banner_patterns",
            V::BannerLayers(vec![
                BannerLayer {
                    pattern: Holder::Reference(synced(
                        "minecraft:banner_pattern",
                        "minecraft:creeper",
                    )),
                    color: 3,
                },
                BannerLayer {
                    pattern: Holder::Direct(BannerPatternDef {
                        asset: "minecraft:custom".into(),
                        translation_key: "block.minecraft.banner.custom".into(),
                    }),
                    color: 14,
                },
            ]),
        ),
        var("minecraft:base_color", 11),
        tc(
            "minecraft:pot_decorations",
            V::PotDecorations(PotDecorations {
                back: Some(tmpl("minecraft:brick", 1)),
                left: None,
                right: Some(tmpl("minecraft:brick", 1)),
                front: None,
            }),
        ),
        tc(
            "minecraft:container",
            V::Container(vec![
                Some(tmpl("minecraft:stone", 5)),
                None,
                Some(sword.clone()),
            ]),
        ),
        tc(
            "minecraft:block_state",
            V::BlockState(vec![("facing".into(), "north".into())]),
        ),
        tc(
            "minecraft:bees",
            V::Bees(vec![BeeOccupant {
                entity: TypedEntityData {
                    kind: reg(&magnetite_data::registries::ENTITY_TYPE, "minecraft:bee"),
                    tag: Tag::Compound(compound! {}),
                },
                ticks_in_hive: 10,
                min_ticks_in_hive: 600,
            }]),
        ),
        tc(
            "minecraft:sulfur_cube_content",
            V::ItemTemplate(tmpl("minecraft:stone", 1)),
        ),
        tc("minecraft:lock", V::Nbt(Tag::Compound(compound! {}))),
        tc(
            "minecraft:container_loot",
            V::Nbt(Tag::Compound(
                compound! {"loot_table" => "minecraft:chests/simple_dungeon"},
            )),
        ),
        tc(
            "minecraft:break_sound",
            V::Sound(sound("minecraft:block.anvil.break")),
        ),
        tc(
            "minecraft:compostable",
            V::ResolvableInt(ResolvableInt::Constant(2)),
        ),
        tc(
            "minecraft:cooking_fuel",
            V::Fuel(FuelProperties {
                amount: ResolvableInt::Constant(1600),
                speed_multiplier: ResolvableFloat::Constant(1.0),
            }),
        ),
        tc(
            "minecraft:brewing_fuel",
            V::Fuel(FuelProperties {
                amount: ResolvableInt::Constant(20),
                speed_multiplier: ResolvableFloat::Constant(2.0),
            }),
        ),
        tc(
            "minecraft:mob_visibility",
            V::MobVisibility(MobVisibility {
                entity_types: ids(
                    &magnetite_data::registries::ENTITY_TYPE,
                    &["minecraft:skeleton"],
                ),
                visibility: 0.5,
            }),
        ),
        var(
            "minecraft:villager/variant",
            reg(
                &magnetite_data::registries::VILLAGER_TYPE,
                "minecraft:desert",
            ),
        ),
        var(
            "minecraft:wolf/variant",
            synced("minecraft:wolf_variant", "minecraft:pale"),
        ),
        var(
            "minecraft:wolf/sound_variant",
            synced("minecraft:wolf_sound_variant", "minecraft:big"),
        ),
        var("minecraft:wolf/collar", 4),
        var("minecraft:fox/variant", 1),
        var("minecraft:salmon/size", 2),
        var("minecraft:parrot/variant", 3),
        var("minecraft:tropical_fish/pattern", 0),
        var("minecraft:tropical_fish/base_color", 6),
        var("minecraft:tropical_fish/pattern_color", 9),
        var("minecraft:mooshroom/variant", 1),
        var("minecraft:rabbit/variant", 99),
        var(
            "minecraft:pig/variant",
            synced("minecraft:pig_variant", "minecraft:cold"),
        ),
        var(
            "minecraft:pig/sound_variant",
            synced("minecraft:pig_sound_variant", "minecraft:mini"),
        ),
        var(
            "minecraft:cow/variant",
            synced("minecraft:cow_variant", "minecraft:warm"),
        ),
        var(
            "minecraft:cow/sound_variant",
            synced("minecraft:cow_sound_variant", "minecraft:moody"),
        ),
        var(
            "minecraft:chicken/variant",
            synced("minecraft:chicken_variant", "minecraft:cold"),
        ),
        var(
            "minecraft:chicken/sound_variant",
            synced("minecraft:chicken_sound_variant", "minecraft:picky"),
        ),
        var(
            "minecraft:zombie_nautilus/variant",
            synced("minecraft:zombie_nautilus_variant", "minecraft:warm"),
        ),
        var(
            "minecraft:frog/variant",
            synced("minecraft:frog_variant", "minecraft:warm"),
        ),
        var("minecraft:horse/variant", 4),
        tc(
            "minecraft:painting/variant",
            V::PaintingVariant(Holder::Reference(synced(
                "minecraft:painting_variant",
                "minecraft:kebab",
            ))),
        ),
        var("minecraft:llama/variant", 2),
        var("minecraft:axolotl/variant", 3),
        var(
            "minecraft:cat/variant",
            synced("minecraft:cat_variant", "minecraft:calico"),
        ),
        var(
            "minecraft:cat/sound_variant",
            synced("minecraft:cat_sound_variant", "minecraft:royal"),
        ),
        var("minecraft:cat/collar", 1),
        var("minecraft:sheep/color", 7),
        var("minecraft:shulker/color", 10),
        var(
            "minecraft:provides_pottery_pattern",
            synced("minecraft:decorated_pot_pattern", "minecraft:angler"),
        ),
        tc(
            "minecraft:sign_text_front",
            V::Sign(Box::new(SignText {
                messages: SignLines([text("a"), text("b"), text("c"), text("d")]),
                filtered: None,
                color: 15,
                glowing: true,
            })),
        ),
        tc(
            "minecraft:sign_text_back",
            V::Sign(Box::new(SignText {
                messages: SignLines([text("1"), text(""), text(""), text("4")]),
                filtered: Some(SignLines([text("w"), text("x"), text("y"), text("z")])),
                color: 0,
                glowing: false,
            })),
        ),
        tc("minecraft:waxed", V::Unit),
        var("minecraft:cushion/color", 12),
    ]
}

/// Extra component values that cover other branches of the codecs.
pub(crate) fn branch_coverage_components() -> Vec<TypedComponent> {
    use ComponentValue as V;
    let reg_block = &magnetite_data::registries::BLOCK;
    vec![
        tc(
            "minecraft:can_place_on",
            V::AdventurePredicate(vec![
                BlockPredicate {
                    blocks: None,
                    properties: Some(vec![PropertyMatcher {
                        name: "facing".into(),
                        value: ValueMatcher::Ranged {
                            min: Some("a".into()),
                            max: Some("z".into()),
                        },
                    }]),
                    nbt: None,
                    components: ComponentMatchers::default(),
                },
                BlockPredicate {
                    blocks: Some(ids(reg_block, &[])),
                    properties: None,
                    nbt: None,
                    components: ComponentMatchers::default(),
                },
            ]),
        ),
        tc(
            "minecraft:can_break",
            V::AdventurePredicate(vec![BlockPredicate {
                blocks: None,
                properties: None,
                nbt: None,
                components: ComponentMatchers {
                    exact: vec![],
                    partial: vec![
                        PartialPredicate {
                            is_predicate_type: false,
                            kind: reg(
                                &magnetite_data::registries::DATA_COMPONENT_TYPE,
                                "minecraft:lore",
                            ),
                            value: Tag::Compound(compound! {}),
                        },
                        PartialPredicate {
                            is_predicate_type: true,
                            kind: reg(
                                &magnetite_data::registries::DATA_COMPONENT_PREDICATE_TYPE,
                                "minecraft:damage",
                            ),
                            value: Tag::Compound(compound! {"durability" => 5i32}),
                        },
                    ],
                },
            }]),
        ),
        tc(
            "minecraft:instrument",
            V::Instrument(Holder::Direct(InstrumentDef {
                sound: sound("minecraft:item.goat_horn.sound.0"),
                use_duration: 7.0,
                range: 256.0,
                durability_damage: 1,
                description: text("Horn"),
            })),
        ),
        tc(
            "minecraft:jukebox_playable",
            V::Jukebox(Holder::Direct(JukeboxSongDef {
                sound: Holder::Direct(SoundDef {
                    id: "minecraft:custom.song".into(),
                    fixed_range: Some(16.0),
                }),
                description: text("Song"),
                length_in_seconds: 120.5,
                comparator_output: 7,
            })),
        ),
        tc(
            "minecraft:painting/variant",
            V::PaintingVariant(Holder::Direct(PaintingDef {
                width: 3,
                height: 2,
                asset: "minecraft:custom".into(),
                title: Some(text("T")),
                author: Some(text("A")),
            })),
        ),
        tc(
            "minecraft:profile",
            V::Profile(ResolvableProfile {
                profile: ProfileData::Partial(PartialProfile {
                    name: Some("Alex".into()),
                    id: Some(Uuid::from_u128(7)),
                    properties: vec![],
                }),
                skin: SkinPatch {
                    body: Some("minecraft:entity/player/wide/steve".into()),
                    cape: Some("minecraft:entity/cape".into()),
                    elytra: Some("minecraft:entity/elytra".into()),
                    slim: Some(false),
                },
            }),
        ),
        tc(
            "minecraft:compostable",
            V::ResolvableInt(ResolvableInt::Reference("minecraft:test".into())),
        ),
        tc(
            "minecraft:cooking_fuel",
            V::Fuel(FuelProperties {
                amount: ResolvableInt::Reference("minecraft:test".into()),
                speed_multiplier: ResolvableFloat::Reference("minecraft:test".into()),
            }),
        ),
        tc(
            "minecraft:trim",
            V::Trim(Box::new(ArmorTrim {
                material: Holder::Direct(TrimMaterialDef {
                    palette: "minecraft:custom".into(),
                    description: text("M"),
                }),
                pattern: Holder::Reference(synced("minecraft:trim_pattern", "minecraft:bolt")),
            })),
        ),
        tc(
            "minecraft:equippable",
            V::Equippable(Equippable {
                slot: 0,
                equip_sound: Some(Holder::Direct(SoundDef {
                    id: "minecraft:custom.equip".into(),
                    fixed_range: None,
                })),
                asset_id: None,
                camera_overlay: None,
                allowed_entities: Some(HolderIdSet::Tag("minecraft:zombies".into())),
                dispensable: false,
                swappable: true,
                damage_on_hurt: false,
                equip_on_interact: true,
                can_be_sheared: false,
                shearing_sound: Some(sound("minecraft:item.shears.snip")),
            }),
        ),
        tc(
            "minecraft:potion_contents",
            V::PotionContents(PotionContents {
                potion: None,
                custom_color: None,
                custom_effects: vec![],
                custom_name: None,
            }),
        ),
        tc("minecraft:container", V::Container(vec![])),
        tc(
            "minecraft:custom_model_data",
            V::CustomModelData(CustomModelData::default()),
        ),
    ]
}

fn stack_with(components: Vec<TypedComponent>) -> ItemStack {
    plain_stack("minecraft:stick", 1, components, &[])
}

pub(crate) fn samples(out: &mut Vec<Sample>) {
    use crate::samples::add;
    let stone = item("minecraft:stone");
    let removed_one = plain_stack(
        "minecraft:diamond_sword",
        1,
        vec![],
        &["minecraft:attribute_modifiers"],
    );
    let removed_many = plain_stack(
        "minecraft:diamond_sword",
        2,
        vec![tc("minecraft:damage", ComponentValue::VarInt(4))],
        &[
            "minecraft:lore",
            "minecraft:enchantments",
            "minecraft:rarity",
        ],
    );

    add(
        out,
        "play/container_close",
        ContainerClose { container_id: 3 },
    );
    add(
        out,
        "play/container_set_content",
        ContainerSetContent {
            container_id: 0,
            state_id: 12,
            items: vec![
                ItemStack::empty(),
                ItemStack::new(stone, 64),
                removed_one.clone(),
                removed_many.clone(),
                stack_with(vec![tc("minecraft:damage", ComponentValue::VarInt(2))]),
            ],
            carried: ItemStack::new(item("minecraft:apple"), 5),
        },
    );
    add(
        out,
        "play/container_set_content_empty",
        ContainerSetContent {
            container_id: 1,
            state_id: 0,
            items: vec![],
            carried: ItemStack::empty(),
        },
    );
    let all = one_of_each_component();
    for (i, chunk) in all.chunks(8).enumerate() {
        add(
            out,
            &format!("play/container_set_content_components_{i:02}"),
            ContainerSetContent {
                container_id: 2,
                state_id: i as i32,
                items: chunk.iter().map(|c| stack_with(vec![c.clone()])).collect(),
                carried: ItemStack::empty(),
            },
        );
    }
    add(
        out,
        "play/container_set_content_all_components",
        ContainerSetContent {
            container_id: 2,
            state_id: 99,
            items: vec![stack_with(all.clone())],
            carried: stack_with(branch_coverage_components()),
        },
    );
    for (i, c) in branch_coverage_components().into_iter().enumerate() {
        add(
            out,
            &format!("play/container_set_slot_extra_{i:02}"),
            ContainerSetSlot {
                container_id: 2,
                state_id: 1,
                slot: i as i16,
                item: stack_with(vec![c]),
            },
        );
    }
    add(
        out,
        "play/container_set_data",
        ContainerSetData {
            container_id: 4,
            id: 0,
            value: 200,
        },
    );
    add(
        out,
        "play/container_set_slot",
        ContainerSetSlot {
            container_id: 0,
            state_id: 5,
            slot: 36,
            item: ItemStack::new(stone, 1),
        },
    );
    add(
        out,
        "play/container_set_slot_empty",
        ContainerSetSlot {
            container_id: -1,
            state_id: 0,
            slot: -1,
            item: ItemStack::empty(),
        },
    );
    add(
        out,
        "play/cooldown",
        Cooldown {
            group: "minecraft:ender_pearl".into(),
            duration: 20,
        },
    );

    let trade = |a: &str, ac: i32, b: Option<(&str, i32)>, r: &str, rc: i32| MerchantOffer {
        cost_a: ItemCost {
            item: item(a),
            count: ac,
            components: vec![],
        },
        result: ItemStack::new(item(r), rc),
        cost_b: b.map(|(n, c)| ItemCost {
            item: item(n),
            count: c,
            components: vec![tc("minecraft:damage", ComponentValue::VarInt(0))],
        }),
        out_of_stock: false,
        uses: 2,
        max_uses: 12,
        xp: 5,
        special_price_diff: -1,
        price_multiplier: 0.05,
        demand: 3,
        no_orb: false,
    };
    add(
        out,
        "play/merchant_offers",
        MerchantOffers {
            container_id: 6,
            offers: vec![
                trade("minecraft:emerald", 1, None, "minecraft:bread", 6),
                trade(
                    "minecraft:emerald",
                    8,
                    Some(("minecraft:iron_ingot", 3)),
                    "minecraft:iron_sword",
                    1,
                ),
                MerchantOffer {
                    out_of_stock: true,
                    uses: 12,
                    ..trade("minecraft:wheat", 20, None, "minecraft:emerald", 1)
                },
            ],
            level: 2,
            xp: 17,
            show_progress: true,
            can_restock: false,
        },
    );
    add(
        out,
        "play/merchant_offers_empty",
        MerchantOffers {
            container_id: 7,
            offers: vec![],
            level: 1,
            xp: 0,
            show_progress: false,
            can_restock: true,
        },
    );
    add(
        out,
        "play/mount_screen_open",
        MountScreenOpen {
            container_id: 8,
            columns: 5,
            entity_id: 321,
        },
    );
    add(out, "play/open_book", OpenBook { hand: 0 });
    add(out, "play/open_book_offhand", OpenBook { hand: 1 });
    add(
        out,
        "play/open_screen",
        OpenScreen {
            container_id: 9,
            menu: reg(&magnetite_data::registries::MENU, "minecraft:generic_9x3"),
            title: text("Chest"),
        },
    );
    add(
        out,
        "play/set_cursor_item",
        SetCursorItem {
            item: ItemStack::new(stone, 12),
        },
    );
    add(
        out,
        "play/set_cursor_item_empty",
        SetCursorItem {
            item: ItemStack::empty(),
        },
    );
    add(
        out,
        "play/set_equipment",
        SetEquipment {
            entity_id: 55,
            slots: vec![
                (0, ItemStack::new(item("minecraft:diamond_sword"), 1)),
                (5, ItemStack::empty()),
                (4, removed_one),
            ],
        },
    );
    add(
        out,
        "play/set_equipment_single",
        SetEquipment {
            entity_id: 56,
            slots: vec![(1, ItemStack::new(item("minecraft:shield"), 1))],
        },
    );
    add(out, "play/set_held_slot", SetHeldSlot { slot: 4 });
    add(
        out,
        "play/set_player_inventory",
        SetPlayerInventory {
            slot: 40,
            item: ItemStack::new(item("minecraft:torch"), 16),
        },
    );
    add(
        out,
        "play/take_item_entity",
        TakeItemEntity {
            item_id: 400,
            collector_id: 1,
            amount: 3,
        },
    );

    // Serverbound.
    add(
        out,
        "play/bundle_item_selected",
        SelectBundleItem {
            slot_id: 12,
            selected_item_index: 2,
        },
    );
    add(
        out,
        "play/bundle_item_selected_none",
        SelectBundleItem {
            slot_id: 12,
            selected_item_index: -1,
        },
    );
    add(
        out,
        "play/container_button_click",
        ContainerButtonClick {
            container_id: 3,
            button_id: 1,
        },
    );
    add(
        out,
        "play/container_click",
        ContainerClick {
            container_id: 0,
            state_id: 4,
            slot: 10,
            button: 0,
            input: 0,
            changed_slots: vec![(10, HashedStack::Empty)],
            carried: HashedStack::Item {
                item: stone,
                count: 3,
                components: HashedPatchMap {
                    added: vec![(
                        reg(
                            &magnetite_data::registries::DATA_COMPONENT_TYPE,
                            "minecraft:damage",
                        ),
                        -559038737,
                    )],
                    removed: vec![reg(
                        &magnetite_data::registries::DATA_COMPONENT_TYPE,
                        "minecraft:lore",
                    )],
                },
            },
        },
    );
    add(
        out,
        "play/container_click_quick_move",
        ContainerClick {
            container_id: 0,
            state_id: 5,
            slot: -999,
            button: 1,
            input: 1,
            changed_slots: vec![],
            carried: HashedStack::Empty,
        },
    );
    add(
        out,
        "play/container_click_item",
        ContainerClick {
            container_id: 1,
            state_id: 6,
            slot: 3,
            button: 2,
            input: 2,
            changed_slots: vec![(
                3,
                HashedStack::Item {
                    item: stone,
                    count: 1,
                    components: HashedPatchMap::default(),
                },
            )],
            carried: HashedStack::Item {
                item: stone,
                count: 64,
                components: HashedPatchMap::default(),
            },
        },
    );
    add(
        out,
        "play/container_close_in",
        ContainerCloseIn { container_id: 3 },
    );
    add(
        out,
        "play/container_slot_state_changed",
        ContainerSlotStateChanged {
            slot_id: 4,
            container_id: 2,
            new_state: true,
        },
    );
    add(
        out,
        "play/edit_book",
        EditBook {
            slot: 0,
            pages: vec!["first page".into(), "second".into()],
            title: Some("My Book".into()),
        },
    );
    add(
        out,
        "play/edit_book_unsigned",
        EditBook {
            slot: 5,
            pages: vec![],
            title: None,
        },
    );
    add(
        out,
        "play/pick_item_from_block",
        PickItemFromBlock {
            pos: BlockPos {
                x: 10,
                y: 64,
                z: -3,
            },
            include_data: true,
        },
    );
    add(
        out,
        "play/pick_item_from_entity",
        PickItemFromEntity {
            id: 99,
            include_data: false,
        },
    );
    add(
        out,
        "play/rename_item",
        RenameItem {
            name: "Excalibur".into(),
        },
    );
    add(out, "play/select_trade", SelectTrade { item: 2 });
    add(out, "play/set_carried_item", SetCarriedItem { slot: 3 });
    add(
        out,
        "play/set_creative_mode_slot",
        SetCreativeModeSlot {
            slot: 36,
            item: UntrustedItemStack(ItemStack::new(stone, 64)),
        },
    );
    add(
        out,
        "play/set_creative_mode_slot_empty",
        SetCreativeModeSlot {
            slot: -1,
            item: UntrustedItemStack(ItemStack::empty()),
        },
    );
    // Direct jukebox songs and paintings are rejected by the creative slot validation.
    let creative_safe: Vec<TypedComponent> = one_of_each_component()
        .into_iter()
        .chain(branch_coverage_components())
        .filter(|c| {
            let name = magnetite_data::registries::DATA_COMPONENT_TYPE
                .name(c.kind as u32)
                .unwrap_or("");
            let direct = matches!(
                &c.value,
                ComponentValue::Jukebox(Holder::Direct(_))
                    | ComponentValue::PaintingVariant(Holder::Direct(_))
            );
            !name.is_empty() && !direct
        })
        .collect();
    for (i, chunk) in creative_safe.chunks(6).enumerate() {
        add(
            out,
            &format!("play/set_creative_mode_slot_components_{i:02}"),
            SetCreativeModeSlot {
                slot: 9,
                item: UntrustedItemStack(plain_stack("minecraft:stick", 1, chunk.to_vec(), &[])),
            },
        );
    }
    add(
        out,
        "play/set_creative_mode_slot_removed",
        SetCreativeModeSlot {
            slot: 10,
            item: UntrustedItemStack(plain_stack(
                "minecraft:diamond_sword",
                1,
                vec![tc("minecraft:damage", ComponentValue::VarInt(3))],
                &["minecraft:attribute_modifiers"],
            )),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DecodeError;
    use std::collections::BTreeSet;

    #[test]
    fn samples_cover_every_component() {
        let mut seen = BTreeSet::new();
        for c in one_of_each_component() {
            seen.insert(c.kind);
        }
        assert_eq!(seen.len(), 122);
    }

    #[test]
    fn lists_of_clicks_and_books_have_a_bound() {
        let click = |n: usize| {
            let click = ContainerClick {
                container_id: 1,
                state_id: 1,
                slot: 0,
                button: 0,
                input: 0,
                changed_slots: vec![(1, HashedStack::Empty); n],
                carried: HashedStack::Empty,
            };
            let mut w = Vec::new();
            click.encode(&mut w);
            crate::decode_exact::<ContainerClick>(&w)
        };
        assert_eq!(click(128).unwrap().changed_slots.len(), 128);
        assert!(matches!(click(129), Err(DecodeError::TooMany(129, 128))));
        let book = |n: usize| {
            let book = EditBook {
                slot: 0,
                pages: vec!["x".repeat(1024); n],
                title: None,
            };
            let mut w = Vec::new();
            book.encode(&mut w);
            crate::decode_exact::<EditBook>(&w)
        };
        assert_eq!(book(100).unwrap().pages.len(), 100);
        assert!(matches!(book(101), Err(DecodeError::TooMany(101, 100))));
    }

    #[test]
    fn samples_cover_every_particle_with_options() {
        let names: BTreeSet<i32> = super::super::metadata::option_particles()
            .into_iter()
            .map(|p| p.kind)
            .collect();
        // 22 types carry options and heart is a plain one.
        assert_eq!(names.len(), 23);
    }
}
