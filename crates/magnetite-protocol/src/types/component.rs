use super::{GameProfile, GlobalPos, Holder, Property, SoundEvent, VarInt};
use crate::{
    Decode, DecodeError, DecodeResult, Encode, most_from_client, nested, read_len, read_list,
    read_many, read_varint, take, write_bytes, write_varint,
};
use magnetite_nbt::Tag;
use magnetite_text::Component;
use uuid::Uuid;

/// Changes to an item's default components.
#[derive(Debug, Clone, Default)]
pub struct ComponentPatch {
    /// Added or replaced components.
    pub added: Vec<TypedComponent>,
    /// Removed component type ids.
    pub removed: Vec<i32>,
}

impl PartialEq for ComponentPatch {
    // The order of the entries says nothing.
    fn eq(&self, other: &Self) -> bool {
        fn alike<T: PartialEq>(a: &[T], b: &[T]) -> bool {
            a == b || a.len() == b.len() && a.iter().all(|v| b.contains(v))
        }
        alike(&self.added, &other.added) && alike(&self.removed, &other.removed)
    }
}

/// A component type id with its value.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedComponent {
    /// Data component type registry id.
    pub kind: i32,
    pub value: ComponentValue,
}

impl TypedComponent {
    /// Looks the type up by name.
    pub fn named(name: &str, value: ComponentValue) -> Self {
        let kind = magnetite_data::registries::DATA_COMPONENT_TYPE
            .id(name)
            .unwrap_or_else(|| panic!("unknown component {name}")) as i32;
        Self { kind, value }
    }

    fn encode_delimited(&self, w: &mut Vec<u8>) {
        write_varint(w, self.kind);
        let mut inner = Vec::new();
        self.value.encode(&mut inner);
        write_bytes(w, &inner);
    }

    fn decode_delimited(r: &mut &[u8]) -> DecodeResult<Self> {
        let kind = read_varint(r)?;
        let n = read_len(r, r.len())?;
        let mut inner = take(r, n)?;
        let value = ComponentValue::decode_for(kind, &mut inner)?;
        Ok(Self { kind, value })
    }
}

impl Encode for TypedComponent {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.kind);
        self.value.encode(w);
    }
}

impl Decode for TypedComponent {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let kind = read_varint(r)?;
        Ok(Self {
            kind,
            value: ComponentValue::decode_for(kind, r)?,
        })
    }
}

impl ComponentPatch {
    /// Encodes with every value length prefixed.
    pub fn encode_delimited(&self, w: &mut Vec<u8>) {
        write_varint(w, self.added.len() as i32);
        write_varint(w, self.removed.len() as i32);
        self.added.iter().for_each(|c| c.encode_delimited(w));
        self.removed.iter().for_each(|&id| write_varint(w, id));
    }

    /// Decodes the length prefixed form.
    pub fn decode_delimited(r: &mut &[u8]) -> DecodeResult<Self> {
        Self::read(r, TypedComponent::decode_delimited)
    }

    // Every component type comes at most once.
    fn read(
        r: &mut &[u8],
        component: fn(&mut &[u8]) -> DecodeResult<TypedComponent>,
    ) -> DecodeResult<Self> {
        let types = magnetite_data::registries::DATA_COMPONENT_TYPE.len();
        let added = read_len(r, types)?;
        let removed = read_len(r, types - added)?;
        let patch = Self {
            added: nested(|| read_many(r, added, component))?,
            removed: read_many(r, removed, read_varint)?,
        };
        let kinds = || {
            let added = patch.added.iter().map(|c| c.kind);
            added.chain(patch.removed.iter().copied())
        };
        if kinds()
            .enumerate()
            .any(|(i, kind)| kinds().take(i).any(|k| k == kind))
        {
            return Err(DecodeError::Invalid("component type twice"));
        }
        Ok(patch)
    }
}

impl Encode for ComponentPatch {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.added.len() as i32);
        write_varint(w, self.removed.len() as i32);
        self.added.iter().for_each(|c| c.encode(w));
        self.removed.iter().for_each(|&id| write_varint(w, id));
    }
}

impl Decode for ComponentPatch {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Self::read(r, TypedComponent::decode)
    }
}

/// A value of one data component.
#[derive(Debug, Clone, PartialEq)]
pub enum ComponentValue {
    /// No payload.
    Unit,
    /// Boolean.
    Bool(bool),
    /// VarInt, also used for enums and registry ids.
    VarInt(i32),
    /// Four byte int.
    Int(i32),
    Float(f32),
    /// Text component.
    Text(Component),
    /// Identifier string.
    Ident(String),
    /// Network NBT.
    Nbt(Tag),
    /// Lore lines.
    Lore(Vec<Component>),
    /// Enchantments with levels.
    Enchantments(Vec<EnchantmentLevel>),
    /// Adventure mode block predicates.
    AdventurePredicate(Vec<BlockPredicate>),
    AttributeModifiers(Vec<AttributeEntry>),
    CustomModelData(CustomModelData),
    TooltipDisplay(TooltipDisplay),
    Food(FoodProperties),
    Consumable(Consumable),
    /// One item template.
    ItemTemplate(ItemStackTemplate),
    UseCooldown(UseCooldown),
    /// Registry id set.
    HolderSet(HolderIdSet),
    Tool(Tool),
    Weapon(Weapon),
    AttackRange(AttackRange),
    Equippable(Equippable),
    /// Death protection effects.
    DeathProtection(Vec<ConsumeEffect>),
    BlocksAttacks(BlocksAttacks),
    PiercingWeapon(PiercingWeapon),
    KineticWeapon(KineticWeapon),
    /// Swing animation.
    Swing(SwingAnimation),
    UseEffects(UseEffects),
    /// List of item templates.
    TemplateList(Vec<ItemStackTemplate>),
    PotionContents(PotionContents),
    /// Suspicious stew effects.
    StewEffects(Vec<StewEffect>),
    /// Writable book pages.
    WritableBook(Vec<Filterable<String>>),
    WrittenBook(WrittenBookContent),
    /// Armor trim.
    Trim(Box<ArmorTrim>),
    /// Typed entity or block entity data.
    TypedData(TypedEntityData),
    Instrument(Holder<InstrumentDef>),
    TrimMaterial(Holder<TrimMaterialDef>),
    /// Jukebox song.
    Jukebox(Holder<JukeboxSongDef>),
    /// Lodestone tracker.
    Lodestone(LodestoneTracker),
    FireworkExplosion(FireworkExplosion),
    Fireworks(Fireworks),
    /// Resolvable profile.
    Profile(ResolvableProfile),
    /// Banner pattern layers.
    BannerLayers(Vec<BannerLayer>),
    PotDecorations(PotDecorations),
    /// Container contents.
    Container(Vec<Option<ItemStackTemplate>>),
    /// Block state properties.
    BlockState(Vec<(String, String)>),
    Bees(Vec<BeeOccupant>),
    /// Sound event.
    Sound(SoundEvent),
    ResolvableInt(ResolvableInt),
    /// Fuel properties.
    Fuel(FuelProperties),
    MobVisibility(MobVisibility),
    PaintingVariant(Holder<PaintingDef>),
    /// Sign text.
    Sign(Box<SignText>),
}

