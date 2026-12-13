// Oracle cases for the structured and variant component hashes.

use crate::hash::component_hash;
use magnetite_data::registries as r;
use magnetite_nbt::Tag;
use magnetite_protocol::types::*;

fn blk(n: &str) -> i32 {
    r::BLOCK.id(n).unwrap() as i32
}
fn ent(n: &str) -> i32 {
    r::ENTITY_TYPE.id(n).unwrap() as i32
}
fn item(n: &str) -> i32 {
    r::ITEM.id(n).unwrap() as i32
}
fn fx(n: &str) -> i32 {
    r::MOB_EFFECT.id(n).unwrap() as i32
}
fn snd(n: &str) -> SoundEvent {
    Holder::Reference(r::SOUND_EVENT.id(n).unwrap() as i32)
}
fn dynid(reg: &str, n: &str) -> i32 {
    magnetite_data::network::registry(reg)
        .unwrap()
        .id_of(n)
        .unwrap() as i32
}
fn tag(t: &str) -> HolderIdSet {
    HolderIdSet::Tag(t.into())
}
fn txt(s: &str) -> magnetite_text::Component {
    magnetite_text::Component::text(s)
}
fn tagged(entries: &[(&str, Tag)]) -> Tag {
    Tag::Compound(
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect(),
    )
}
fn details(amp: i32, dur: i32, ambient: bool, particles: bool) -> EffectDetails {
    EffectDetails {
        amplifier: amp,
        duration: dur,
        ambient,
        show_particles: particles,
        show_icon: particles,
        hidden: None,
    }
}
fn effect(name: &str, d: EffectDetails) -> StatusEffectInstance {
    StatusEffectInstance {
        effect: fx(name),
        details: d,
    }
}
fn speed_full() -> StatusEffectInstance {
    effect("minecraft:speed", details(1, 200, true, false))
}
fn poison_hidden() -> StatusEffectInstance {
    let mut d = details(0, 0, false, true);
    d.hidden = Some(Box::new(details(0, 100, false, true)));
    effect("minecraft:poison", d)
}
fn equip(slot: i32) -> Equippable {
    Equippable {
        slot,
        equip_sound: None,
        asset_id: None,
        camera_overlay: None,
        allowed_entities: None,
        dispensable: true,
        swappable: true,
        damage_on_hurt: true,
        equip_on_interact: false,
        can_be_sheared: false,
        shearing_sound: None,
    }
}
fn reduction(angle: f32, t: Option<HolderIdSet>, base: f32, factor: f32) -> DamageReduction {
    DamageReduction {
        horizontal_blocking_angle: angle,
        damage_types: t,
        base,
        factor,
    }
}
fn blocks_default() -> BlocksAttacks {
    BlocksAttacks {
        block_delay_seconds: 0.0,
        disable_cooldown_scale: 1.0,
        damage_reductions: vec![reduction(90.0, None, 0.0, 1.0)],
        item_damage: ItemDamageFunction {
            threshold: 1.0,
            base: 0.0,
            factor: 1.0,
        },
        bypassed_by: None,
        block_sound: None,
        disable_sound: None,
    }
}
fn eat_default() -> Consumable {
    Consumable {
        consume_seconds: 1.6,
        animation: 1,
        sound: None,
        has_consume_particles: true,
        effects: vec![],
    }
}
fn kinetic_default() -> KineticWeapon {
    KineticWeapon {
        contact_cooldown_ticks: 10,
        delay_ticks: 0,
        dismount_conditions: None,
        knockback_conditions: None,
        damage_conditions: None,
        forward_movement: 0.0,
        damage_multiplier: 1.0,
        sound: None,
        hit_sound: None,
    }
}
fn cond(max: i32, speed: f32, relative: f32) -> Option<KineticCondition> {
    Some(KineticCondition {
        max_duration_ticks: max,
        min_speed: speed,
        min_relative_speed: relative,
    })
}
fn trim_def(palette: &str, d: &str) -> TrimMaterialDef {
    TrimMaterialDef {
        palette: palette.into(),
        description: txt(d),
    }
}
fn instrument_def(sound: SoundEvent, dmg: i32) -> InstrumentDef {
    InstrumentDef {
        sound,
        use_duration: 7.0,
        range: 256.0,
        durability_damage: dmg,
        description: txt("Horn"),
    }
}
fn partial(name: Option<&str>, id: Option<u128>, props: Vec<Property>) -> ProfileData {
    ProfileData::Partial(PartialProfile {
        name: name.map(str::to_owned),
        id: id.map(uuid::Uuid::from_u128),
        properties: props,
    })
}
fn uid(a: i32, b: i32, c: i32, d: i32) -> u128 {
    (u128::from(a as u32) << 96)
        | (u128::from(b as u32) << 64)
        | (u128::from(c as u32) << 32)
        | u128::from(d as u32)
}
fn prop(n: &str, v: &str, s: Option<&str>) -> Property {
    Property {
        name: n.into(),
        value: v.into(),
        signature: s.map(str::to_owned),
    }
}
fn profile(p: ProfileData, skin: SkinPatch) -> ComponentValue {
    ComponentValue::Profile(ResolvableProfile { profile: p, skin })
}
fn full(a: i32, b: i32, c: i32, d: i32, name: &str, props: Vec<Property>) -> ProfileData {
    ProfileData::Full(GameProfile {
        id: uuid::Uuid::from_u128(uid(a, b, c, d)),
        name: name.into(),
        properties: props,
    })
}
fn bp(blocks: Option<HolderIdSet>) -> BlockPredicate {
    BlockPredicate {
        blocks,
        properties: None,
        nbt: None,
        components: ComponentMatchers::default(),
    }
}
fn pm(name: &str, v: ValueMatcher) -> PropertyMatcher {
    PropertyMatcher {
        name: name.into(),
        value: v,
    }
}
fn range(min: Option<&str>, max: Option<&str>) -> ValueMatcher {
    ValueMatcher::Ranged {
        min: min.map(str::to_owned),
        max: max.map(str::to_owned),
    }
}
fn lines(a: &str, b: &str, c: &str, d: &str) -> SignLines {
    SignLines([txt(a), txt(b), txt(c), txt(d)])
}
fn stack_of(n: &str, count: i32) -> ItemStackTemplate {
    ItemStackTemplate::new(item(n), count)
}
fn rule(b: HolderIdSet, s: Option<f32>, c: Option<bool>) -> ToolRule {
    ToolRule {
        blocks: b,
        speed: s,
        correct_for_drops: c,
    }
}
fn ids(k: &'static str, list: Vec<i32>) -> Vec<(&'static str, ComponentValue)> {
    list.into_iter()
        .map(|i| (k, ComponentValue::VarInt(i)))
        .collect()
}

