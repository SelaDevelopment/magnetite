// Codec shaped nodes of the structured and enum like components, for the stack hashes.

use crate::hash::{Node, component_node, from_tag, template_node};
use magnetite_data::registry::Registry;
use magnetite_protocol::types::{
    AttackRange, BlockPredicate, BlocksAttacks, ComponentValue, Consumable, ConsumeEffect,
    DamageReduction, Equippable, Holder, HolderIdSet, InstrumentDef, KineticCondition,
    KineticWeapon, LodestoneTracker, MobVisibility, PiercingWeapon, ProfileData, ResolvableFloat,
    ResolvableInt, ResolvableProfile, SignText, SoundEvent, StatusEffectInstance, SwingAnimation,
    Tool, TypedEntityData, UseEffects, ValueMatcher, Weapon,
};

type Fields = Vec<(String, Node)>;

fn s(x: &str) -> Node {
    Node::Str(x.to_owned())
}

fn put(m: &mut Fields, k: &str, v: Node) {
    m.push((k.to_owned(), v));
}

fn float_or(m: &mut Fields, k: &str, v: f32, default: f32) {
    if v.to_bits() != default.to_bits() {
        put(m, k, Node::Float(v));
    }
}

fn int_or(m: &mut Fields, k: &str, v: i32, default: i32) {
    if v != default {
        put(m, k, Node::Int(v));
    }
}

fn bool_or(m: &mut Fields, k: &str, v: bool, default: bool) {
    if v != default {
        put(m, k, Node::Bool(v));
    }
}

fn reg_name(r: &Registry, id: i32) -> Option<String> {
    r.name(u32::try_from(id).ok()?).map(str::to_owned)
}

fn dyn_name(registry: &str, id: i32) -> Option<String> {
    magnetite_data::network::registry(registry)?
        .entries
        .get(usize::try_from(id).ok()?)
        .map(|e| e.id.clone())
}

fn text_node(t: &magnetite_text::Component) -> Node {
    from_tag(&t.to_nbt())
}

/// A registry holder written as its id, inline values go through the closure.
fn holder_node<T>(
    h: &Holder<T>,
    name: impl Fn(i32) -> Option<String>,
    direct: impl Fn(&T) -> Option<Node>,
) -> Option<Node> {
    match h {
        Holder::Reference(id) => name(*id).map(Node::Str),
        Holder::Direct(v) => direct(v),
    }
}

fn dyn_holder(registry: &str, id: i32) -> Option<Node> {
    dyn_name(registry, id).map(Node::Str)
}

/// A holder set, one entry is written bare and a tag keeps its hash prefix.
pub fn set_node(set: &HolderIdSet, name: impl Fn(i32) -> Option<String>) -> Option<Node> {
    match set {
        HolderIdSet::Tag(t) => Some(Node::Str(format!("#{}", t.trim_start_matches('#')))),
        HolderIdSet::Ids(ids) => {
            let mut v = ids
                .iter()
                .map(|i| name(*i).map(Node::Str))
                .collect::<Option<Vec<_>>>()?;
            if v.len() == 1 {
                v.pop()
            } else {
                Some(Node::List(v))
            }
        }
    }
}

fn blocks(set: &HolderIdSet) -> Option<Node> {
    set_node(set, |i| reg_name(&magnetite_data::registries::BLOCK, i))
}

fn entities(set: &HolderIdSet) -> Option<Node> {
    set_node(set, |i| {
        reg_name(&magnetite_data::registries::ENTITY_TYPE, i)
    })
}

fn damage_types(set: &HolderIdSet) -> Option<Node> {
    set_node(set, |i| dyn_name("minecraft:damage_type", i))
}

fn mob_effects(set: &HolderIdSet) -> Option<Node> {
    set_node(set, |i| {
        reg_name(&magnetite_data::registries::MOB_EFFECT, i)
    })
}

fn sound_is(s: &SoundEvent, name: &str) -> bool {
    matches!(s, Holder::Reference(id)
        if reg_name(&magnetite_data::registries::SOUND_EVENT, *id).as_deref() == Some(name))
}