const UNIT: &[&str] = &["unbreakable", "creative_slot_lock", "glider", "waxed"];
const VARINT: &[&str] = &[
    "max_stack_size",
    "max_damage",
    "damage",
    "repair_cost",
    "additional_trade_cost",
    "villager_food",
    "enchantable",
    "ominous_bottle_amplifier",
    "map_id",
    "rarity",
    "map_post_processing",
    "dye",
    "base_color",
    "damage_type",
    "block_transformer",
    "villager/variant",
    "wolf/variant",
    "wolf/sound_variant",
    "wolf/collar",
    "fox/variant",
    "salmon/size",
    "parrot/variant",
    "tropical_fish/pattern",
    "tropical_fish/base_color",
    "tropical_fish/pattern_color",
    "mooshroom/variant",
    "rabbit/variant",
    "pig/variant",
    "pig/sound_variant",
    "cow/variant",
    "cow/sound_variant",
    "chicken/variant",
    "chicken/sound_variant",
    "zombie_nautilus/variant",
    "frog/variant",
    "horse/variant",
    "llama/variant",
    "axolotl/variant",
    "cat/variant",
    "cat/sound_variant",
    "cat/collar",
    "sheep/color",
    "shulker/color",
    "provides_pottery_pattern",
    "cushion/color",
];
const NBT: &[&str] = &[
    "custom_data",
    "intangible_projectile",
    "map_decorations",
    "debug_stick_state",
    "recipes",
    "lock",
    "container_loot",
    "bucket_entity_data",
    "dispense_behavior",
];

impl Encode for ComponentValue {
    fn encode(&self, w: &mut Vec<u8>) {
        use ComponentValue as V;
        match self {
            V::Unit => {}
            V::Bool(v) => v.encode(w),
            V::VarInt(v) => write_varint(w, *v),
            V::Int(v) => v.encode(w),
            V::Float(v) => v.encode(w),
            V::Text(v) => v.encode(w),
            V::Ident(v) => v.encode(w),
            V::Nbt(v) => v.encode(w),
            V::Lore(v) => v.encode(w),
            V::Enchantments(v) => v.encode(w),
            V::AdventurePredicate(v) => v.encode(w),
            V::AttributeModifiers(v) => v.encode(w),
            V::CustomModelData(v) => v.encode(w),
            V::TooltipDisplay(v) => v.encode(w),
            V::Food(v) => v.encode(w),
            V::Consumable(v) => v.encode(w),
            V::ItemTemplate(v) => v.encode(w),
            V::UseCooldown(v) => v.encode(w),
            V::HolderSet(v) => v.encode(w),
            V::Tool(v) => v.encode(w),
            V::Weapon(v) => v.encode(w),
            V::AttackRange(v) => v.encode(w),
            V::Equippable(v) => v.encode(w),
            V::DeathProtection(v) => v.encode(w),
            V::BlocksAttacks(v) => v.encode(w),
            V::PiercingWeapon(v) => v.encode(w),
            V::KineticWeapon(v) => v.encode(w),
            V::Swing(v) => v.encode(w),
            V::UseEffects(v) => v.encode(w),
            V::TemplateList(v) => v.encode(w),
            V::PotionContents(v) => v.encode(w),
            V::StewEffects(v) => v.encode(w),
            V::WritableBook(v) => v.encode(w),
            V::WrittenBook(v) => v.encode(w),
            V::Trim(v) => v.encode(w),
            V::TypedData(v) => v.encode(w),
            V::Instrument(v) => v.encode(w),
            V::TrimMaterial(v) => v.encode(w),
            V::Jukebox(v) => v.encode(w),
            V::Lodestone(v) => v.encode(w),
            V::FireworkExplosion(v) => v.encode(w),
            V::Fireworks(v) => v.encode(w),
            V::Profile(v) => v.encode(w),
            V::BannerLayers(v) => v.encode(w),
            V::PotDecorations(v) => v.encode(w),
            V::Container(v) => v.encode(w),
            V::BlockState(v) => v.encode(w),
            V::Bees(v) => v.encode(w),
            V::Sound(v) => v.encode(w),
            V::ResolvableInt(v) => v.encode(w),
            V::Fuel(v) => v.encode(w),
            V::MobVisibility(v) => v.encode(w),
            V::PaintingVariant(v) => v.encode(w),
            V::Sign(v) => v.encode(w),
        }
    }
}

