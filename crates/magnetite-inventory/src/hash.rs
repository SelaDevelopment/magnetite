// CRC32C component hashes like vanilla HashOps, for the hashed stacks of container clicks.

use magnetite_nbt::Tag;
use magnetite_protocol::types::{ComponentValue, HashedStack, ItemStack};

fn table() -> &'static [u32; 256] {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    (c >> 1) ^ 0x82F6_3B78
                } else {
                    c >> 1
                };
            }
            *e = c;
        }
        t
    })
}

/// Incremental CRC32C like a Guava hasher, numbers little endian.
#[derive(Default)]
struct Hasher(Vec<u8>);

impl Hasher {
    fn byte(mut self, b: u8) -> Self {
        self.0.push(b);
        self
    }

    fn bytes(mut self, b: &[u8]) -> Self {
        self.0.extend_from_slice(b);
        self
    }

    fn hash(self) -> u32 {
        let t = table();
        let mut c = !0u32;
        for b in self.0 {
            c = t[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
        }
        !c
    }
}

/// A value in the shape the codecs would encode it.
#[derive(Debug, Clone)]
pub enum Node {
    /// Boolean.
    Bool(bool),
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    /// String.
    Str(String),
    List(Vec<Node>),
    /// Map with string keys.
    Map(Vec<(String, Node)>),
    /// Byte array.
    Bytes(Vec<i8>),
    /// Int array.
    Ints(Vec<i32>),
    /// Long array.
    Longs(Vec<i64>),
}

fn string_hash(s: &str) -> u32 {
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut h = Hasher::default()
        .byte(12)
        .bytes(&(units.len() as i32).to_le_bytes());
    for u in units {
        h = h.bytes(&u.to_le_bytes());
    }
    h.hash()
}

/// Hash of a node, the same as HashOps.CRC32C_INSTANCE.
pub fn hash(n: &Node) -> u32 {
    match n {
        Node::Bool(b) => Hasher::default().byte(13).byte(u8::from(*b)).hash(),
        Node::Byte(v) => Hasher::default().byte(6).byte(*v as u8).hash(),
        Node::Short(v) => Hasher::default().byte(7).bytes(&v.to_le_bytes()).hash(),
        Node::Int(v) => Hasher::default().byte(8).bytes(&v.to_le_bytes()).hash(),
        Node::Long(v) => Hasher::default().byte(9).bytes(&v.to_le_bytes()).hash(),
        Node::Float(v) => Hasher::default()
            .byte(10)
            .bytes(&v.to_bits().to_le_bytes())
            .hash(),
        Node::Double(v) => Hasher::default()
            .byte(11)
            .bytes(&v.to_bits().to_le_bytes())
            .hash(),
        Node::Str(s) => string_hash(s),
        Node::List(items) => {
            let mut h = Hasher::default().byte(4);
            for i in items {
                h = h.bytes(&hash(i).to_le_bytes());
            }
            h.byte(5).hash()
        }
        Node::Map(entries) => {
            let mut pairs: Vec<(u32, u32)> = entries
                .iter()
                .map(|(k, v)| (string_hash(k), hash(v)))
                .collect();
            pairs.sort_unstable();
            let mut h = Hasher::default().byte(2);
            for (k, v) in pairs {
                h = h.bytes(&k.to_le_bytes()).bytes(&v.to_le_bytes());
            }
            h.byte(3).hash()
        }
        Node::Bytes(v) => {
            let b: Vec<u8> = v.iter().map(|x| *x as u8).collect();
            Hasher::default().byte(14).bytes(&b).byte(15).hash()
        }
        Node::Ints(v) => {
            let mut h = Hasher::default().byte(16);
            for x in v {
                h = h.bytes(&x.to_le_bytes());
            }
            h.byte(17).hash()
        }
        Node::Longs(v) => {
            let mut h = Hasher::default().byte(18);
            for x in v {
                h = h.bytes(&x.to_le_bytes());
            }
            h.byte(19).hash()
        }
    }
}

/// Node of an NBT tag.
pub fn from_tag(t: &Tag) -> Node {
    match t {
        Tag::Byte(v) => Node::Byte(*v),
        Tag::Short(v) => Node::Short(*v),
        Tag::Int(v) => Node::Int(*v),
        Tag::Long(v) => Node::Long(*v),
        Tag::Float(v) => Node::Float(*v),
        Tag::Double(v) => Node::Double(*v),
        Tag::String(s) => Node::Str(s.clone()),
        Tag::List(l) => Node::List(l.iter().map(from_tag).collect()),
        Tag::Compound(c) => Node::Map(c.iter().map(|(k, v)| (k.clone(), from_tag(v))).collect()),
        Tag::ByteArray(v) => Node::Bytes(v.clone()),
        Tag::IntArray(v) => Node::Ints(v.clone()),
        Tag::LongArray(v) => Node::Longs(v.clone()),
    }
}

fn enchant_name(id: i32) -> Option<String> {
    magnetite_data::network::registry("minecraft:enchantment")?
        .entries
        .get(usize::try_from(id).ok()?)
        .map(|e| e.id.clone())
}

/// Codec shaped node of a component, none for kinds without a mapping here.
pub fn component_node(name: &str, v: &ComponentValue) -> Option<Node> {
    Some(match (name, v) {
        (
            "damage" | "repair_cost" | "max_damage" | "max_stack_size" | "map_id",
            ComponentValue::VarInt(n),
        ) => Node::Int(*n),
        ("dyed_color", ComponentValue::Int(n)) => Node::Int(*n),
        ("unbreakable" | "glider" | "waxed" | "intangible_projectile", ComponentValue::Unit) => {
            Node::Map(Vec::new())
        }
        ("custom_name" | "item_name", ComponentValue::Text(t)) => from_tag(&t.to_nbt()),
        ("lore", ComponentValue::Lore(l)) => {
            Node::List(l.iter().map(|t| from_tag(&t.to_nbt())).collect())
        }
        ("custom_data", ComponentValue::Nbt(t)) => from_tag(t),
        ("item_model" | "tooltip_style", ComponentValue::Ident(s)) => Node::Str(s.clone()),
        ("enchantments" | "stored_enchantments", ComponentValue::Enchantments(l)) => Node::Map(
            l.iter()
                .map(|e| Some((enchant_name(e.enchantment)?, Node::Int(e.level))))
                .collect::<Option<Vec<_>>>()?,
        ),
        ("potion_contents", ComponentValue::PotionContents(p)) => {
            let mut m = Vec::new();
            if let Some(v) = p.potion {
                let n = magnetite_data::registries::POTION.name(v.0 as u32)?;
                m.push(("potion".to_owned(), Node::Str(n.to_owned())));
            }
            if let Some(c) = p.custom_color {
                m.push(("custom_color".to_owned(), Node::Int(c)));
            }
            if !p.custom_effects.is_empty() {
                let list = p
                    .custom_effects
                    .iter()
                    .map(crate::hash_components::effect_node)
                    .collect::<Option<Vec<_>>>()?;
                m.push(("custom_effects".to_owned(), Node::List(list)));
            }
            if let Some(n) = &p.custom_name {
                m.push(("custom_name".to_owned(), Node::Str(n.clone())));
            }
            Node::Map(m)
        }
        ("attribute_modifiers", ComponentValue::AttributeModifiers(list)) => Node::List(
            list.iter()
                .map(attribute_node)
                .collect::<Option<Vec<_>>>()?,
        ),
        ("firework_explosion", ComponentValue::FireworkExplosion(e)) => explosion_node(e),
        ("fireworks", ComponentValue::Fireworks(f)) => {
            let mut m = Vec::new();
            if f.flight_duration != 0 {
                m.push((
                    "flight_duration".to_owned(),
                    Node::Byte(f.flight_duration as i8),
                ));
            }
            if !f.explosions.is_empty() {
                m.push((
                    "explosions".to_owned(),
                    Node::List(f.explosions.iter().map(explosion_node).collect()),
                ));
            }
            Node::Map(m)
        }
        ("banner_patterns", ComponentValue::BannerLayers(l)) => Node::List(
            l.iter()
                .map(|b| {
                    let magnetite_protocol::types::Holder::Reference(id) = &b.pattern else {
                        return None;
                    };
                    let name = magnetite_data::network::registry("minecraft:banner_pattern")?
                        .entries
                        .get(usize::try_from(*id).ok()?)?
                        .id
                        .clone();
                    Some(Node::Map(vec![
                        ("pattern".to_owned(), Node::Str(name)),
                        (
                            "color".to_owned(),
                            Node::Str(crate::stack::DYES.get(b.color as usize)?.to_string()),
                        ),
                    ]))
                })
                .collect::<Option<Vec<_>>>()?,
        ),
        ("written_book_content", ComponentValue::WrittenBook(b)) => {
            let mut m = vec![
                (
                    "title".to_owned(),
                    filterable_node(
                        Node::Str(b.title.raw.clone()),
                        b.title.filtered.clone().map(Node::Str),
                    ),
                ),
                ("author".to_owned(), Node::Str(b.author.clone())),
            ];
            if b.generation != 0 {
                m.push(("generation".to_owned(), Node::Int(b.generation)));
            }
            if !b.pages.is_empty() {
                m.push((
                    "pages".to_owned(),
                    Node::List(
                        b.pages
                            .iter()
                            .map(|p| {
                                filterable_node(
                                    from_tag(&p.raw.to_nbt()),
                                    p.filtered.as_ref().map(|f| from_tag(&f.to_nbt())),
                                )
                            })
                            .collect(),
                    ),
                ));
            }
            if b.resolved {
                m.push(("resolved".to_owned(), Node::Bool(true)));
            }
            Node::Map(m)
        }
        ("writable_book_content", ComponentValue::WritableBook(pages)) => {
            let mut m = Vec::new();
            if !pages.is_empty() {
                let list = pages
                    .iter()
                    .map(|p| {
                        filterable_node(Node::Str(p.raw.clone()), p.filtered.clone().map(Node::Str))
                    })
                    .collect();
                m.push(("pages".to_owned(), Node::List(list)));
            }
            Node::Map(m)
        }
        ("enchantment_glint_override", ComponentValue::Bool(b)) => Node::Bool(*b),
        ("minimum_attack_charge" | "potion_duration_scale", ComponentValue::Float(f)) => {
            Node::Float(*f)
        }
        ("note_block_sound", ComponentValue::Ident(s)) => Node::Str(s.clone()),
        ("tooltip_display", ComponentValue::TooltipDisplay(t)) => {
            let mut m = Vec::new();
            if !t.split_lines {
                m.push(("split_lines".to_owned(), Node::Bool(false)));
            }
            if t.hide_tooltip {
                m.push(("hide_tooltip".to_owned(), Node::Bool(true)));
            }
            if !t.hidden.is_empty() {
                let names = t
                    .hidden
                    .iter()
                    .map(|k| {
                        magnetite_data::registries::DATA_COMPONENT_TYPE
                            .name(k.0 as u32)
                            .map(|n| Node::Str(n.to_owned()))
                    })
                    .collect::<Option<Vec<_>>>()?;
                m.push(("hidden_components".to_owned(), Node::List(names)));
            }
            Node::Map(m)
        }
        ("food", ComponentValue::Food(f)) => {
            let mut m = vec![
                ("nutrition".to_owned(), Node::Int(f.nutrition)),
                ("saturation".to_owned(), Node::Float(f.saturation)),
            ];
            if f.can_always_eat {
                m.push(("can_always_eat".to_owned(), Node::Bool(true)));
            }
            Node::Map(m)
        }
        ("use_cooldown", ComponentValue::UseCooldown(c)) => {
            let mut m = vec![("seconds".to_owned(), Node::Float(c.seconds))];
            if let Some(g) = &c.group {
                m.push(("cooldown_group".to_owned(), Node::Str(g.clone())));
            }
            Node::Map(m)
        }
        ("custom_model_data", ComponentValue::CustomModelData(c)) => {
            let mut m = Vec::new();
            if !c.floats.is_empty() {
                m.push((
                    "floats".to_owned(),
                    Node::List(c.floats.iter().map(|v| Node::Float(*v)).collect()),
                ));
            }
            if !c.flags.is_empty() {
                m.push((
                    "flags".to_owned(),
                    Node::List(c.flags.iter().map(|v| Node::Bool(*v)).collect()),
                ));
            }
            if !c.strings.is_empty() {
                m.push((
                    "strings".to_owned(),
                    Node::List(c.strings.iter().map(|v| Node::Str(v.clone())).collect()),
                ));
            }
            if !c.colors.is_empty() {
                m.push((
                    "colors".to_owned(),
                    Node::List(c.colors.iter().map(|v| Node::Int(*v)).collect()),
                ));
            }
            Node::Map(m)
        }
        ("suspicious_stew_effects", ComponentValue::StewEffects(list)) => Node::List(
            list.iter()
                .map(|e| {
                    let name = magnetite_data::registries::MOB_EFFECT.name(e.effect as u32)?;
                    let mut m = vec![("id".to_owned(), Node::Str(name.to_owned()))];
                    if e.duration != 160 {
                        m.push(("duration".to_owned(), Node::Int(e.duration)));
                    }
                    Some(Node::Map(m))
                })
                .collect::<Option<Vec<_>>>()?,
        ),
        ("rarity", ComponentValue::VarInt(n)) => Node::Str(
            ["common", "uncommon", "rare", "epic"]
                .get(*n as usize)?
                .to_string(),
        ),
        ("enchantable", ComponentValue::VarInt(n)) => {
            Node::Map(vec![("value".to_owned(), Node::Int(*n))])
        }
        ("bundle_contents" | "charged_projectiles", ComponentValue::TemplateList(l)) => {
            Node::List(l.iter().map(template_node).collect::<Option<Vec<_>>>()?)
        }
        ("container", ComponentValue::Container(l)) => Node::List(
            l.iter()
                .enumerate()
                .filter_map(|(i, s)| s.as_ref().map(|s| (i, s)))
                .map(|(i, s)| {
                    Some(Node::Map(vec![
                        ("slot".to_owned(), Node::Int(i as i32)),
                        ("item".to_owned(), template_node(s)?),
                    ]))
                })
                .collect::<Option<Vec<_>>>()?,
        ),
        (
            "damage_resistant" | "repairable" | "provides_banner_patterns",
            ComponentValue::HolderSet(set),
        ) => {
            use magnetite_protocol::types::HolderIdSet;
            let inner = match (name, set) {
                ("damage_resistant", HolderIdSet::Ids(_)) => return None,
                ("repairable", _) => crate::hash_components::set_node(set, |i| {
                    magnetite_data::registries::ITEM
                        .name(i as u32)
                        .map(str::to_owned)
                })?,
                _ => crate::hash_components::set_node(set, |i| {
                    magnetite_data::network::registry("minecraft:banner_pattern")?
                        .entries
                        .get(usize::try_from(i).ok()?)
                        .map(|e| e.id.clone())
                })?,
            };
            match name {
                "repairable" => Node::Map(vec![("items".to_owned(), inner)]),
                "damage_resistant" => Node::Map(vec![("types".to_owned(), inner)]),
                _ => inner,
            }
        }
        _ => return crate::hash_components::node(name, v),
    })
}

pub(crate) fn template_node(t: &magnetite_protocol::types::ItemStackTemplate) -> Option<Node> {
    let name = magnetite_data::registries::ITEM.name(t.item as u32)?;
    let mut m = vec![("id".to_owned(), Node::Str(name.to_owned()))];
    if t.count != 1 {
        m.push(("count".to_owned(), Node::Int(t.count)));
    }
    if !t.components.added.is_empty() || !t.components.removed.is_empty() {
        let mut c = Vec::new();
        for comp in &t.components.added {
            let key = magnetite_data::registries::DATA_COMPONENT_TYPE.name(comp.kind as u32)?;
            let node = component_node(key.trim_start_matches("minecraft:"), &comp.value)?;
            c.push((key.to_owned(), node));
        }
        for r in &t.components.removed {
            let key = magnetite_data::registries::DATA_COMPONENT_TYPE.name(*r as u32)?;
            c.push((format!("!{key}"), Node::Map(Vec::new())));
        }
        m.push(("components".to_owned(), Node::Map(c)));
    }
    Some(Node::Map(m))
}

fn filterable_node(raw: Node, filtered: Option<Node>) -> Node {
    let mut m = vec![("raw".to_owned(), raw)];
    if let Some(f) = filtered {
        m.push(("filtered".to_owned(), f));
    }
    Node::Map(m)
}

fn explosion_node(e: &magnetite_protocol::types::FireworkExplosion) -> Node {
    let shape = ["small_ball", "large_ball", "star", "creeper", "burst"]
        .get(e.shape as usize)
        .unwrap_or(&"small_ball");
    let mut m = vec![("shape".to_owned(), Node::Str((*shape).to_owned()))];
    if !e.colors.is_empty() {
        m.push((
            "colors".to_owned(),
            Node::List(e.colors.iter().map(|c| Node::Int(*c)).collect()),
        ));
    }
    if !e.fade_colors.is_empty() {
        m.push((
            "fade_colors".to_owned(),
            Node::List(e.fade_colors.iter().map(|c| Node::Int(*c)).collect()),
        ));
    }
    if e.has_trail {
        m.push(("has_trail".to_owned(), Node::Bool(true)));
    }
    if e.has_twinkle {
        m.push(("has_twinkle".to_owned(), Node::Bool(true)));
    }
    Node::Map(m)
}

fn attribute_node(a: &magnetite_protocol::types::AttributeEntry) -> Option<Node> {
    use magnetite_protocol::types::AttributeDisplay;
    let ty = magnetite_data::registries::ATTRIBUTE.name(a.attribute as u32)?;
    let op =
        ["add_value", "add_multiplied_base", "add_multiplied_total"].get(a.operation as usize)?;
    let slots = [
        "any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body",
        "saddle",
    ];
    let mut m = vec![
        ("type".to_owned(), Node::Str(ty.to_owned())),
        ("id".to_owned(), Node::Str(a.id.clone())),
        ("amount".to_owned(), Node::Double(a.amount)),
        ("operation".to_owned(), Node::Str((*op).to_owned())),
    ];
    let slot = slots.get(a.slot as usize)?;
    if *slot != "any" {
        m.push(("slot".to_owned(), Node::Str((*slot).to_owned())));
    }
    match &a.display {
        AttributeDisplay::Default => {}
        AttributeDisplay::Hidden => m.push((
            "display".to_owned(),
            Node::Map(vec![("type".to_owned(), Node::Str("hidden".to_owned()))]),
        )),
        AttributeDisplay::Override(c) => m.push((
            "display".to_owned(),
            Node::Map(vec![
                ("type".to_owned(), Node::Str("override".to_owned())),
                ("value".to_owned(), from_tag(&c.to_nbt())),
            ]),
        )),
    }
    Some(Node::Map(m))
}

/// Hash of a stack component, none when its codec form is not known here.
pub fn component_hash(kind: i32, v: &ComponentValue) -> Option<i32> {
    let name = magnetite_data::registries::DATA_COMPONENT_TYPE.name(kind as u32)?;
    component_node(name.trim_start_matches("minecraft:"), v).map(|n| hash(&n) as i32)
}

/// True when the client hashes describe the stack, comparing every component hash we can compute.
pub fn matches_hashed(h: &HashedStack, s: &ItemStack) -> bool {
    match h {
        HashedStack::Empty => s.is_empty(),
        HashedStack::Item {
            item,
            count,
            components,
        } => {
            if s.is_empty()
                || *item != s.item
                || *count != s.count
                || components.added.len() != s.components.added.len()
                || components.removed.len() != s.components.removed.len()
                || !s
                    .components
                    .removed
                    .iter()
                    .all(|r| components.removed.contains(r))
            {
                return false;
            }
            s.components.added.iter().all(|c| {
                components
                    .added
                    .iter()
                    .find(|(k, _)| *k == c.kind)
                    .is_some_and(|(_, hv)| {
                        component_hash(c.kind, &c.value).is_none_or(|mine| mine == *hv)
                    })
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hashes from the vanilla ComponentHashDump oracle tool.
    #[test]
    fn complex_components_match_vanilla() {
        use magnetite_protocol::types::*;
        let potion = |n: &str| magnetite_data::registries::POTION.id(n).unwrap() as i32;
        let h = |name: &str, v: ComponentValue| {
            component_hash(
                magnetite_data::registries::DATA_COMPONENT_TYPE
                    .id(name)
                    .unwrap() as i32,
                &v,
            )
        };
        assert_eq!(h("damage", ComponentValue::VarInt(5)), Some(645064431));
        assert_eq!(
            h("repair_cost", ComponentValue::VarInt(3)),
            Some(-499649379)
        );
        assert_eq!(
            h(
                "custom_name",
                ComponentValue::Text(magnetite_text::Component::text("Hi"))
            ),
            Some(485089409)
        );
        let water = PotionContents {
            potion: Some(VarInt(potion("minecraft:water"))),
            custom_color: None,
            custom_effects: vec![],
            custom_name: None,
        };
        assert_eq!(
            h("potion_contents", ComponentValue::PotionContents(water)),
            Some(1311226275)
        );
        let strong = PotionContents {
            potion: Some(VarInt(potion("minecraft:strong_healing"))),
            custom_color: Some(255),
            custom_effects: vec![],
            custom_name: Some("x".into()),
        };
        assert_eq!(
            h("potion_contents", ComponentValue::PotionContents(strong)),
            Some(450080814)
        );
        let star = FireworkExplosion {
            shape: 2,
            colors: vec![16711680],
            fade_colors: vec![255],
            has_trail: true,
            has_twinkle: false,
        };
        assert_eq!(
            h(
                "firework_explosion",
                ComponentValue::FireworkExplosion(star)
            ),
            Some(-1704324484)
        );
        let large = FireworkExplosion {
            shape: 1,
            colors: vec![255],
            fade_colors: vec![],
            has_trail: false,
            has_twinkle: true,
        };
        let fw = Fireworks {
            flight_duration: 2,
            explosions: vec![large],
        };
        assert_eq!(
            h("fireworks", ComponentValue::Fireworks(fw)),
            Some(-1499351677)
        );
        let attr = AttributeEntry {
            attribute: magnetite_data::registries::ATTRIBUTE
                .id("minecraft:attack_damage")
                .unwrap() as i32,
            id: "minecraft:base_attack_damage".into(),
            amount: 6.0,
            operation: 0,
            slot: 1,
            display: AttributeDisplay::Default,
        };
        assert_eq!(
            h(
                "attribute_modifiers",
                ComponentValue::AttributeModifiers(vec![attr])
            ),
            Some(-408960226)
        );
        let pat = magnetite_data::network::registry("minecraft:banner_pattern")
            .unwrap()
            .id_of("minecraft:stripe_top")
            .unwrap() as i32;
        let layer = BannerLayer {
            pattern: Holder::Reference(pat),
            color: 14,
        };
        assert_eq!(
            h("banner_patterns", ComponentValue::BannerLayers(vec![layer])),
            Some(-792141411)
        );
        let book = WrittenBookContent {
            title: Filterable {
                raw: "T".into(),
                filtered: None,
            },
            author: "A".into(),
            generation: 1,
            pages: vec![
                Filterable {
                    raw: magnetite_text::Component::text("p1"),
                    filtered: None,
                },
                Filterable {
                    raw: magnetite_text::Component::text("p2"),
                    filtered: None,
                },
            ],
            resolved: false,
        };
        assert_eq!(
            h("written_book_content", ComponentValue::WrittenBook(book)),
            Some(1318945336)
        );
    }

    /// More hashes from the ComponentHashDump oracle tool.
    #[test]
    fn simple_components_match_vanilla() {
        use magnetite_protocol::types::*;
        let h = |name: &str, v: ComponentValue| {
            component_hash(
                magnetite_data::registries::DATA_COMPONENT_TYPE
                    .id(name)
                    .unwrap() as i32,
                &v,
            )
        };
        assert_eq!(
            h("enchantment_glint_override", ComponentValue::Bool(true)),
            Some(-1019818302)
        );
        assert_eq!(
            h("minimum_attack_charge", ComponentValue::Float(0.5)),
            Some(-1631070359)
        );
        assert_eq!(
            h(
                "note_block_sound",
                ComponentValue::Ident("minecraft:custom".into())
            ),
            Some(1404676026)
        );
        let damage = magnetite_data::registries::DATA_COMPONENT_TYPE
            .id("minecraft:damage")
            .unwrap() as i32;
        let tip = TooltipDisplay {
            split_lines: true,
            hide_tooltip: true,
            hidden: vec![VarInt(damage)],
        };
        assert_eq!(
            h("tooltip_display", ComponentValue::TooltipDisplay(tip)),
            Some(-646042092)
        );
        let food = FoodProperties {
            nutrition: 4,
            saturation: 2.5,
            can_always_eat: true,
        };
        assert_eq!(h("food", ComponentValue::Food(food)), Some(1478675052));
        let cd = UseCooldown {
            seconds: 1.5,
            group: Some("minecraft:foo".into()),
        };
        assert_eq!(
            h("use_cooldown", ComponentValue::UseCooldown(cd)),
            Some(317590000)
        );
        let cmd = CustomModelData {
            floats: vec![1.0],
            flags: vec![true],
            strings: vec!["a".into()],
            colors: vec![255],
        };
        assert_eq!(
            h("custom_model_data", ComponentValue::CustomModelData(cmd)),
            Some(22289980)
        );
        let speed = magnetite_data::registries::MOB_EFFECT
            .id("minecraft:speed")
            .unwrap() as i32;
        let stew = vec![StewEffect {
            effect: speed,
            duration: 100,
        }];
        assert_eq!(
            h("suspicious_stew_effects", ComponentValue::StewEffects(stew)),
            Some(-1167899141)
        );
        assert_eq!(h("rarity", ComponentValue::VarInt(3)), Some(-292715907));
        assert_eq!(
            h("enchantable", ComponentValue::VarInt(5)),
            Some(-1577171417)
        );
        let stone = magnetite_data::registries::ITEM
            .id("minecraft:stone")
            .unwrap() as i32;
        let bundle = vec![ItemStackTemplate::new(stone, 3)];
        assert_eq!(
            h("bundle_contents", ComponentValue::TemplateList(bundle)),
            Some(806295508)
        );
        let container = vec![Some(ItemStackTemplate::new(stone, 3))];
        assert_eq!(
            h("container", ComponentValue::Container(container)),
            Some(1312916929)
        );
    }

    /// Holder set components from the ComponentHashDump oracle tool.
    #[test]
    fn holder_set_components_match_vanilla() {
        use magnetite_protocol::types::*;
        let h = |name: &str, v: ComponentValue| {
            component_hash(
                magnetite_data::registries::DATA_COMPONENT_TYPE
                    .id(name)
                    .unwrap() as i32,
                &v,
            )
        };
        let tag = |t: &str| ComponentValue::HolderSet(HolderIdSet::Tag(t.into()));
        assert_eq!(
            h("damage_resistant", tag("minecraft:is_fire")),
            Some(1644159004)
        );
        assert_eq!(h("repairable", tag("minecraft:planks")), Some(-1036843399));
        assert_eq!(
            h(
                "provides_banner_patterns",
                tag("minecraft:pattern_item/flower")
            ),
            Some(269714998)
        );
        let item = |n: &str| magnetite_data::registries::ITEM.id(n).unwrap() as i32;
        let ids = HolderIdSet::Ids(vec![item("minecraft:stone"), item("minecraft:dirt")]);
        assert_eq!(
            h("repairable", ComponentValue::HolderSet(ids)),
            Some(-1006339209)
        );
    }

    #[test]
    fn crc32c_check_value() {
        // The standard CRC32C check value of the ASCII digits one to nine.
        let h = Hasher::default().bytes(b"123456789").hash();
        assert_eq!(h, 0xE306_9283);
    }

    #[test]
    fn empty_map_and_list_hashes_differ() {
        assert_ne!(hash(&Node::Map(vec![])), hash(&Node::List(vec![])));
    }

    #[test]
    fn matching_uses_component_hashes() {
        let mut s = crate::stack::make("minecraft:diamond_sword", 1);
        crate::stack::set_damage(&mut s, 5);
        let kind = magnetite_data::registries::DATA_COMPONENT_TYPE
            .id("minecraft:damage")
            .unwrap() as i32;
        let right = hash(&Node::Int(5)) as i32;
        let mk = |hv: i32| HashedStack::Item {
            item: s.item,
            count: 1,
            components: magnetite_protocol::types::HashedPatchMap {
                added: vec![(kind, hv)],
                removed: vec![],
            },
        };
        assert!(matches_hashed(&mk(right), &s));
        assert!(!matches_hashed(&mk(right ^ 1), &s));
    }
}