/// A sound holder, inline sounds are written as their record.
pub fn sound_node(s: &SoundEvent) -> Option<Node> {
    holder_node(
        s,
        |i| reg_name(&magnetite_data::registries::SOUND_EVENT, i),
        |d| {
            let mut m = vec![("sound_id".to_owned(), Node::Str(d.id.clone()))];
            if let Some(r) = d.fixed_range {
                put(&mut m, "range", Node::Float(r));
            }
            Some(Node::Map(m))
        },
    )
}

fn sound_or(m: &mut Fields, k: &str, v: &SoundEvent, default: &str) -> Option<()> {
    if !sound_is(v, default) {
        put(m, k, sound_node(v)?);
    }
    Some(())
}

fn sound_opt(m: &mut Fields, k: &str, v: &Option<SoundEvent>) -> Option<()> {
    if let Some(v) = v {
        put(m, k, sound_node(v)?);
    }
    Some(())
}

fn effect_details(m: &mut Fields, d: &magnetite_protocol::types::EffectDetails) {
    if d.amplifier != 0 {
        put(m, "amplifier", Node::Byte(d.amplifier as i8));
    }
    int_or(m, "duration", d.duration, 0);
    bool_or(m, "ambient", d.ambient, false);
    bool_or(m, "show_particles", d.show_particles, true);
    put(m, "show_icon", Node::Bool(d.show_icon));
    if let Some(h) = &d.hidden {
        let mut hm = Vec::new();
        effect_details(&mut hm, h);
        put(m, "hidden_effect", Node::Map(hm));
    }
}

/// A status effect instance.
pub fn effect_node(e: &StatusEffectInstance) -> Option<Node> {
    let name = reg_name(&magnetite_data::registries::MOB_EFFECT, e.effect)?;
    let mut m = vec![("id".to_owned(), Node::Str(name))];
    effect_details(&mut m, &e.details);
    Some(Node::Map(m))
}

fn consume_effect(e: &ConsumeEffect) -> Option<Node> {
    let ty = |n: &str| ("type".to_owned(), s(n));
    Some(Node::Map(match e {
        ConsumeEffect::ApplyEffects {
            effects,
            probability,
        } => {
            let list = effects
                .iter()
                .map(effect_node)
                .collect::<Option<Vec<_>>>()?;
            let mut m = vec![ty("minecraft:apply_effects")];
            put(&mut m, "effects", Node::List(list));
            float_or(&mut m, "probability", *probability, 1.0);
            m
        }
        ConsumeEffect::RemoveEffects(set) => {
            vec![
                ty("minecraft:remove_effects"),
                ("effects".to_owned(), mob_effects(set)?),
            ]
        }
        ConsumeEffect::ClearAllEffects => vec![ty("minecraft:clear_all_effects")],
        ConsumeEffect::TeleportRandomly {
            diameter,
            directional_particles,
        } => {
            let mut m = vec![ty("minecraft:teleport_randomly")];
            float_or(&mut m, "diameter", *diameter, 16.0);
            bool_or(
                &mut m,
                "directional_particles",
                *directional_particles,
                true,
            );
            m
        }
        ConsumeEffect::PlaySound(sound) => {
            vec![
                ty("minecraft:play_sound"),
                ("sound".to_owned(), sound_node(sound)?),
            ]
        }
    }))
}

fn consume_effects(m: &mut Fields, k: &str, list: &[ConsumeEffect]) -> Option<()> {
    if !list.is_empty() {
        let v = list
            .iter()
            .map(consume_effect)
            .collect::<Option<Vec<_>>>()?;
        put(m, k, Node::List(v));
    }
    Some(())
}

const USE_ANIMATIONS: [&str; 12] = [
    "none",
    "eat",
    "drink",
    "block",
    "bow",
    "trident",
    "crossbow",
    "spyglass",
    "toot_horn",
    "brush",
    "bundle",
    "spear",
];