impl ComponentValue {
    /// True when a component of this name has a known wire shape.
    pub fn knows(name: &str) -> bool {
        let n = name.strip_prefix("minecraft:").unwrap_or(name);
        UNIT.contains(&n)
            || VARINT.contains(&n)
            || NBT.contains(&n)
            || matches!(
                n,
                "dyed_color"
                    | "minimum_attack_charge"
                    | "potion_duration_scale"
                    | "enchantment_glint_override"
                    | "custom_name"
                    | "item_name"
                    | "item_model"
                    | "tooltip_style"
                    | "note_block_sound"
                    | "lore"
                    | "enchantments"
                    | "stored_enchantments"
                    | "can_place_on"
                    | "can_break"
                    | "attribute_modifiers"
                    | "custom_model_data"
                    | "tooltip_display"
                    | "food"
                    | "consumable"
                    | "use_remainder"
                    | "sulfur_cube_content"
                    | "use_cooldown"
                    | "damage_resistant"
                    | "repairable"
                    | "provides_banner_patterns"
                    | "tool"
                    | "weapon"
                    | "attack_range"
                    | "equippable"
                    | "death_protection"
                    | "blocks_attacks"
                    | "piercing_weapon"
                    | "kinetic_weapon"
                    | "attack_animation"
                    | "interact_animation"
                    | "use_effects"
                    | "charged_projectiles"
                    | "bundle_contents"
                    | "potion_contents"
                    | "suspicious_stew_effects"
                    | "writable_book_content"
                    | "written_book_content"
                    | "trim"
                    | "entity_data"
                    | "block_entity_data"
                    | "instrument"
                    | "provides_trim_material"
                    | "jukebox_playable"
                    | "lodestone_tracker"
                    | "firework_explosion"
                    | "fireworks"
                    | "profile"
                    | "banner_patterns"
                    | "pot_decorations"
                    | "container"
                    | "block_state"
                    | "bees"
                    | "break_sound"
                    | "compostable"
                    | "cooking_fuel"
                    | "brewing_fuel"
                    | "mob_visibility"
                    | "painting/variant"
                    | "sign_text_front"
                    | "sign_text_back"
            )
    }

    /// Decodes the value of the component type with this registry id.
    pub fn decode_for(kind: i32, r: &mut &[u8]) -> DecodeResult<Self> {
        use ComponentValue as V;
        let name = u32::try_from(kind)
            .ok()
            .and_then(|k| magnetite_data::registries::DATA_COMPONENT_TYPE.name(k))
            .ok_or(DecodeError::Invalid("unknown data component type"))?;
        let n = name.strip_prefix("minecraft:").unwrap_or(name);
        if UNIT.contains(&n) {
            return Ok(V::Unit);
        }
        if VARINT.contains(&n) {
            return Ok(V::VarInt(read_varint(r)?));
        }
        if NBT.contains(&n) {
            return Ok(V::Nbt(Tag::decode(r)?));
        }
        Ok(match n {
            "dyed_color" => V::Int(i32::decode(r)?),
            "minimum_attack_charge" | "potion_duration_scale" => V::Float(f32::decode(r)?),
            "enchantment_glint_override" => V::Bool(bool::decode(r)?),
            "custom_name" | "item_name" => V::Text(Component::decode(r)?),
            "item_model" | "tooltip_style" | "note_block_sound" => V::Ident(String::decode(r)?),
            "lore" => V::Lore(read_list(r, most_from_client(256))?),
            "enchantments" | "stored_enchantments" => V::Enchantments(Decode::decode(r)?),
            "can_place_on" | "can_break" => V::AdventurePredicate(Decode::decode(r)?),
            "attribute_modifiers" => V::AttributeModifiers(Decode::decode(r)?),
            "custom_model_data" => V::CustomModelData(Decode::decode(r)?),
            "tooltip_display" => V::TooltipDisplay(Decode::decode(r)?),
            "food" => V::Food(Decode::decode(r)?),
            "consumable" => V::Consumable(Decode::decode(r)?),
            "use_remainder" | "sulfur_cube_content" => V::ItemTemplate(Decode::decode(r)?),
            "use_cooldown" => V::UseCooldown(Decode::decode(r)?),
            "damage_resistant" | "repairable" | "provides_banner_patterns" => {
                V::HolderSet(Decode::decode(r)?)
            }
            "tool" => V::Tool(Decode::decode(r)?),
            "weapon" => V::Weapon(Decode::decode(r)?),
            "attack_range" => V::AttackRange(Decode::decode(r)?),
            "equippable" => V::Equippable(Decode::decode(r)?),
            "death_protection" => V::DeathProtection(Decode::decode(r)?),
            "blocks_attacks" => V::BlocksAttacks(Decode::decode(r)?),
            "piercing_weapon" => V::PiercingWeapon(Decode::decode(r)?),
            "kinetic_weapon" => V::KineticWeapon(Decode::decode(r)?),
            "attack_animation" | "interact_animation" => V::Swing(Decode::decode(r)?),
            "use_effects" => V::UseEffects(Decode::decode(r)?),
            "charged_projectiles" => V::TemplateList(read_list(r, most_from_client(1024))?),
            "bundle_contents" => V::TemplateList(Decode::decode(r)?),
            "potion_contents" => V::PotionContents(Decode::decode(r)?),
            "suspicious_stew_effects" => V::StewEffects(Decode::decode(r)?),
            "writable_book_content" => V::WritableBook(read_list(r, most_from_client(100))?),
            "written_book_content" => V::WrittenBook(Decode::decode(r)?),
            "trim" => V::Trim(Box::new(Decode::decode(r)?)),
            "entity_data" | "block_entity_data" => V::TypedData(Decode::decode(r)?),
            "instrument" => V::Instrument(Decode::decode(r)?),
            "provides_trim_material" => V::TrimMaterial(Decode::decode(r)?),
            "jukebox_playable" => V::Jukebox(Decode::decode(r)?),
            "lodestone_tracker" => V::Lodestone(Decode::decode(r)?),
            "firework_explosion" => V::FireworkExplosion(Decode::decode(r)?),
            "fireworks" => V::Fireworks(Decode::decode(r)?),
            "profile" => V::Profile(Decode::decode(r)?),
            "banner_patterns" => V::BannerLayers(Decode::decode(r)?),
            "pot_decorations" => V::PotDecorations(Decode::decode(r)?),
            "container" => V::Container(read_list(r, most_from_client(256))?),
            "block_state" => V::BlockState(Decode::decode(r)?),
            "bees" => V::Bees(Decode::decode(r)?),
            "break_sound" => V::Sound(Decode::decode(r)?),
            "compostable" => V::ResolvableInt(Decode::decode(r)?),
            "cooking_fuel" | "brewing_fuel" => V::Fuel(Decode::decode(r)?),
            "mob_visibility" => V::MobVisibility(Decode::decode(r)?),
            "painting/variant" => V::PaintingVariant(Decode::decode(r)?),
            "sign_text_front" | "sign_text_back" => V::Sign(Box::new(Decode::decode(r)?)),
            _ => return Err(DecodeError::Invalid("data component without a known shape")),
        })
    }
}