/// Cases in the order of the ComponentHashDump oracle tool, after its first batch.
fn cases() -> Vec<(&'static str, ComponentValue)> {
    use ComponentValue as V;
    let mut v: Vec<(&'static str, ComponentValue)> = Vec::new();
    v.push((
        "tool",
        V::Tool(Tool {
            rules: vec![
                rule(tag("minecraft:mineable/pickaxe"), Some(8.0), Some(true)),
                rule(
                    HolderIdSet::Ids(vec![blk("minecraft:stone"), blk("minecraft:dirt")]),
                    None,
                    None,
                ),
                rule(
                    HolderIdSet::Ids(vec![blk("minecraft:cobweb")]),
                    None,
                    Some(false),
                ),
            ],
            default_mining_speed: 2.0,
            damage_per_block: 2,
            can_destroy_blocks_in_creative: false,
        }),
    ));
    v.push((
        "tool",
        V::Tool(Tool {
            rules: vec![],
            default_mining_speed: 1.0,
            damage_per_block: 1,
            can_destroy_blocks_in_creative: true,
        }),
    ));
    for (d, s) in [(2, 5.0), (1, 0.0)] {
        v.push((
            "weapon",
            V::Weapon(Weapon {
                item_damage_per_attack: d,
                disable_blocking_for_seconds: s,
            }),
        ));
    }
    for a in [
        [1.0, 4.0, 0.5, 6.0, 0.2, 1.5],
        [0.0, 3.0, 0.0, 5.0, 0.3, 1.0],
    ] {
        v.push((
            "attack_range",
            V::AttackRange(AttackRange {
                min_reach: a[0],
                max_reach: a[1],
                min_creative_reach: a[2],
                max_creative_reach: a[3],
                hitbox_margin: a[4],
                mob_factor: a[5],
            }),
        ));
    }
    v.push((
        "equippable",
        V::Equippable(Equippable {
            equip_sound: Some(snd("minecraft:item.armor.equip_iron")),
            asset_id: Some("minecraft:iron".into()),
            camera_overlay: Some("minecraft:misc/pumpkinblur".into()),
            allowed_entities: Some(HolderIdSet::Ids(vec![
                ent("minecraft:horse"),
                ent("minecraft:donkey"),
            ])),
            dispensable: false,
            swappable: false,
            damage_on_hurt: false,
            equip_on_interact: true,
            can_be_sheared: true,
            shearing_sound: Some(snd("minecraft:entity.sheep.shear")),
            ..equip(4)
        }),
    ));
    v.push((
        "equippable",
        V::Equippable(Equippable {
            allowed_entities: Some(HolderIdSet::Ids(vec![ent("minecraft:horse")])),
            ..equip(6)
        }),
    ));
    v.push((
        "equippable",
        V::Equippable(Equippable {
            allowed_entities: Some(tag("minecraft:can_wear_horse_armor")),
            equip_sound: Some(Holder::Direct(SoundDef {
                id: "minecraft:custom".into(),
                fixed_range: Some(8.0),
            })),
            ..equip(5)
        }),
    ));
    v.push(("equippable", V::Equippable(equip(3))));
    v.push((
        "equippable",
        V::Equippable(Equippable {
            equip_sound: Some(snd("minecraft:item.armor.equip_generic")),
            shearing_sound: Some(snd("minecraft:item.shears.snip")),
            ..equip(7)
        }),
    ));
    v.push((
        "consumable",
        V::Consumable(Consumable {
            consume_seconds: 2.0,
            animation: 2,
            sound: Some(snd("minecraft:entity.generic.drink")),
            has_consume_particles: false,
            effects: vec![
                ConsumeEffect::ApplyEffects {
                    effects: vec![speed_full(), poison_hidden()],
                    probability: 0.5,
                },
                ConsumeEffect::RemoveEffects(HolderIdSet::Ids(vec![fx("minecraft:poison")])),
                ConsumeEffect::RemoveEffects(HolderIdSet::Ids(vec![
                    fx("minecraft:poison"),
                    fx("minecraft:speed"),
                ])),
                ConsumeEffect::ClearAllEffects,
                ConsumeEffect::TeleportRandomly {
                    diameter: 8.0,
                    directional_particles: false,
                },
                ConsumeEffect::TeleportRandomly {
                    diameter: 16.0,
                    directional_particles: true,
                },
                ConsumeEffect::PlaySound(snd("minecraft:entity.generic.eat")),
            ],
        }),
    ));
    let eat = eat_default();
    v.push(("consumable", V::Consumable(eat.clone())));
    v.push((
        "consumable",
        V::Consumable(Consumable {
            animation: 11,
            effects: vec![ConsumeEffect::ApplyEffects {
                effects: vec![effect("minecraft:speed", details(0, 0, false, true))],
                probability: 1.0,
            }],
            ..eat
        }),
    ));
    v.push((
        "death_protection",
        V::DeathProtection(vec![
            ConsumeEffect::ClearAllEffects,
            ConsumeEffect::ApplyEffects {
                effects: vec![speed_full()],
                probability: 1.0,
            },
        ]),
    ));
    v.push(("death_protection", V::DeathProtection(vec![])));
    let dmg = |n: &str| dynid("minecraft:damage_type", n);
    v.push((
        "blocks_attacks",
        V::BlocksAttacks(BlocksAttacks {
            block_delay_seconds: 0.5,
            disable_cooldown_scale: 2.0,
            damage_reductions: vec![
                reduction(45.0, Some(tag("minecraft:is_fire")), 1.0, 0.5),
                reduction(90.0, None, 0.0, 1.0),
                reduction(
                    90.0,
                    Some(HolderIdSet::Ids(vec![
                        dmg("minecraft:arrow"),
                        dmg("minecraft:cactus"),
                    ])),
                    2.0,
                    0.0,
                ),
            ],
            item_damage: ItemDamageFunction {
                threshold: 2.0,
                base: 1.0,
                factor: 0.5,
            },
            bypassed_by: Some(tag("minecraft:bypasses_armor")),
            block_sound: Some(snd("minecraft:item.shield.block")),
            disable_sound: Some(snd("minecraft:item.shield.break")),
        }),
    ));
    v.push(("blocks_attacks", V::BlocksAttacks(blocks_default())));
    v.push((
        "blocks_attacks",
        V::BlocksAttacks(BlocksAttacks {
            damage_reductions: vec![],
            bypassed_by: Some(HolderIdSet::Ids(vec![dmg("minecraft:arrow")])),
            ..blocks_default()
        }),
    ));
    v.push((
        "piercing_weapon",
        V::PiercingWeapon(PiercingWeapon {
            deals_knockback: false,
            dismounts: true,
            sound: Some(snd("minecraft:item.trident.throw")),
            hit_sound: Some(snd("minecraft:item.trident.hit")),
        }),
    ));
    v.push((
        "piercing_weapon",
        V::PiercingWeapon(PiercingWeapon {
            deals_knockback: true,
            dismounts: false,
            sound: None,
            hit_sound: None,
        }),
    ));
    v.push((
        "kinetic_weapon",
        V::KineticWeapon(KineticWeapon {
            contact_cooldown_ticks: 5,
            delay_ticks: 2,
            dismount_conditions: cond(10, 1.0, 2.0),
            knockback_conditions: cond(5, 0.0, 0.0),
            damage_conditions: cond(3, 0.5, 0.0),
            forward_movement: 0.5,
            damage_multiplier: 2.0,
            sound: Some(snd("minecraft:item.trident.throw")),
            hit_sound: Some(snd("minecraft:item.trident.hit")),
        }),
    ));
    v.push(("kinetic_weapon", V::KineticWeapon(kinetic_default())));
    for (name, kind, duration) in [
        ("attack_animation", 2, 10),
        ("attack_animation", 1, 6),
        ("interact_animation", 0, 6),
        ("interact_animation", 1, 6),
    ] {
        v.push((name, V::Swing(SwingAnimation { kind, duration })));
    }
    for (a, b, c) in [(true, false, 0.5), (false, true, 0.2)] {
        v.push((
            "use_effects",
            V::UseEffects(UseEffects {
                can_sprint: a,
                interact_vibrations: b,
                speed_multiplier: c,
            }),
        ));
    }
    let outer = details(2, 7, false, true);
    let potion = |p: Option<&str>, effects| {
        V::PotionContents(PotionContents {
            potion: p.map(|n| VarInt(r::POTION.id(n).unwrap() as i32)),
            custom_color: None,
            custom_effects: effects,
            custom_name: None,
        })
    };
    v.push((
        "potion_contents",
        potion(
            Some("minecraft:swiftness"),
            vec![speed_full(), effect("minecraft:poison", outer)],
        ),
    ));
    v.push((
        "potion_contents",
        potion(
            None,
            vec![effect("minecraft:speed", details(0, 0, false, true))],
        ),
    ));
    v.push(("potion_contents", potion(None, vec![])));
    let mat = |n: &str| Holder::Reference(dynid("minecraft:trim_material", n));
    let pat = |n: &str| Holder::Reference(dynid("minecraft:trim_pattern", n));
    let pat_def = |d: magnetite_text::Component, decal| {
        Holder::Direct(TrimPatternDef {
            asset: "minecraft:custom".into(),
            description: d,
            decal,
        })
    };
    let trim = |material, pattern| V::Trim(Box::new(ArmorTrim { material, pattern }));
    v.push((
        "trim",
        trim(mat("minecraft:amethyst"), pat("minecraft:sentry")),
    ));
    v.push((
        "trim",
        trim(
            Holder::Direct(trim_def("minecraft:custom", "Mat")),
            pat_def(txt("Pat"), true),
        ),
    ));
    v.push((
        "trim",
        trim(
            mat("minecraft:copper"),
            pat_def(
                magnetite_text::Component::from_json_str(r#"{"text":"P","color":"red"}"#),
                false,
            ),
        ),
    ));
    v.push((
        "provides_trim_material",
        V::TrimMaterial(mat("minecraft:diamond")),
    ));
    v.push((
        "provides_trim_material",
        V::TrimMaterial(Holder::Direct(trim_def("minecraft:custom", "Mat"))),
    ));
    v.push((
        "jukebox_playable",
        V::Jukebox(Holder::Reference(dynid(
            "minecraft:jukebox_song",
            "minecraft:cat",
        ))),
    ));
    v.push((
        "instrument",
        V::Instrument(Holder::Reference(dynid(
            "minecraft:instrument",
            "minecraft:ponder_goat_horn",
        ))),
    ));
    v.push((
        "instrument",
        V::Instrument(Holder::Direct(instrument_def(
            snd("minecraft:item.goat_horn.sound.0"),
            0,
        ))),
    ));
    v.push((
        "instrument",
        V::Instrument(Holder::Direct(instrument_def(
            Holder::Direct(SoundDef {
                id: "minecraft:x".into(),
                fixed_range: None,
            }),
            3,
        ))),
    ));
    v.push((
        "lodestone_tracker",
        V::Lodestone(LodestoneTracker {
            target: Some(GlobalPos {
                dimension: "minecraft:overworld".into(),
                pos: BlockPos { x: 1, y: 64, z: -3 },
            }),
            tracked: false,
        }),
    ));
    v.push((
        "lodestone_tracker",
        V::Lodestone(LodestoneTracker {
            target: None,
            tracked: true,
        }),
    ));
    v.push(("break_sound", V::Sound(snd("minecraft:block.stone.break"))));
    for fixed_range in [Some(16.0), None] {
        v.push((
            "break_sound",
            V::Sound(Holder::Direct(SoundDef {
                id: "minecraft:custom".into(),
                fixed_range,
            })),
        ));
    }
    v.push((
        "painting/variant",
        V::PaintingVariant(Holder::Reference(dynid(
            "minecraft:painting_variant",
            "minecraft:kebab",
        ))),
    ));
    let skin = SkinPatch::default();
    v.push((
        "profile",
        profile(partial(Some("Steve"), None, vec![]), skin.clone()),
    ));
    let full_skin = SkinPatch {
        body: Some("minecraft:foo".into()),
        cape: Some("minecraft:bar".into()),
        elytra: Some("minecraft:baz".into()),
        slim: Some(true),
    };
    let props = vec![prop("textures", "v", Some("s")), prop("a", "b", None)];
    v.push((
        "profile",
        profile(full(1, 2, 3, 4, "Steve", props), full_skin),
    ));
    v.push((
        "profile",
        profile(
            full(1, 2, 3, -4, "Steve", vec![]),
            SkinPatch {
                slim: Some(false),
                ..skin.clone()
            },
        ),
    ));
    v.push((
        "profile",
        profile(partial(None, Some(uid(1, 2, 3, 4)), vec![]), skin.clone()),
    ));
    v.push((
        "profile",
        profile(
            partial(Some("Alex"), None, vec![prop("t", "v", None)]),
            skin.clone(),
        ),
    ));
    v.push((
        "profile",
        profile(full(5, 6, 7, 8, "Alex", vec![]), skin.clone()),
    ));
    v.push((
        "profile",
        profile(
            partial(None, None, vec![prop("t", "v", None)]),
            SkinPatch {
                body: Some("minecraft:foo".into()),
                ..skin.clone()
            },
        ),
    ));
    v.push(("profile", profile(partial(None, None, vec![]), skin)));
    let s = |x: &str| Tag::String(x.into());
    let data = |kind: i32, entries: &[(&str, Tag)]| TypedEntityData {
        kind,
        tag: tagged(entries),
    };
    let bee = ent("minecraft:bee");
    v.push((
        "bees",
        V::Bees(vec![
            BeeOccupant {
                entity: data(bee, &[("CustomName", s("x"))]),
                ticks_in_hive: 10,
                min_ticks_in_hive: 20,
            },
            BeeOccupant {
                entity: data(bee, &[]),
                ticks_in_hive: 0,
                min_ticks_in_hive: 600,
            },
        ]),
    ));
    let pig = ent("minecraft:pig");
    v.push((
        "entity_data",
        V::TypedData(data(
            pig,
            &[("CustomName", s("x")), ("Sub", tagged(&[("a", s("b"))]))],
        )),
    ));
    v.push((
        "entity_data",
        V::TypedData(data(pig, &[("Health", Tag::Byte(5))])),
    ));
    v.push((
        "entity_data",
        V::TypedData(data(pig, &[("Flag", Tag::Byte(1))])),
    ));
    v.push((
        "entity_data",
        V::TypedData(data(pig, &[("Health", Tag::Float(5.5))])),
    ));
    v.push((
        "block_entity_data",
        V::TypedData(data(
            r::BLOCK_ENTITY_TYPE.id("minecraft:chest").unwrap() as i32,
            &[("Lock", s("k"))],
        )),
    ));
    v.push(("bucket_entity_data", V::Nbt(tagged(&[("a", s("b"))]))));
    v.push(("intangible_projectile", V::Unit));
    v.push(("waxed", V::Unit));
    let stone = HolderIdSet::Ids(vec![blk("minecraft:stone")]);
    v.push((
        "can_place_on",
        V::AdventurePredicate(vec![bp(Some(stone.clone()))]),
    ));
    let logs = tag("minecraft:logs");
    v.push((
        "can_place_on",
        V::AdventurePredicate(vec![
            bp(Some(HolderIdSet::Ids(vec![
                blk("minecraft:stone"),
                blk("minecraft:dirt"),
            ]))),
            BlockPredicate {
                properties: Some(vec![
                    pm("axis", ValueMatcher::Exact("y".into())),
                    pm("age", range(Some("1"), Some("3"))),
                    pm("lit", range(Some("0"), None)),
                ]),
                ..bp(Some(logs.clone()))
            },
            BlockPredicate {
                nbt: Some(tagged(&[("a", Tag::Byte(1))])),
                ..bp(None)
            },
            bp(None),
        ]),
    ));
    v.push(("can_break", V::AdventurePredicate(vec![bp(Some(logs))])));
    v.push((
        "can_break",
        V::AdventurePredicate(vec![BlockPredicate {
            nbt: Some(tagged(&[("a", Tag::Byte(1)), ("b", s("x"))])),
            properties: Some(vec![pm("facing", ValueMatcher::Exact("north".into()))]),
            ..bp(None)
        }]),
    ));
    let comp = TypedComponent::named;
    v.push((
        "can_break",
        V::AdventurePredicate(vec![BlockPredicate {
            components: ComponentMatchers {
                exact: vec![
                    comp("damage", V::VarInt(5)),
                    comp("custom_name", V::Text(txt("Hi"))),
                ],
                partial: vec![],
            },
            ..bp(Some(stone))
        }]),
    ));
    v.push(("compostable", V::ResolvableInt(ResolvableInt::Constant(1))));
    v.push((
        "compostable",
        V::ResolvableInt(ResolvableInt::Reference("minecraft:foo".into())),
    ));
    v.push((
        "cooking_fuel",
        V::Fuel(FuelProperties {
            amount: ResolvableInt::Constant(200),
            speed_multiplier: ResolvableFloat::Constant(1.5),
        }),
    ));
    v.push((
        "cooking_fuel",
        V::Fuel(FuelProperties {
            amount: ResolvableInt::Reference("minecraft:foo".into()),
            speed_multiplier: ResolvableFloat::Reference("minecraft:bar".into()),
        }),
    ));
    v.push((
        "brewing_fuel",
        V::Fuel(FuelProperties {
            amount: ResolvableInt::Constant(3),
            speed_multiplier: ResolvableFloat::Constant(2.0),
        }),
    ));
    v.push((
        "mob_visibility",
        V::MobVisibility(MobVisibility {
            entity_types: HolderIdSet::Ids(vec![ent("minecraft:zombie")]),
            visibility: 0.5,
        }),
    ));
    v.push((
        "mob_visibility",
        V::MobVisibility(MobVisibility {
            entity_types: HolderIdSet::Ids(vec![ent("minecraft:zombie"), ent("minecraft:husk")]),
            visibility: 0.0,
        }),
    ));
    v.push((
        "pot_decorations",
        V::PotDecorations(PotDecorations {
            back: Some(stack_of("minecraft:brick", 1)),
            left: Some(stack_of("minecraft:stone", 2)),
            right: None,
            front: None,
        }),
    ));
    v.push((
        "pot_decorations",
        V::PotDecorations(PotDecorations::default()),
    ));
    v.push((
        "block_state",
        V::BlockState(vec![
            ("lit".into(), "true".into()),
            ("facing".into(), "north".into()),
        ]),
    ));
    v.push((
        "use_remainder",
        V::ItemTemplate(stack_of("minecraft:bucket", 1)),
    ));
    v.push((
        "use_remainder",
        V::ItemTemplate(stack_of("minecraft:bucket", 2)),
    ));
    v.push((
        "sulfur_cube_content",
        V::ItemTemplate(stack_of("minecraft:stone", 1)),
    ));
    let red = magnetite_text::Component::from_json_str(r#"{"text":"b","color":"red"}"#);
    v.push((
        "sign_text_front",
        V::Sign(Box::new(SignText {
            messages: SignLines([txt("a"), red, txt(""), txt("")]),
            filtered: Some(lines("c", "d", "e", "f")),
            color: 14,
            glowing: true,
        })),
    ));
    for (first, color) in [("", 15), ("x", 15)] {
        v.push((
            "sign_text_back",
            V::Sign(Box::new(SignText {
                messages: lines(first, "", "", ""),
                filtered: None,
                color,
                glowing: false,
            })),
        ));
    }
    v.push(("villager_food", V::VarInt(3)));
    v.push(("ominous_bottle_amplifier", V::VarInt(3)));
    v.extend(ids("dye", (0..16).collect()));
    for k in [
        "base_color",
        "wolf/collar",
        "cat/collar",
        "sheep/color",
        "shulker/color",
        "cushion/color",
        "tropical_fish/base_color",
        "tropical_fish/pattern_color",
    ] {
        v.push((k, V::VarInt(14)));
    }
    for n in ["minecraft:plains", "minecraft:swamp"] {
        v.push((
            "villager/variant",
            V::VarInt(r::VILLAGER_TYPE.id(n).unwrap() as i32),
        ));
    }
    v.push(("damage_type", V::VarInt(dmg("minecraft:cactus"))));
    v.push((
        "block_transformer",
        V::VarInt(dynid("minecraft:block_transformer", "minecraft:axe")),
    ));
    v.push((
        "provides_pottery_pattern",
        V::VarInt(dynid("minecraft:decorated_pot_pattern", "minecraft:archer")),
    ));
    for (k, reg, n) in [
        ("wolf/variant", "wolf_variant", "minecraft:ashen"),
        ("wolf/variant", "wolf_variant", "minecraft:black"),
        (
            "wolf/sound_variant",
            "wolf_sound_variant",
            "minecraft:angry",
        ),
        ("pig/variant", "pig_variant", "minecraft:cold"),
        ("pig/sound_variant", "pig_sound_variant", "minecraft:mini"),
        ("frog/variant", "frog_variant", "minecraft:warm"),
        ("cat/variant", "cat_variant", "minecraft:calico"),
        ("cat/sound_variant", "cat_sound_variant", "minecraft:royal"),
        ("cow/variant", "cow_variant", "minecraft:warm"),
        ("cow/sound_variant", "cow_sound_variant", "minecraft:moody"),
        ("chicken/variant", "chicken_variant", "minecraft:cold"),
        (
            "chicken/sound_variant",
            "chicken_sound_variant",
            "minecraft:picky",
        ),
        (
            "zombie_nautilus/variant",
            "zombie_nautilus_variant",
            "minecraft:warm",
        ),
    ] {
        v.push((k, V::VarInt(dynid(&format!("minecraft:{reg}"), n))));
    }
    v.extend(ids("fox/variant", (0..2).collect()));
    v.extend(ids("salmon/size", (0..3).collect()));
    v.extend(ids("parrot/variant", (0..5).collect()));
    let tropical = (0..6).map(|i| i << 8).chain((0..6).map(|i| 1 | (i << 8)));
    v.extend(ids("tropical_fish/pattern", tropical.collect()));
    v.extend(ids("mooshroom/variant", (0..2).collect()));
    v.extend(ids("rabbit/variant", vec![0, 1, 2, 3, 4, 5, 99]));
    v.extend(ids("horse/variant", (0..7).collect()));
    v.extend(ids("llama/variant", (0..4).collect()));
    v.extend(ids("axolotl/variant", (0..5).collect()));
    let banner = |n: &str| dynid("minecraft:banner_pattern", n);
    v.push((
        "provides_banner_patterns",
        V::HolderSet(HolderIdSet::Ids(vec![
            banner("minecraft:stripe_top"),
            banner("minecraft:border"),
        ])),
    ));
    v.push((
        "provides_banner_patterns",
        V::HolderSet(HolderIdSet::Ids(vec![banner("minecraft:border")])),
    ));
    v.push((
        "repairable",
        V::HolderSet(HolderIdSet::Ids(vec![item("minecraft:stone")])),
    ));
    let hidden_cases = [
        details(1, 0, false, true),
        details(0, 0, true, true),
        details(0, 0, false, false),
        details(0, 100, false, true),
        details(1, 100, false, true),
        {
            let mut mid = details(0, 0, false, true);
            mid.hidden = Some(Box::new(details(0, 5, false, true)));
            mid
        },
    ];
    for (i, hidden) in hidden_cases.into_iter().enumerate() {
        let mut outer = details(0, 1001 + i as i32, false, true);
        outer.hidden = Some(Box::new(hidden));
        v.push((
            "consumable",
            V::Consumable(Consumable {
                effects: vec![ConsumeEffect::ApplyEffects {
                    effects: vec![effect("minecraft:poison", outer)],
                    probability: 1.0,
                }],
                ..eat_default()
            }),
        ));
    }
    let page = |raw: &str, filtered: Option<&str>| Filterable {
        raw: raw.to_owned(),
        filtered: filtered.map(str::to_owned),
    };
    v.push((
        "writable_book_content",
        V::WritableBook(vec![page("a", None), page("b", Some("c"))]),
    ));
    v.push(("writable_book_content", V::WritableBook(vec![])));
    let text_page = |raw: &str, filtered: Option<&str>| Filterable {
        raw: txt(raw),
        filtered: filtered.map(txt),
    };
    v.push((
        "written_book_content",
        V::WrittenBook(WrittenBookContent {
            title: page("T", Some("F")),
            author: "A".into(),
            generation: 0,
            pages: vec![text_page("p1", Some("q1")), text_page("p2", None)],
            resolved: true,
        }),
    ));
    v
}

/// Hashes of every case from the ComponentHashDump oracle tool.
const EXPECTED: [i32; 188] = [
    1500154223,
    937295970,
    -760804091,
    -982207288,
    -1905408692,
    -982207288,
    489520837,
    -1704504361,
    -912854351,
    -1836964775,
    -2065772168,
    -1667170346,
    -982207288,
    -1635745894,
    1025170164,
    -982207288,
    218096358,
    -982207288,
    1079519638,
    -788780860,
    -982207288,
    -1221992963,
    -982207288,
    -2140542379,
    -982207288,
    -178357229,
    -982207288,
    1668803792,
    -982207288,
    741608312,
    1689985785,
    -982207288,
    1841384881,
    -121027501,
    -1616066342,
    58140582,
    2038506100,
    1177062469,
    -1123313158,
    -710144941,
    -1976306696,
    -1499562110,
    -982207288,
    -1771900383,
    723186957,
    1912886100,
    -670067346,
    -89649256,
    -1238366084,
    1185584909,
    993081521,
    1697910533,
    557343793,
    727690716,
    -982207288,
    1151391990,
    591897693,
    1118578353,
    1570491935,
    585512847,
    1615896135,
    -924488023,
    -982207288,
    -982207288,
    -1161294463,
    1715798501,
    -1042507779,
    972765439,
    -1716650037,
    1290316976,
    127744152,
    -1393125704,
    764405155,
    1753370380,
    -407642323,
    -1368311343,
    1025121497,
    -982207288,
    1069123732,
    -943539315,
    613329978,
    725422587,
    -898993888,
    -1664332830,
    889133381,
    18785838,
    -499649379,
    1286006417,
    1688618917,
    1360471274,
    -2058146727,
    859293513,
    -1201809287,
    -906736439,
    -727074367,
    1511833517,
    -458829651,
    484716633,
    199633461,
    -541737949,
    -637036447,
    -1939582294,
    1821130656,
    -1939582294,
    -1939582294,
    -1939582294,
    -1939582294,
    -1939582294,
    -1939582294,
    -1939582294,
    -1939582294,
    -459207864,
    -1540095194,
    307142596,
    1940274451,
    1295461818,
    699442439,
    1542049708,
    -731938142,
    38375946,
    -449486635,
    -74576610,
    -1768350977,
    1746426940,
    -74576610,
    -1242310052,
    38375946,
    410346763,
    -74576610,
    -1939582294,
    -1511535024,
    -159711913,
    -705370973,
    -886537313,
    1784290859,
    199633461,
    -637036447,
    -983167813,
    -727074367,
    -474873657,
    2123295629,
    771489915,
    -380780659,
    -1619675906,
    1219429958,
    550842251,
    -510228661,
    1461140459,
    50225210,
    312926869,
    1395160473,
    -1939582294,
    -541737949,
    -541737949,
    1286006417,
    1821130656,
    839632132,
    -2034434383,
    359467842,
    1619861300,
    1286006417,
    1294579017,
    -1361239355,
    -541737949,
    1821130656,
    -727074367,
    -337512376,
    1294579017,
    1286006417,
    -541737949,
    -727074367,
    1962468702,
    1806917809,
    -2034434383,
    -458829651,
    199633461,
    2117537373,
    575158561,
    -75597982,
    -599754572,
    -1286911127,
    -1165598284,
    1854466951,
    -1727013263,
    -783701346,
    554552140,
    -982207288,
    -2084435537,
];

#[test]
fn structured_and_variant_components_match_vanilla() {
    let cases = cases();
    assert_eq!(cases.len(), EXPECTED.len());
    let mut bad = Vec::new();
    for (i, ((name, value), want)) in cases.iter().zip(EXPECTED).enumerate() {
        let kind = r::DATA_COMPONENT_TYPE.id(name).unwrap() as i32;
        if component_hash(kind, value) != Some(want) {
            bad.push(format!("{i} {name}"));
        }
    }
    assert!(bad.is_empty(), "mismatched cases {bad:?}");
}

// Every other component kind a stack can carry, from the same oracle tool.
#[test]
fn remaining_component_kinds_match_vanilla() {
    use ComponentValue as V;
    use magnetite_text::NamedColor;
    let ench = |n: &str, l: i32| EnchantmentLevel {
        enchantment: dynid("minecraft:enchantment", n),
        level: l,
    };
    let red = |t: &str| txt(t).color(NamedColor::Red);
    let st = |v: &str| Tag::String(v.into());
    let cases: Vec<(&str, ComponentValue, i32)> = vec![
        (
            "enchantments",
            V::Enchantments(vec![ench("minecraft:sharpness", 3)]),
            1442282429,
        ),
        (
            "stored_enchantments",
            V::Enchantments(vec![
                ench("minecraft:mending", 1),
                ench("minecraft:unbreaking", 3),
            ]),
            308493280,
        ),
        (
            "charged_projectiles",
            V::TemplateList(vec![
                ItemStackTemplate::new(item("minecraft:arrow"), 1),
                ItemStackTemplate::new(item("minecraft:firework_rocket"), 2),
            ]),
            902030762,
        ),
        (
            "container_loot",
            V::Nbt(tagged(&[
                ("loot_table", st("minecraft:chests/simple_dungeon")),
                ("seed", Tag::Long(5)),
            ])),
            33155076,
        ),
        (
            "container_loot",
            V::Nbt(tagged(&[(
                "loot_table",
                st("minecraft:chests/simple_dungeon"),
            )])),
            -2040272502,
        ),
        (
            "custom_data",
            V::Nbt(tagged(&[
                ("a", Tag::Int(1)),
                ("b", st("x")),
                ("d", Tag::Byte(1)),
                ("e", Tag::IntArray(vec![1, 2])),
                ("f", tagged(&[("g", Tag::Double(2.5))])),
            ])),
            -2004367008,
        ),
        (
            "debug_stick_state",
            V::Nbt(tagged(&[
                ("minecraft:oak_stairs", st("facing")),
                ("minecraft:lever", st("powered")),
            ])),
            -1960803757,
        ),
        ("dyed_color", V::Int(16711680), 603347239),
        ("glider", V::Unit, -982207288),
        ("unbreakable", V::Unit, -982207288),
        (
            "item_model",
            V::Ident("minecraft:stick".into()),
            -1153337500,
        ),
        (
            "tooltip_style",
            V::Ident("minecraft:fancy".into()),
            -1403952026,
        ),
        ("item_name", V::Text(txt("Name")), 1193500593),
        ("item_name", V::Text(red("N")), -1717248409),
        (
            "lock",
            V::Nbt(tagged(&[("items", st("minecraft:stick"))])),
            791108361,
        ),
        (
            "lock",
            V::Nbt(tagged(&[
                (
                    "items",
                    Tag::List(vec![st("minecraft:stick"), st("minecraft:stone")]),
                ),
                (
                    "count",
                    tagged(&[("min", Tag::Int(1)), ("max", Tag::Int(3))]),
                ),
            ])),
            -1949969156,
        ),
        ("lore", V::Lore(vec![txt("a"), red("b")]), 441637779),
        (
            "map_decorations",
            V::Nbt(tagged(&[(
                "x1",
                tagged(&[
                    ("type", st("minecraft:red_x")),
                    ("x", Tag::Double(1.5)),
                    ("z", Tag::Double(-2.0)),
                    ("rotation", Tag::Float(90.0)),
                ]),
            )])),
            2115118246,
        ),
        ("map_id", V::VarInt(7), -1726626450),
        ("max_damage", V::VarInt(100), -2018244805),
        ("max_stack_size", V::VarInt(16), 1769065625),
        ("potion_duration_scale", V::Float(0.25), -1754288493),
        (
            "recipes",
            V::Nbt(Tag::List(vec![
                st("minecraft:stick"),
                st("minecraft:torch"),
            ])),
            1090949723,
        ),
    ];
    let mut bad = Vec::new();
    for (name, value, want) in &cases {
        let kind = r::DATA_COMPONENT_TYPE.id(name).unwrap() as i32;
        let got = component_hash(kind, value);
        if got != Some(*want) {
            bad.push(format!("{name} {got:?} want {want}"));
        }
    }
    assert!(bad.is_empty(), "mismatched {bad:?}");
}

// A dispense behavior id hashes as its plain string, the same as an item model id.
#[test]
fn dispense_behavior_hashes_as_its_codec_value() {
    let kind = r::DATA_COMPONENT_TYPE
        .id("minecraft:dispense_behavior")
        .unwrap() as i32;
    let by_id = ComponentValue::Nbt(Tag::String("minecraft:stick".into()));
    assert_eq!(component_hash(kind, &by_id), Some(-1153337500));
    let inline = ComponentValue::Nbt(Tag::List(Vec::new()));
    assert!(component_hash(kind, &inline).is_some());
}