fn consumable(c: &Consumable) -> Option<Node> {
    let mut m = Vec::new();
    float_or(&mut m, "consume_seconds", c.consume_seconds, 1.6);
    let anim = USE_ANIMATIONS.get(usize::try_from(c.animation).ok()?)?;
    if *anim != "eat" {
        put(&mut m, "animation", s(anim));
    }
    sound_or(&mut m, "sound", &c.sound, "minecraft:entity.generic.eat")?;
    bool_or(
        &mut m,
        "has_consume_particles",
        c.has_consume_particles,
        true,
    );
    consume_effects(&mut m, "on_consume_effects", &c.effects)?;
    Some(Node::Map(m))
}

fn tool(t: &Tool) -> Option<Node> {
    let rules = t
        .rules
        .iter()
        .map(|r| {
            let mut m = vec![("blocks".to_owned(), blocks(&r.blocks)?)];
            if let Some(v) = r.speed {
                put(&mut m, "speed", Node::Float(v));
            }
            if let Some(v) = r.correct_for_drops {
                put(&mut m, "correct_for_drops", Node::Bool(v));
            }
            Some(Node::Map(m))
        })
        .collect::<Option<Vec<_>>>()?;
    let mut m = vec![("rules".to_owned(), Node::List(rules))];
    float_or(&mut m, "default_mining_speed", t.default_mining_speed, 1.0);
    int_or(&mut m, "damage_per_block", t.damage_per_block, 1);
    bool_or(
        &mut m,
        "can_destroy_blocks_in_creative",
        t.can_destroy_blocks_in_creative,
        true,
    );
    Some(Node::Map(m))
}

fn weapon(w: &Weapon) -> Node {
    let mut m = Vec::new();
    int_or(
        &mut m,
        "item_damage_per_attack",
        w.item_damage_per_attack,
        1,
    );
    float_or(
        &mut m,
        "disable_blocking_for_seconds",
        w.disable_blocking_for_seconds,
        0.0,
    );
    Node::Map(m)
}

fn attack_range(a: &AttackRange) -> Node {
    let mut m = Vec::new();
    float_or(&mut m, "min_reach", a.min_reach, 0.0);
    float_or(&mut m, "max_reach", a.max_reach, 3.0);
    float_or(&mut m, "min_creative_reach", a.min_creative_reach, 0.0);
    float_or(&mut m, "max_creative_reach", a.max_creative_reach, 5.0);
    float_or(&mut m, "hitbox_margin", a.hitbox_margin, 0.3);
    float_or(&mut m, "mob_factor", a.mob_factor, 1.0);
    Node::Map(m)
}

const SLOTS: [&str; 8] = [
    "mainhand", "feet", "legs", "chest", "head", "offhand", "body", "saddle",
];

fn equippable(e: &Equippable) -> Option<Node> {
    let mut m = vec![(
        "slot".to_owned(),
        s(SLOTS.get(usize::try_from(e.slot).ok()?)?),
    )];
    sound_or(
        &mut m,
        "equip_sound",
        &e.equip_sound,
        "minecraft:item.armor.equip_generic",
    )?;
    if let Some(a) = &e.asset_id {
        put(&mut m, "asset_id", s(a));
    }
    if let Some(a) = &e.camera_overlay {
        put(&mut m, "camera_overlay", s(a));
    }
    if let Some(a) = &e.allowed_entities {
        put(&mut m, "allowed_entities", entities(a)?);
    }
    bool_or(&mut m, "dispensable", e.dispensable, true);
    bool_or(&mut m, "swappable", e.swappable, true);
    bool_or(&mut m, "damage_on_hurt", e.damage_on_hurt, true);
    bool_or(&mut m, "equip_on_interact", e.equip_on_interact, false);
    bool_or(&mut m, "can_be_sheared", e.can_be_sheared, false);
    sound_or(
        &mut m,
        "shearing_sound",
        &e.shearing_sound,
        "minecraft:item.shears.snip",
    )?;
    Some(Node::Map(m))
}

fn reduction(r: &DamageReduction) -> Option<Node> {
    let mut m = Vec::new();
    float_or(
        &mut m,
        "horizontal_blocking_angle",
        r.horizontal_blocking_angle,
        90.0,
    );
    if let Some(t) = &r.damage_types {
        put(&mut m, "type", damage_types(t)?);
    }
    put(&mut m, "base", Node::Float(r.base));
    put(&mut m, "factor", Node::Float(r.factor));
    Some(Node::Map(m))
}