/// A set of registry entries by tag or by id.
#[derive(Debug, Clone, PartialEq)]
pub enum HolderIdSet {
    /// Tag name.
    Tag(String),
    /// Entry ids.
    Ids(Vec<i32>),
}

impl Encode for HolderIdSet {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Tag(t) => {
                write_varint(w, 0);
                t.encode(w);
            }
            Self::Ids(ids) => {
                write_varint(w, ids.len() as i32 + 1);
                ids.iter().for_each(|&i| write_varint(w, i));
            }
        }
    }
}

impl Decode for HolderIdSet {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        match read_varint(r)? {
            0 => Ok(Self::Tag(String::decode(r)?)),
            n if n > 0 => {
                let n = (n - 1) as usize;
                // No registry with sets has more entries than the items.
                let most = most_from_client(magnetite_data::registries::ITEM.len());
                if n > r.len().min(most) {
                    return Err(DecodeError::BadLength(n as i64));
                }
                Ok(Self::Ids(read_many(r, n, read_varint)?))
            }
            n => Err(DecodeError::BadLength(n as i64)),
        }
    }
}

/// Either of two values.
fn put_either(w: &mut Vec<u8>, left: bool) {
    w.push(left as u8);
}

/// An enchantment id with its level.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct EnchantmentLevel {
    /// Enchantment registry id.
    #[mc(varint)]
    pub enchantment: i32,
    #[mc(varint)]
    pub level: i32,
}

/// Matches blocks for adventure mode.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BlockPredicate {
    pub blocks: Option<HolderIdSet>,
    /// State properties.
    pub properties: Option<Vec<PropertyMatcher>>,
    /// Block entity data.
    pub nbt: Option<Tag>,
    /// Item component matchers.
    pub components: ComponentMatchers,
}

/// Matches one block state property.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PropertyMatcher {
    /// Property name.
    pub name: String,
    /// Value matcher.
    pub value: ValueMatcher,
}

/// Exact or ranged property value.
#[derive(Debug, Clone, PartialEq)]
pub enum ValueMatcher {
    /// Exact value.
    Exact(String),
    /// Value range.
    Ranged {
        /// Lowest value.
        min: Option<String>,
        /// Highest value.
        max: Option<String>,
    },
}

impl Encode for ValueMatcher {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Exact(v) => {
                put_either(w, true);
                v.encode(w);
            }
            Self::Ranged { min, max } => {
                put_either(w, false);
                min.encode(w);
                max.encode(w);
            }
        }
    }
}

impl Decode for ValueMatcher {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        if bool::decode(r)? {
            Ok(Self::Exact(String::decode(r)?))
        } else {
            Ok(Self::Ranged {
                min: Decode::decode(r)?,
                max: Decode::decode(r)?,
            })
        }
    }
}

/// Exact and partial component matchers.
#[derive(Debug, Clone, PartialEq, Default, Encode, Decode)]
pub struct ComponentMatchers {
    /// Components that must match exactly.
    pub exact: Vec<TypedComponent>,
    /// Predicates on components.
    #[mc(list = 64)]
    pub partial: Vec<PartialPredicate>,
}

/// One component predicate written as a type and network NBT.
#[derive(Debug, Clone, PartialEq)]
pub struct PartialPredicate {
    /// True for a predicate type.
    pub is_predicate_type: bool,
    /// Registry id of the type.
    pub kind: i32,
    /// Predicate value.
    pub value: Tag,
}

impl Encode for PartialPredicate {
    fn encode(&self, w: &mut Vec<u8>) {
        put_either(w, self.is_predicate_type);
        write_varint(w, self.kind);
        self.value.encode(w);
    }
}

impl Decode for PartialPredicate {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            is_predicate_type: bool::decode(r)?,
            kind: read_varint(r)?,
            value: Tag::decode(r)?,
        })
    }
}

/// One attribute modifier entry.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AttributeEntry {
    /// Attribute registry id.
    #[mc(varint)]
    pub attribute: i32,
    /// Modifier id.
    pub id: String,
    pub amount: f64,
    /// Operation id.
    #[mc(varint)]
    pub operation: i32,
    /// Equipment slot group id.
    #[mc(varint)]
    pub slot: i32,
    /// Tooltip display.
    pub display: AttributeDisplay,
}

/// How an attribute modifier shows in the tooltip.
#[derive(Debug, Clone, PartialEq)]
pub enum AttributeDisplay {
    /// Default text.
    Default,
    Hidden,
    /// Replaced text.
    Override(Component),
}

impl Encode for AttributeDisplay {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Default => write_varint(w, 0),
            Self::Hidden => write_varint(w, 1),
            Self::Override(c) => {
                write_varint(w, 2);
                c.encode(w);
            }
        }
    }
}