fn blocks_attacks(b: &BlocksAttacks) -> Option<Node> {
    let mut m = Vec::new();
    float_or(&mut m, "block_delay_seconds", b.block_delay_seconds, 0.0);
    float_or(
        &mut m,
        "disable_cooldown_scale",
        b.disable_cooldown_scale,
        1.0,
    );
    let default_reduction = b.damage_reductions.len() == 1
        && b.damage_reductions[0].horizontal_blocking_angle.to_bits() == 90.0f32.to_bits()
        && b.damage_reductions[0].damage_types.is_none()
        && b.damage_reductions[0].base.to_bits() == 0.0f32.to_bits()
        && b.damage_reductions[0].factor.to_bits() == 1.0f32.to_bits();
    if !default_reduction {
        let list = b
            .damage_reductions
            .iter()
            .map(reduction)
            .collect::<Option<Vec<_>>>()?;
        put(&mut m, "damage_reductions", Node::List(list));
    }
    let d = &b.item_damage;
    let default_damage = d.threshold.to_bits() == 1.0f32.to_bits()
        && d.base.to_bits() == 0.0f32.to_bits()
        && d.factor.to_bits() == 1.0f32.to_bits();
    if !default_damage {
        put(
            &mut m,
            "item_damage",
            Node::Map(vec![
                ("threshold".to_owned(), Node::Float(d.threshold)),
                ("base".to_owned(), Node::Float(d.base)),
                ("factor".to_owned(), Node::Float(d.factor)),
            ]),
        );
    }
    if let Some(t) = &b.bypassed_by {
        put(&mut m, "bypassed_by", damage_types(t)?);
    }
    sound_opt(&mut m, "block_sound", &b.block_sound)?;
    sound_opt(&mut m, "disabled_sound", &b.disable_sound)?;
    Some(Node::Map(m))
}

fn piercing(p: &PiercingWeapon) -> Option<Node> {
    let mut m = Vec::new();
    bool_or(&mut m, "deals_knockback", p.deals_knockback, true);
    bool_or(&mut m, "dismounts", p.dismounts, false);
    sound_opt(&mut m, "sound", &p.sound)?;
    sound_opt(&mut m, "hit_sound", &p.hit_sound)?;
    Some(Node::Map(m))
}

fn kinetic_condition(m: &mut Fields, k: &str, c: &Option<KineticCondition>) {
    if let Some(c) = c {
        let mut cm = vec![(
            "max_duration_ticks".to_owned(),
            Node::Int(c.max_duration_ticks),
        )];
        float_or(&mut cm, "min_speed", c.min_speed, 0.0);
        float_or(&mut cm, "min_relative_speed", c.min_relative_speed, 0.0);
        put(m, k, Node::Map(cm));
    }
}

fn kinetic(k: &KineticWeapon) -> Option<Node> {
    let mut m = Vec::new();
    int_or(
        &mut m,
        "contact_cooldown_ticks",
        k.contact_cooldown_ticks,
        10,
    );
    int_or(&mut m, "delay_ticks", k.delay_ticks, 0);
    kinetic_condition(&mut m, "dismount_conditions", &k.dismount_conditions);
    kinetic_condition(&mut m, "knockback_conditions", &k.knockback_conditions);
    kinetic_condition(&mut m, "damage_conditions", &k.damage_conditions);
    float_or(&mut m, "forward_movement", k.forward_movement, 0.0);
    float_or(&mut m, "damage_multiplier", k.damage_multiplier, 1.0);
    sound_opt(&mut m, "sound", &k.sound)?;
    sound_opt(&mut m, "hit_sound", &k.hit_sound)?;
    Some(Node::Map(m))
}

fn swing(a: &SwingAnimation) -> Option<Node> {
    let mut m = Vec::new();
    let ty = ["none", "whack", "stab"].get(usize::try_from(a.kind).ok()?)?;
    if *ty != "whack" {
        put(&mut m, "type", s(ty));
    }
    int_or(&mut m, "duration", a.duration, 6);
    Some(Node::Map(m))
}

fn use_effects(u: &UseEffects) -> Node {
    let mut m = Vec::new();
    bool_or(&mut m, "can_sprint", u.can_sprint, false);
    bool_or(&mut m, "interact_vibrations", u.interact_vibrations, true);
    float_or(&mut m, "speed_multiplier", u.speed_multiplier, 0.2);
    Node::Map(m)
}

fn uuid_node(id: u128) -> Node {
    let (hi, lo) = ((id >> 64) as u64, id as u64);
    Node::Ints(vec![
        (hi >> 32) as i32,
        hi as i32,
        (lo >> 32) as i32,
        lo as i32,
    ])
}

fn properties(m: &mut Fields, list: &[magnetite_protocol::types::Property]) {
    if list.is_empty() {
        return;
    }
    let v = list
        .iter()
        .map(|p| {
            let mut pm = vec![
                ("name".to_owned(), s(&p.name)),
                ("value".to_owned(), s(&p.value)),
            ];
            if let Some(sig) = &p.signature {
                put(&mut pm, "signature", s(sig));
            }
            Node::Map(pm)
        })
        .collect();
    put(m, "properties", Node::List(v));
}

fn profile(p: &ResolvableProfile) -> Node {
    let mut m = Vec::new();
    match &p.profile {
        ProfileData::Full(g) => {
            put(&mut m, "id", uuid_node(g.id.as_u128()));
            put(&mut m, "name", s(&g.name));
            properties(&mut m, &g.properties);
        }
        ProfileData::Partial(g) => {
            if let Some(n) = &g.name {
                put(&mut m, "name", s(n));
            }
            if let Some(i) = &g.id {
                put(&mut m, "id", uuid_node(i.as_u128()));
            }
            properties(&mut m, &g.properties);
        }
    }
    if let Some(v) = &p.skin.body {
        put(&mut m, "texture", s(v));
    }
    if let Some(v) = &p.skin.cape {
        put(&mut m, "cape", s(v));
    }
    if let Some(v) = &p.skin.elytra {
        put(&mut m, "elytra", s(v));
    }
    if let Some(slim) = p.skin.slim {
        put(&mut m, "model", s(if slim { "slim" } else { "wide" }));
    }
    Node::Map(m)
}

fn typed_data(t: &TypedEntityData, registry: &Registry) -> Option<Node> {
    let magnetite_nbt::Tag::Compound(entries) = &t.tag else {
        return None;
    };
    let mut m: Fields = entries
        .iter()
        .filter(|(k, _)| k.as_str() != "id")
        .map(|(k, v)| (k.clone(), from_tag(v)))
        .collect();
    put(&mut m, "id", Node::Str(reg_name(registry, t.kind)?));
    Some(Node::Map(m))
}

fn block_predicate(p: &BlockPredicate) -> Option<Node> {
    let mut m = Vec::new();
    if let Some(b) = &p.blocks {
        put(&mut m, "blocks", blocks(b)?);
    }
    if let Some(props) = &p.properties {
        let entries = props
            .iter()
            .map(|pm| {
                let v = match &pm.value {
                    ValueMatcher::Exact(v) => s(v),
                    ValueMatcher::Ranged { min, max } => {
                        let mut r = Vec::new();
                        if let Some(v) = min {
                            put(&mut r, "min", s(v));
                        }
                        if let Some(v) = max {
                            put(&mut r, "max", s(v));
                        }
                        Node::Map(r)
                    }
                };
                (pm.name.clone(), v)
            })
            .collect();
        put(&mut m, "state", Node::Map(entries));
    }
    if let Some(t) = &p.nbt {
        put(&mut m, "nbt", Node::Str(t.to_string()));
    }
    if !p.components.partial.is_empty() {
        return None;
    }
    if !p.components.exact.is_empty() {
        let mut c = Vec::new();
        for comp in &p.components.exact {
            let key = magnetite_data::registries::DATA_COMPONENT_TYPE.name(comp.kind as u32)?;
            let node = component_node(key.trim_start_matches("minecraft:"), &comp.value)?;
            c.push((key.to_owned(), node));
        }
        put(&mut m, "components", Node::Map(c));
    }
    Some(Node::Map(m))
}