impl Decode for AttributeDisplay {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(match read_varint(r)? {
            1 => Self::Hidden,
            2 => Self::Override(Component::decode(r)?),
            _ => Self::Default,
        })
    }
}

/// Custom model data lists.
#[derive(Debug, Clone, PartialEq, Default, Encode, Decode)]
pub struct CustomModelData {
    pub floats: Vec<f32>,
    pub flags: Vec<bool>,
    pub strings: Vec<String>,
    pub colors: Vec<i32>,
}

/// Tooltip display options.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TooltipDisplay {
    /// Wrap long tooltip lines.
    pub split_lines: bool,
    /// Hide the whole tooltip.
    pub hide_tooltip: bool,
    /// Component type ids to hide.
    pub hidden: Vec<VarInt>,
}

impl Default for TooltipDisplay {
    fn default() -> Self {
        Self {
            split_lines: true,
            hide_tooltip: false,
            hidden: Vec::new(),
        }
    }
}

/// Food values.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct FoodProperties {
    #[mc(varint)]
    pub nutrition: i32,
    pub saturation: f32,
    /// Can eat when full.
    pub can_always_eat: bool,
}

/// Consumable item settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Consumable {
    /// Seconds to consume.
    pub consume_seconds: f32,
    /// Use animation id.
    #[mc(varint)]
    pub animation: i32,
    /// Sound while consuming.
    pub sound: Option<SoundEvent>,
    /// Show consume particles.
    pub has_consume_particles: bool,
    /// Effects on consume.
    pub effects: Vec<ConsumeEffect>,
}

/// Effect applied when an item is consumed.
#[derive(Debug, Clone, PartialEq)]
pub enum ConsumeEffect {
    /// Apply status effects.
    ApplyEffects {
        effects: Vec<StatusEffectInstance>,
        /// Chance.
        probability: f32,
    },
    /// Remove status effects.
    RemoveEffects(HolderIdSet),
    /// Remove all status effects.
    ClearAllEffects,
    TeleportRandomly {
        diameter: f32,
        directional_particles: bool,
    },
    /// Play a sound.
    PlaySound(SoundEvent),
}

impl Encode for ConsumeEffect {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::ApplyEffects {
                effects,
                probability,
            } => {
                write_varint(w, 0);
                effects.encode(w);
                probability.encode(w);
            }
            Self::RemoveEffects(s) => {
                write_varint(w, 1);
                s.encode(w);
            }
            Self::ClearAllEffects => write_varint(w, 2),
            Self::TeleportRandomly {
                diameter,
                directional_particles,
            } => {
                write_varint(w, 3);
                diameter.encode(w);
                directional_particles.encode(w);
            }
            Self::PlaySound(s) => {
                write_varint(w, 4);
                s.encode(w);
            }
        }
    }
}

impl Decode for ConsumeEffect {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(match read_varint(r)? {
            0 => Self::ApplyEffects {
                effects: Decode::decode(r)?,
                probability: f32::decode(r)?,
            },
            1 => Self::RemoveEffects(Decode::decode(r)?),
            2 => Self::ClearAllEffects,
            3 => Self::TeleportRandomly {
                diameter: f32::decode(r)?,
                directional_particles: bool::decode(r)?,
            },
            4 => Self::PlaySound(Decode::decode(r)?),
            _ => return Err(DecodeError::Invalid("consume effect type")),
        })
    }
}

/// A status effect with its details.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct StatusEffectInstance {
    /// Mob effect registry id.
    #[mc(varint)]
    pub effect: i32,
    pub details: EffectDetails,
}

/// Amplifier, duration and flags of an effect.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectDetails {
    pub amplifier: i32,
    /// Duration in ticks.
    pub duration: i32,
    pub ambient: bool,
    pub show_particles: bool,
    pub show_icon: bool,
    /// Effect hidden below this one.
    pub hidden: Option<Box<EffectDetails>>,
}

impl Encode for EffectDetails {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.amplifier);
        write_varint(w, self.duration);
        self.ambient.encode(w);
        self.show_particles.encode(w);
        self.show_icon.encode(w);
        match &self.hidden {
            Some(h) => {
                w.push(1);
                h.encode(w);
            }
            None => w.push(0),
        }
    }
}

impl Decode for EffectDetails {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            amplifier: read_varint(r)?,
            duration: read_varint(r)?,
            ambient: bool::decode(r)?,
            show_particles: bool::decode(r)?,
            show_icon: bool::decode(r)?,
            hidden: if bool::decode(r)? {
                Some(Box::new(nested(|| Self::decode(r))?))
            } else {
                None
            },
        })
    }
}

/// An item id, count and component changes.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ItemStackTemplate {
    /// Item registry id.
    #[mc(varint)]
    pub item: i32,
    #[mc(varint)]
    pub count: i32,
    /// Component changes.
    pub components: ComponentPatch,
}

impl ItemStackTemplate {
    /// A template without component changes.
    pub fn new(item: i32, count: i32) -> Self {
        Self {
            item,
            count,
            components: ComponentPatch::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UseCooldown {
    pub seconds: f32,
    /// Cooldown group id.
    pub group: Option<String>,
}

/// Tool settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Tool {
    pub rules: Vec<ToolRule>,
    pub default_mining_speed: f32,
    #[mc(varint)]
    pub damage_per_block: i32,
    pub can_destroy_blocks_in_creative: bool,
}

/// One tool rule.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ToolRule {
    pub blocks: HolderIdSet,
    pub speed: Option<f32>,
    pub correct_for_drops: Option<bool>,
}

/// Weapon settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Weapon {
    #[mc(varint)]
    pub item_damage_per_attack: i32,
    /// Seconds blocking is disabled.
    pub disable_blocking_for_seconds: f32,
}