fn sign(t: &SignText) -> Option<Node> {
    let lines = |l: &[magnetite_text::Component; 4]| Node::List(l.iter().map(text_node).collect());
    let mut m = vec![("messages".to_owned(), lines(&t.messages.0))];
    if let Some(f) = &t.filtered
        && f.0 != t.messages.0
    {
        put(&mut m, "filtered_messages", lines(&f.0));
    }
    let color = crate::stack::DYES.get(usize::try_from(t.color).ok()?)?;
    put(&mut m, "color", s(color));
    put(&mut m, "has_glowing_text", Node::Bool(t.glowing));
    Some(Node::Map(m))
}

fn lodestone(l: &LodestoneTracker) -> Node {
    let mut m = Vec::new();
    if let Some(t) = &l.target {
        put(
            &mut m,
            "target",
            Node::Map(vec![
                ("dimension".to_owned(), s(&t.dimension)),
                (
                    "pos".to_owned(),
                    Node::Ints(vec![t.pos.x, t.pos.y, t.pos.z]),
                ),
            ]),
        );
    }
    bool_or(&mut m, "tracked", l.tracked, true);
    Node::Map(m)
}

fn resolvable_int(v: &ResolvableInt) -> Node {
    match v {
        ResolvableInt::Constant(n) => Node::Int(*n),
        ResolvableInt::Reference(k) => s(k),
    }
}

fn resolvable_float(v: &ResolvableFloat) -> Node {
    match v {
        ResolvableFloat::Constant(n) => Node::Float(*n),
        ResolvableFloat::Reference(k) => s(k),
    }
}

fn mob_visibility(v: &MobVisibility) -> Option<Node> {
    Some(Node::Map(vec![
        (
            "targeting_entity_types".to_owned(),
            entities(&v.entity_types)?,
        ),
        ("visibility".to_owned(), Node::Float(v.visibility)),
    ]))
}

fn instrument(i: &InstrumentDef) -> Option<Node> {
    let mut m = vec![
        ("sound_event".to_owned(), sound_node(&i.sound)?),
        ("use_duration".to_owned(), Node::Float(i.use_duration)),
        ("range".to_owned(), Node::Float(i.range)),
    ];
    int_or(&mut m, "durability_damage", i.durability_damage, 0);
    put(&mut m, "description", text_node(&i.description));
    Some(Node::Map(m))
}

/// Registry backed enum names indexed by their wire id.
fn indexed(names: &[&str], id: i32) -> Option<Node> {
    names.get(usize::try_from(id).ok()?).map(|n| s(n))
}

fn variant_enum(name: &str, id: i32) -> Option<Node> {
    match name {
        "fox/variant" => indexed(&["red", "snow"], id),
        "salmon/size" => indexed(&["small", "medium", "large"], id),
        "parrot/variant" => indexed(&["red_blue", "blue", "green", "yellow_blue", "gray"], id),
        "mooshroom/variant" => indexed(&["red", "brown"], id),
        "horse/variant" => indexed(
            &[
                "white",
                "creamy",
                "chestnut",
                "brown",
                "black",
                "gray",
                "dark_brown",
            ],
            id,
        ),
        "llama/variant" => indexed(&["creamy", "white", "brown", "gray"], id),
        "axolotl/variant" => indexed(&["lucy", "wild", "gold", "cyan", "blue"], id),
        "rabbit/variant" => match id {
            99 => Some(s("evil")),
            _ => indexed(
                &["brown", "white", "black", "white_splotched", "gold", "salt"],
                id,
            ),
        },
        "tropical_fish/pattern" => {
            let small = ["kob", "sunstreak", "snooper", "dasher", "brinely", "spotty"];
            let large = [
                "flopper",
                "stripey",
                "glitter",
                "blockfish",
                "betty",
                "clayfish",
            ];
            let list = if id & 0xFF == 0 { small } else { large };
            let index = usize::try_from(id >> 8).ok()?;
            if id & 0xFF > 1 {
                return None;
            }
            list.get(index).map(|n| s(n))
        }
        _ => None,
    }
}