/// Attack range settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AttackRange {
    /// Minimum reach.
    pub min_reach: f32,
    /// Maximum reach.
    pub max_reach: f32,
    /// Minimum creative reach.
    pub min_creative_reach: f32,
    /// Maximum creative reach.
    pub max_creative_reach: f32,
    pub hitbox_margin: f32,
    pub mob_factor: f32,
}

/// Equippable settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Equippable {
    /// Equipment slot id.
    #[mc(varint)]
    pub slot: i32,
    /// Sound when equipped.
    pub equip_sound: Option<SoundEvent>,
    /// Equipment asset id.
    pub asset_id: Option<String>,
    pub camera_overlay: Option<String>,
    pub allowed_entities: Option<HolderIdSet>,
    pub dispensable: bool,
    pub swappable: bool,
    pub damage_on_hurt: bool,
    pub equip_on_interact: bool,
    pub can_be_sheared: bool,
    /// Sound when sheared off.
    pub shearing_sound: Option<SoundEvent>,
}

/// Blocks attacks settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BlocksAttacks {
    /// Block delay in seconds.
    pub block_delay_seconds: f32,
    pub disable_cooldown_scale: f32,
    pub damage_reductions: Vec<DamageReduction>,
    /// Item damage function.
    pub item_damage: ItemDamageFunction,
    /// Damage types that bypass blocking.
    pub bypassed_by: Option<HolderIdSet>,
    pub block_sound: Option<SoundEvent>,
    pub disable_sound: Option<SoundEvent>,
}

/// One damage reduction.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DamageReduction {
    pub horizontal_blocking_angle: f32,
    pub damage_types: Option<HolderIdSet>,
    pub base: f32,
    pub factor: f32,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ItemDamageFunction {
    pub threshold: f32,
    pub base: f32,
    pub factor: f32,
}

/// Piercing weapon settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PiercingWeapon {
    pub deals_knockback: bool,
    pub dismounts: bool,
    pub sound: Option<SoundEvent>,
    pub hit_sound: Option<SoundEvent>,
}

/// Kinetic weapon settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct KineticWeapon {
    #[mc(varint)]
    pub contact_cooldown_ticks: i32,
    #[mc(varint)]
    pub delay_ticks: i32,
    pub dismount_conditions: Option<KineticCondition>,
    pub knockback_conditions: Option<KineticCondition>,
    pub damage_conditions: Option<KineticCondition>,
    pub forward_movement: f32,
    pub damage_multiplier: f32,
    pub sound: Option<SoundEvent>,
    pub hit_sound: Option<SoundEvent>,
}

/// Condition of a kinetic weapon effect.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct KineticCondition {
    /// Maximum duration ticks.
    #[mc(varint)]
    pub max_duration_ticks: i32,
    /// Minimum speed.
    pub min_speed: f32,
    /// Minimum relative speed.
    pub min_relative_speed: f32,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SwingAnimation {
    /// Animation type id.
    #[mc(varint)]
    pub kind: i32,
    /// Duration in ticks.
    #[mc(varint)]
    pub duration: i32,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UseEffects {
    pub can_sprint: bool,
    pub interact_vibrations: bool,
    pub speed_multiplier: f32,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PotionContents {
    /// Potion registry id.
    pub potion: Option<VarInt>,
    pub custom_color: Option<i32>,
    pub custom_effects: Vec<StatusEffectInstance>,
    pub custom_name: Option<String>,
}

/// One suspicious stew effect.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct StewEffect {
    /// Mob effect registry id.
    #[mc(varint)]
    pub effect: i32,
    #[mc(varint)]
    pub duration: i32,
}

/// A value with an optional filtered form.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Filterable<T: Encode + Decode> {
    /// Raw value.
    pub raw: T,
    /// Filtered value.
    pub filtered: Option<T>,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct WrittenBookContent {
    pub title: Filterable<String>,
    pub author: String,
    #[mc(varint)]
    pub generation: i32,
    pub pages: Vec<Filterable<Component>>,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ArmorTrim {
    pub material: Holder<TrimMaterialDef>,
    pub pattern: Holder<TrimPatternDef>,
}

/// Inline trim material.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TrimMaterialDef {
    /// Palette id.
    pub palette: String,
    pub description: Component,
}

/// Inline trim pattern.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TrimPatternDef {
    /// Asset id.
    pub asset: String,
    pub description: Component,
    pub decal: bool,
}

/// Type id and network NBT.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedEntityData {
    /// Entity or block entity type registry id.
    pub kind: i32,
    /// Data.
    pub tag: Tag,
}

impl Encode for TypedEntityData {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.kind);
        self.tag.encode(w);
    }
}

impl Decode for TypedEntityData {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            kind: read_varint(r)?,
            tag: Tag::decode(r)?,
        })
    }
}

/// Inline instrument.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct InstrumentDef {
    pub sound: SoundEvent,
    pub use_duration: f32,
    pub range: f32,
    #[mc(varint)]
    pub durability_damage: i32,
    pub description: Component,
}

/// Inline jukebox song.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct JukeboxSongDef {
    pub sound: SoundEvent,
    pub description: Component,
    pub length_in_seconds: f32,
    #[mc(varint)]
    pub comparator_output: i32,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LodestoneTracker {
    pub target: Option<GlobalPos>,
    pub tracked: bool,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct FireworkExplosion {
    /// Shape id.
    #[mc(varint)]
    pub shape: i32,
    pub colors: Vec<i32>,
    pub fade_colors: Vec<i32>,
    pub has_trail: bool,
    pub has_twinkle: bool,
}

#[derive(Debug, Clone, PartialEq, Encode)]
pub struct Fireworks {
    #[mc(varint)]
    pub flight_duration: i32,
    pub explosions: Vec<FireworkExplosion>,
}

impl Decode for Fireworks {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            flight_duration: read_varint(r)?,
            explosions: read_list(r, most_from_client(256))?,
        })
    }
}

/// A profile that may still need resolving.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ResolvableProfile {
    /// Profile data.
    pub profile: ProfileData,
    /// Skin overrides.
    pub skin: SkinPatch,
}

/// A full or partial profile.
#[derive(Debug, Clone, PartialEq)]
pub enum ProfileData {
    /// Full profile.
    Full(GameProfile),
    /// Partial profile.
    Partial(PartialProfile),
}

impl Encode for ProfileData {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Full(p) => {
                put_either(w, true);
                p.encode(w);
            }
            Self::Partial(p) => {
                put_either(w, false);
                p.encode(w);
            }
        }
    }
}

impl Decode for ProfileData {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        if bool::decode(r)? {
            Ok(Self::Full(GameProfile::decode(r)?))
        } else {
            Ok(Self::Partial(PartialProfile::decode(r)?))
        }
    }
}

/// Name, id and properties.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PartialProfile {
    pub name: Option<String>,
    pub id: Option<Uuid>,
    pub properties: Vec<Property>,
}

/// Skin texture overrides.
#[derive(Debug, Clone, PartialEq, Default, Encode, Decode)]
pub struct SkinPatch {
    /// Body texture.
    pub body: Option<String>,
    /// Cape texture.
    pub cape: Option<String>,
    /// Elytra texture.
    pub elytra: Option<String>,
    /// Slim model.
    pub slim: Option<bool>,
}

/// Inline banner pattern.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BannerPatternDef {
    /// Asset id.
    pub asset: String,
    pub translation_key: String,
}

/// One banner layer.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BannerLayer {
    pub pattern: Holder<BannerPatternDef>,
    /// Dye color id.
    #[mc(varint)]
    pub color: i32,
}

/// Decorated pot sides.
#[derive(Debug, Clone, PartialEq, Default, Encode, Decode)]
pub struct PotDecorations {
    pub back: Option<ItemStackTemplate>,
    pub left: Option<ItemStackTemplate>,
    pub right: Option<ItemStackTemplate>,
    pub front: Option<ItemStackTemplate>,
}

/// A bee in a hive.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BeeOccupant {
    /// Entity data.
    pub entity: TypedEntityData,
    #[mc(varint)]
    pub ticks_in_hive: i32,
    /// Minimum ticks in hive.
    #[mc(varint)]
    pub min_ticks_in_hive: i32,
}

/// An int constant or a context reference.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvableInt {
    Constant(i32),
    /// Context reference key.
    Reference(String),
}

impl Encode for ResolvableInt {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Constant(v) => {
                put_either(w, true);
                v.encode(w);
            }
            Self::Reference(k) => {
                put_either(w, false);
                k.encode(w);
            }
        }
    }
}

impl Decode for ResolvableInt {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        if bool::decode(r)? {
            Ok(Self::Constant(i32::decode(r)?))
        } else {
            Ok(Self::Reference(String::decode(r)?))
        }
    }
}

/// A float constant or a context reference.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvableFloat {
    Constant(f32),
    /// Context reference key.
    Reference(String),
}

impl Encode for ResolvableFloat {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Constant(v) => {
                put_either(w, true);
                v.encode(w);
            }
            Self::Reference(k) => {
                put_either(w, false);
                k.encode(w);
            }
        }
    }
}

impl Decode for ResolvableFloat {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        if bool::decode(r)? {
            Ok(Self::Constant(f32::decode(r)?))
        } else {
            Ok(Self::Reference(String::decode(r)?))
        }
    }
}

/// Fuel amount and speed for cooking or brewing.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct FuelProperties {
    /// Burn time or uses.
    pub amount: ResolvableInt,
    pub speed_multiplier: ResolvableFloat,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MobVisibility {
    pub entity_types: HolderIdSet,
    pub visibility: f32,
}

/// Inline painting variant.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PaintingDef {
    #[mc(varint)]
    pub width: i32,
    #[mc(varint)]
    pub height: i32,
    /// Asset id.
    pub asset: String,
    pub title: Option<Component>,
    pub author: Option<Component>,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SignText {
    /// Four lines.
    pub messages: SignLines,
    /// Four filtered lines.
    pub filtered: Option<SignLines>,
    /// Dye color id.
    #[mc(varint)]
    pub color: i32,
    /// Glowing text.
    pub glowing: bool,
}

/// Exactly four lines of text without a length prefix.
#[derive(Debug, Clone, PartialEq)]
pub struct SignLines(pub [Component; 4]);

impl Encode for SignLines {
    fn encode(&self, w: &mut Vec<u8>) {
        self.0.iter().for_each(|c| c.encode(w));
    }
}