/// Codec shaped node of the components handled here.
pub fn node(name: &str, v: &ComponentValue) -> Option<Node> {
    use ComponentValue as V;
    Some(match (name, v) {
        (
            "dye"
            | "base_color"
            | "wolf/collar"
            | "cat/collar"
            | "sheep/color"
            | "shulker/color"
            | "cushion/color"
            | "tropical_fish/base_color"
            | "tropical_fish/pattern_color",
            V::VarInt(n),
        ) => s(crate::stack::DYES.get(usize::try_from(*n).ok()?)?),
        ("villager/variant", V::VarInt(n)) => {
            Node::Str(reg_name(&magnetite_data::registries::VILLAGER_TYPE, *n)?)
        }
        (
            "wolf/variant"
            | "wolf/sound_variant"
            | "pig/variant"
            | "pig/sound_variant"
            | "frog/variant"
            | "cat/variant"
            | "cat/sound_variant"
            | "cow/variant"
            | "cow/sound_variant"
            | "chicken/variant"
            | "chicken/sound_variant"
            | "zombie_nautilus/variant",
            V::VarInt(n),
        ) => dyn_holder(&format!("minecraft:{}", name.replace('/', "_")), *n)?,
        ("damage_type", V::VarInt(n)) => dyn_holder("minecraft:damage_type", *n)?,
        ("block_transformer", V::VarInt(n)) => dyn_holder("minecraft:block_transformer", *n)?,
        ("provides_pottery_pattern", V::VarInt(n)) => {
            dyn_holder("minecraft:decorated_pot_pattern", *n)?
        }
        (
            "fox/variant"
            | "salmon/size"
            | "parrot/variant"
            | "mooshroom/variant"
            | "horse/variant"
            | "llama/variant"
            | "axolotl/variant"
            | "rabbit/variant"
            | "tropical_fish/pattern",
            V::VarInt(n),
        ) => variant_enum(name, *n)?,
        ("ominous_bottle_amplifier", V::VarInt(n)) => Node::Int(*n),
        ("villager_food", V::VarInt(n)) => Node::Map(vec![("nutrition".to_owned(), Node::Int(*n))]),
        ("tool", V::Tool(t)) => tool(t)?,
        ("weapon", V::Weapon(w)) => weapon(w),
        ("attack_range", V::AttackRange(a)) => attack_range(a),
        ("equippable", V::Equippable(e)) => equippable(e)?,
        ("consumable", V::Consumable(c)) => consumable(c)?,
        ("death_protection", V::DeathProtection(l)) => {
            let mut m = Vec::new();
            consume_effects(&mut m, "death_effects", l)?;
            Node::Map(m)
        }
        ("blocks_attacks", V::BlocksAttacks(b)) => blocks_attacks(b)?,
        ("piercing_weapon", V::PiercingWeapon(p)) => piercing(p)?,
        ("kinetic_weapon", V::KineticWeapon(k)) => kinetic(k)?,
        ("attack_animation" | "interact_animation", V::Swing(a)) => swing(a)?,
        ("use_effects", V::UseEffects(u)) => use_effects(u),
        ("trim", V::Trim(t)) => Node::Map(vec![
            (
                "material".to_owned(),
                holder_node(
                    &t.material,
                    |i| dyn_name("minecraft:trim_material", i),
                    |d| {
                        Some(Node::Map(vec![
                            ("palette_id".to_owned(), s(&d.palette)),
                            ("description".to_owned(), text_node(&d.description)),
                        ]))
                    },
                )?,
            ),
            (
                "pattern".to_owned(),
                holder_node(
                    &t.pattern,
                    |i| dyn_name("minecraft:trim_pattern", i),
                    |d| {
                        Some(Node::Map(vec![
                            ("asset_id".to_owned(), s(&d.asset)),
                            ("description".to_owned(), text_node(&d.description)),
                            ("decal".to_owned(), Node::Bool(d.decal)),
                        ]))
                    },
                )?,
            ),
        ]),
        ("provides_trim_material", V::TrimMaterial(h)) => holder_node(
            h,
            |i| dyn_name("minecraft:trim_material", i),
            |d| {
                Some(Node::Map(vec![
                    ("palette_id".to_owned(), s(&d.palette)),
                    ("description".to_owned(), text_node(&d.description)),
                ]))
            },
        )?,
        ("jukebox_playable", V::Jukebox(h)) => {
            holder_node(h, |i| dyn_name("minecraft:jukebox_song", i), |_| None)?
        }
        ("instrument", V::Instrument(h)) => {
            holder_node(h, |i| dyn_name("minecraft:instrument", i), instrument)?
        }
        ("painting/variant", V::PaintingVariant(h)) => {
            holder_node(h, |i| dyn_name("minecraft:painting_variant", i), |_| None)?
        }
        ("lodestone_tracker", V::Lodestone(l)) => lodestone(l),
        ("break_sound", V::Sound(sound)) => sound_node(sound)?,
        ("profile", V::Profile(p)) => profile(p),
        ("bees", V::Bees(list)) => Node::List(
            list.iter()
                .map(|b| {
                    Some(Node::Map(vec![
                        (
                            "entity_data".to_owned(),
                            typed_data(&b.entity, &magnetite_data::registries::ENTITY_TYPE)?,
                        ),
                        ("ticks_in_hive".to_owned(), Node::Int(b.ticks_in_hive)),
                        (
                            "min_ticks_in_hive".to_owned(),
                            Node::Int(b.min_ticks_in_hive),
                        ),
                    ]))
                })
                .collect::<Option<Vec<_>>>()?,
        ),
        ("entity_data", V::TypedData(t)) => {
            typed_data(t, &magnetite_data::registries::ENTITY_TYPE)?
        }
        ("block_entity_data", V::TypedData(t)) => {
            typed_data(t, &magnetite_data::registries::BLOCK_ENTITY_TYPE)?
        }
        // These travel as their codec NBT, which hashes the same as the codec value.
        (
            "bucket_entity_data" | "map_decorations" | "debug_stick_state" | "recipes" | "lock"
            | "container_loot",
            V::Nbt(t),
        ) => from_tag(t),
        ("can_place_on" | "can_break", V::AdventurePredicate(list)) => {
            let mut v = list
                .iter()
                .map(block_predicate)
                .collect::<Option<Vec<_>>>()?;
            if v.len() == 1 {
                v.pop()?
            } else {
                Node::List(v)
            }
        }
        ("compostable", V::ResolvableInt(r)) => {
            Node::Map(vec![("layers".to_owned(), resolvable_int(r))])
        }
        ("cooking_fuel" | "brewing_fuel", V::Fuel(f)) => Node::Map(vec![
            (
                if name == "cooking_fuel" {
                    "burn_time"
                } else {
                    "uses"
                }
                .to_owned(),
                resolvable_int(&f.amount),
            ),
            (
                "speed_multiplier".to_owned(),
                resolvable_float(&f.speed_multiplier),
            ),
        ]),
        ("mob_visibility", V::MobVisibility(m)) => mob_visibility(m)?,
        ("pot_decorations", V::PotDecorations(p)) => {
            let mut m = Vec::new();
            for (k, v) in [
                ("back", &p.back),
                ("left", &p.left),
                ("right", &p.right),
                ("front", &p.front),
            ] {
                if let Some(t) = v {
                    put(&mut m, k, template_node(t)?);
                }
            }
            Node::Map(m)
        }
        ("block_state", V::BlockState(list)) => {
            Node::Map(list.iter().map(|(k, v)| (k.clone(), s(v))).collect())
        }
        ("use_remainder" | "sulfur_cube_content", V::ItemTemplate(t)) => template_node(t)?,
        ("sign_text_front" | "sign_text_back", V::Sign(t)) => sign(t)?,
        _ => return None,
    })
}