impl Decode for SignLines {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self([
            Component::decode(r)?,
            Component::decode(r)?,
            Component::decode(r)?,
            Component::decode(r)?,
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_client;

    fn kind(name: &str) -> i32 {
        let reg = &magnetite_data::registries::DATA_COMPONENT_TYPE;
        reg.id(name).expect("a component") as i32
    }

    // Items that hold one item each.
    fn boxes(levels: usize) -> Vec<u8> {
        let mut w = Vec::new();
        for _ in 0..levels {
            for v in [1, 1, 1, 0, kind("use_remainder")] {
                write_varint(&mut w, v);
            }
        }
        [1, 1, 0, 0].iter().for_each(|&v| write_varint(&mut w, v));
        w
    }

    #[test]
    fn items_in_items_end_somewhere() {
        assert!(ItemStackTemplate::decode(&mut boxes(20).as_slice()).is_ok());
        assert!(ItemStackTemplate::decode(&mut boxes(500_000).as_slice()).is_err());
        // The count starts again for the next value.
        assert!(ItemStackTemplate::decode(&mut boxes(20).as_slice()).is_ok());
    }

    #[test]
    fn a_component_type_comes_once_in_a_patch() {
        let types = magnetite_data::registries::DATA_COMPONENT_TYPE.len() as i32;
        let (glider, unit) = (kind("glider"), kind("unbreakable"));
        let read = |numbers: &[i32], delimited: bool| {
            let mut w = Vec::new();
            numbers.iter().for_each(|&v| write_varint(&mut w, v));
            let r = &mut w.as_slice();
            if delimited {
                ComponentPatch::decode_delimited(r)
            } else {
                ComponentPatch::decode(r)
            }
        };
        let good = read(&[2, 1, glider, unit, 5], false).unwrap();
        assert_eq!((good.added.len(), good.removed), (2, vec![5]));
        assert!(read(&[2, 0, glider, 0, unit, 0], true).is_ok());
        assert!(read(&[2, 0, glider, glider], false).is_err());
        assert!(read(&[2, 0, glider, 0, glider, 0], true).is_err());
        assert!(read(&[1, 1, glider, glider], false).is_err());
        assert!(read(&[0, 2, 5, 5], false).is_err());
        let all: Vec<i32> = [0, types].into_iter().chain(0..types).collect();
        assert_eq!(read(&all, false).unwrap().removed.len(), types as usize);
        for counts in [[types, 1], [0, types + 1], [i32::MAX, 0], [-1, 0]] {
            assert!(matches!(
                read(&counts, false),
                Err(DecodeError::BadLength(_))
            ));
        }
    }

    #[test]
    fn lists_in_items_from_clients_have_a_bound() {
        let floats = |n: usize| {
            let mut stack = crate::types::ItemStack::new(1, 1);
            let data = CustomModelData {
                floats: vec![1.0; n],
                ..Default::default()
            };
            let value = ComponentValue::CustomModelData(data);
            stack.components.added = vec![TypedComponent::named("custom_model_data", value)];
            stack
        };
        let sent = |stack: crate::types::ItemStack| {
            let mut w = Vec::new();
            crate::types::UntrustedItemStack(stack).encode(&mut w);
            crate::decode_exact::<crate::types::UntrustedItemStack>(&w)
        };
        assert!(sent(floats(4096)).is_ok());
        assert!(matches!(
            sent(floats(4097)),
            Err(DecodeError::TooMany(4097, 4096))
        ));
        // Items of the server and its plugins keep longer lists.
        let mut w = Vec::new();
        floats(5000).encode(&mut w);
        let back = crate::types::ItemStack::decode(&mut w.as_slice()).unwrap();
        assert_eq!(back, floats(5000));

        let entries = |name: &str, n: usize| {
            let mut w = Vec::new();
            write_varint(&mut w, n as i32);
            // An empty entry of each of these lists is all zero.
            w.resize(w.len() + n * 8, 0);
            if name == "fireworks" {
                w.insert(0, 0);
            }
            from_client(|| ComponentValue::decode_for(kind(name), &mut w.as_slice()))
        };
        for (name, most) in [
            ("writable_book_content", 100),
            ("container", 256),
            ("fireworks", 256),
            ("charged_projectiles", 1024),
        ] {
            assert!(entries(name, most).is_ok(), "{name}");
            let n = most + 1;
            assert!(
                matches!(entries(name, n), Err(DecodeError::TooMany(a, b)) if (a, b) == (n, most)),
                "{name}"
            );
        }
    }

    #[test]
    fn tags_in_items_from_clients_leave_levels_for_files() {
        use magnetite_nbt::{Compound, Tag};
        let item = |levels: usize| {
            let deep = (1..levels).fold(Tag::Compound(Compound::new()), |tag, _| {
                Tag::Compound(Compound::from_iter([("a".to_owned(), tag)]))
            });
            let mut stack = crate::types::ItemStack::new(1, 1);
            stack.components.added = vec![TypedComponent::named(
                "custom_data",
                ComponentValue::Nbt(deep),
            )];
            stack
        };
        let sent = |stack: crate::types::ItemStack| {
            let mut w = Vec::new();
            crate::types::UntrustedItemStack(stack).encode(&mut w);
            crate::decode_exact::<crate::types::UntrustedItemStack>(&w)
        };
        assert!(sent(item(256)).is_ok());
        assert!(sent(item(300)).is_err());
        let mut w = Vec::new();
        item(300).encode(&mut w);
        assert!(crate::types::ItemStack::decode(&mut w.as_slice()).is_ok());
    }

    #[test]
    fn a_full_box_of_long_books_fits_into_a_packet() {
        let mut book = ItemStackTemplate::new(1, 1);
        let page = Filterable {
            raw: Component::text("x".repeat(1024)).bold(true),
            filtered: None,
        };
        let content = WrittenBookContent {
            title: Filterable {
                raw: "title".into(),
                filtered: None,
            },
            author: "author".into(),
            generation: 0,
            pages: vec![page; 100],
            resolved: true,
        };
        book.components.added = vec![TypedComponent::named(
            "written_book_content",
            ComponentValue::WrittenBook(content),
        )];
        let mut full = crate::types::ItemStack::new(2, 1);
        full.components.added = vec![TypedComponent::named(
            "container",
            ComponentValue::Container(vec![Some(book); 27]),
        )];
        let sent = crate::types::UntrustedItemStack(full);
        let mut w = Vec::new();
        sent.encode(&mut w);
        assert!(w.len() > 2 << 20);
        let back: crate::types::UntrustedItemStack = crate::decode_exact(&w).unwrap();
        assert_eq!(back, sent);
    }

    #[test]
    fn hidden_effects_end_somewhere() {
        let chain = |n: usize| {
            let mut w = [0, 0, 0, 0, 0, 1].repeat(n);
            w.extend([0; 6]);
            EffectDetails::decode(&mut w.as_slice())
        };
        assert!(chain(10).is_ok());
        assert!(chain(500_000).is_err());
    }

    #[test]
    fn every_component_has_a_shape() {
        let reg = &magnetite_data::registries::DATA_COMPONENT_TYPE;
        assert_eq!(reg.len(), 123);
        for n in reg.names {
            assert!(ComponentValue::knows(n), "{n}");
        }
    }
}
