// Entity metadata packets.

use crate::samples::Sample;
pub use crate::types::DataValue;
use crate::types::{
    BlockPos, GameProfile, GlobalPos, Holder, ItemStack, ItemStackTemplate, MetaValue, PaintingDef,
    PartialProfile, Particle, ParticleOptions, PositionSource, ProfileData, ResolvableProfile,
    SkinPatch, VillagerData,
};
use crate::{Decode, DecodeResult, Encode, packet, read_varint, write_varint};
use magnetite_data::packets::play::clientbound as cb;
use magnetite_text::Component;
use uuid::Uuid;

/// Entity metadata update.
#[derive(Debug, Clone, PartialEq)]
pub struct SetEntityData {
    /// Entity id.
    pub id: i32,
    pub values: Vec<DataValue>,
}
packet!(SetEntityData, Play, Clientbound, cb::SET_ENTITY_DATA);

impl Encode for SetEntityData {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.id);
        self.values.iter().for_each(|v| v.encode(w));
        w.push(0xFF);
    }
}

impl Decode for SetEntityData {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let id = read_varint(r)?;
        let mut values = Vec::new();
        loop {
            let index = u8::decode(r)?;
            if index == 0xFF {
                break;
            }
            values.push(DataValue::decode_after_index(index, r)?);
        }
        Ok(Self { id, values })
    }
}

fn dv(index: u8, value: MetaValue) -> DataValue {
    DataValue { index, value }
}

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

/// One particle of every type that carries options.
pub(crate) fn option_particles() -> Vec<Particle> {
    use ParticleOptions as O;
    let stone = magnetite_data::blocks::default_state("minecraft:stone").unwrap() as i32;
    let mut item = ItemStackTemplate::new(
        reg(&magnetite_data::registries::ITEM, "minecraft:diamond"),
        1,
    );
    item.components.removed.push(reg(
        &magnetite_data::registries::DATA_COMPONENT_TYPE,
        "minecraft:lore",
    ));
    vec![
        Particle::named("minecraft:block", O::BlockState(stone)),
        Particle::named("minecraft:block_marker", O::BlockState(stone)),
        Particle::named("minecraft:falling_dust", O::BlockState(stone)),
        Particle::named("minecraft:dust_pillar", O::BlockState(stone)),
        Particle::named("minecraft:block_crumble", O::BlockState(stone)),
        Particle::named(
            "minecraft:dust",
            O::Dust {
                color: 0xFF0000,
                scale: 1.5,
            },
        ),
        Particle::named(
            "minecraft:dust_color_transition",
            O::DustTransition {
                from: 0xFF0000,
                to: 0x0000FF,
                scale: 1.0,
            },
        ),
        Particle::named(
            "minecraft:effect",
            O::Spell {
                color: 0x336699,
                power: 0.5,
            },
        ),
        Particle::named(
            "minecraft:instant_effect",
            O::Spell {
                color: 0x996633,
                power: 1.0,
            },
        ),
        Particle::named("minecraft:entity_effect", O::Color(0x80FF8040u32 as i32)),
        Particle::named("minecraft:tinted_leaves", O::Color(0xFF00AA00u32 as i32)),
        Particle::named("minecraft:flash", O::Color(0xFFFFFFFFu32 as i32)),
        Particle::named("minecraft:geyser", O::Geyser(12)),
        Particle::named("minecraft:geyser_plume", O::Geyser(7)),
        Particle::named(
            "minecraft:geyser_base",
            O::GeyserBase {
                water_blocks: 5,
                burst_impulse_base: 0.25,
            },
        ),
        Particle::named(
            "minecraft:geyser_poof",
            O::GeyserBase {
                water_blocks: 3,
                burst_impulse_base: 0.75,
            },
        ),
        Particle::named("minecraft:dragon_breath", O::Power(0.75)),
        Particle::named("minecraft:item", O::Item(item)),
        Particle::named("minecraft:sculk_charge", O::SculkCharge(1.25)),
        Particle::named("minecraft:shriek", O::Shriek(20)),
        Particle::named(
            "minecraft:trail",
            O::Trail {
                x: 1.5,
                y: 64.0,
                z: -3.25,
                color: 0xFFAA00,
                duration: 40,
            },
        ),
        Particle::named(
            "minecraft:vibration",
            O::Vibration {
                source: PositionSource::Block(BlockPos {
                    x: 10,
                    y: 64,
                    z: -20,
                }),
                arrival_ticks: 12,
            },
        ),
        Particle::named(
            "minecraft:vibration",
            O::Vibration {
                source: PositionSource::Entity {
                    id: 77,
                    y_offset: 1.5,
                },
                arrival_ticks: 8,
            },
        ),
        Particle::named("minecraft:heart", O::None),
    ]
}

pub(crate) fn samples(out: &mut Vec<Sample>) {
    use crate::samples::add;
    use MetaValue as M;
    let item = |n: &str| reg(&magnetite_data::registries::ITEM, n);
    let stone = magnetite_data::blocks::default_state("minecraft:stone").unwrap() as i32;
    let profile = ResolvableProfile {
        profile: ProfileData::Full(GameProfile {
            id: Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0),
            name: "Steve".into(),
            properties: vec![],
        }),
        skin: SkinPatch::default(),
    };

    add(
        out,
        "play/set_entity_data",
        SetEntityData {
            id: 7,
            values: vec![
                dv(0, M::Byte(0x20)),
                dv(1, M::Int(300)),
                dv(8, M::Float(20.0)),
            ],
        },
    );
    add(
        out,
        "play/set_entity_data_empty",
        SetEntityData {
            id: 1,
            values: vec![],
        },
    );

    // Serializers 0 to 15.
    add(
        out,
        "play/set_entity_data_basic",
        SetEntityData {
            id: 100,
            values: vec![
                dv(0, M::Byte(-1)),
                dv(1, M::Int(-5)),
                dv(2, M::Long(-123456789012)),
                dv(3, M::Float(0.5)),
                dv(4, M::String("hello".into())),
                dv(5, M::Component(Component::text("Name"))),
                dv(6, M::OptionalComponent(Some(Component::text("Custom")))),
                dv(7, M::ItemStack(ItemStack::new(item("minecraft:apple"), 3))),
                dv(8, M::Boolean(true)),
                dv(9, M::Rotations(1.0, 2.0, 3.0)),
                dv(10, M::BlockPos(BlockPos { x: 1, y: 70, z: -4 })),
                dv(
                    11,
                    M::OptionalBlockPos(Some(BlockPos { x: -8, y: 5, z: 9 })),
                ),
                dv(12, M::Direction(1)),
                dv(13, M::OptionalLivingEntity(Some(Uuid::from_u128(42)))),
                dv(14, M::BlockState(stone)),
                dv(15, M::OptionalBlockState(stone)),
            ],
        },
    );
    add(
        out,
        "play/set_entity_data_empties",
        SetEntityData {
            id: 101,
            values: vec![
                dv(6, M::OptionalComponent(None)),
                dv(7, M::ItemStack(ItemStack::empty())),
                dv(11, M::OptionalBlockPos(None)),
                dv(13, M::OptionalLivingEntity(None)),
                dv(15, M::OptionalBlockState(0)),
                dv(19, M::OptionalUnsignedInt(None)),
                dv(33, M::OptionalGlobalPos(None)),
            ],
        },
    );
    // Serializers 16 to 33.
    add(
        out,
        "play/set_entity_data_variants",
        SetEntityData {
            id: 102,
            values: vec![
                dv(
                    16,
                    M::Particle(Particle::named(
                        "minecraft:dust",
                        ParticleOptions::Dust {
                            color: 0x00FF00,
                            scale: 2.0,
                        },
                    )),
                ),
                dv(
                    17,
                    M::Particles(vec![Particle::named(
                        "minecraft:flame",
                        ParticleOptions::None,
                    )]),
                ),
                dv(
                    18,
                    M::VillagerData(VillagerData {
                        kind: reg(
                            &magnetite_data::registries::VILLAGER_TYPE,
                            "minecraft:plains",
                        ),
                        profession: reg(
                            &magnetite_data::registries::VILLAGER_PROFESSION,
                            "minecraft:farmer",
                        ),
                        level: 3,
                    }),
                ),
                dv(19, M::OptionalUnsignedInt(Some(5))),
                dv(20, M::Pose(5)),
                dv(
                    21,
                    M::CatVariant(synced("minecraft:cat_variant", "minecraft:tabby")),
                ),
                dv(
                    22,
                    M::CatSoundVariant(synced("minecraft:cat_sound_variant", "minecraft:classic")),
                ),
                dv(
                    23,
                    M::CowVariant(synced("minecraft:cow_variant", "minecraft:temperate")),
                ),
                dv(
                    24,
                    M::CowSoundVariant(synced("minecraft:cow_sound_variant", "minecraft:classic")),
                ),
                dv(
                    25,
                    M::WolfVariant(synced("minecraft:wolf_variant", "minecraft:pale")),
                ),
                dv(
                    26,
                    M::WolfSoundVariant(synced(
                        "minecraft:wolf_sound_variant",
                        "minecraft:classic",
                    )),
                ),
                dv(
                    27,
                    M::FrogVariant(synced("minecraft:frog_variant", "minecraft:temperate")),
                ),
                dv(
                    28,
                    M::PigVariant(synced("minecraft:pig_variant", "minecraft:temperate")),
                ),
                dv(
                    29,
                    M::PigSoundVariant(synced("minecraft:pig_sound_variant", "minecraft:classic")),
                ),
                dv(
                    30,
                    M::ChickenVariant(synced("minecraft:chicken_variant", "minecraft:temperate")),
                ),
                dv(
                    31,
                    M::ChickenSoundVariant(synced(
                        "minecraft:chicken_sound_variant",
                        "minecraft:classic",
                    )),
                ),
                dv(
                    32,
                    M::ZombieNautilusVariant(synced(
                        "minecraft:zombie_nautilus_variant",
                        "minecraft:temperate",
                    )),
                ),
                dv(
                    33,
                    M::OptionalGlobalPos(Some(GlobalPos {
                        dimension: "minecraft:overworld".into(),
                        pos: BlockPos {
                            x: 100,
                            y: 64,
                            z: -100,
                        },
                    })),
                ),
            ],
        },
    );
    // Serializers 34 to 43.
    add(
        out,
        "play/set_entity_data_misc",
        SetEntityData {
            id: 103,
            values: vec![
                dv(
                    34,
                    M::PaintingVariant(Box::new(Holder::Reference(synced(
                        "minecraft:painting_variant",
                        "minecraft:kebab",
                    )))),
                ),
                dv(35, M::SnifferState(3)),
                dv(36, M::ArmadilloState(2)),
                dv(37, M::CopperGolemState(1)),
                dv(38, M::WeatheringCopperState(2)),
                dv(39, M::Vector3(1.0, 2.0, 3.0)),
                dv(40, M::Quaternion(0.0, 0.0, 0.0, 1.0)),
                dv(41, M::ResolvableProfile(profile.clone())),
                dv(42, M::HumanoidArm(1)),
                dv(43, M::DyeColor(14)),
            ],
        },
    );
    add(
        out,
        "play/set_entity_data_painting_inline",
        SetEntityData {
            id: 104,
            values: vec![dv(
                34,
                M::PaintingVariant(Box::new(Holder::Direct(PaintingDef {
                    width: 2,
                    height: 1,
                    asset: "minecraft:custom".into(),
                    title: Some(Component::text("Title")),
                    author: None,
                }))),
            )],
        },
    );
    add(
        out,
        "play/set_entity_data_profile_partial",
        SetEntityData {
            id: 105,
            values: vec![dv(
                41,
                M::ResolvableProfile(ResolvableProfile {
                    profile: ProfileData::Partial(PartialProfile {
                        name: Some("Alex".into()),
                        id: None,
                        properties: vec![],
                    }),
                    skin: SkinPatch {
                        body: Some("minecraft:entity/player/wide/alex".into()),
                        cape: None,
                        elytra: None,
                        slim: Some(true),
                    },
                }),
            )],
        },
    );
    add(
        out,
        "play/set_entity_data_particles",
        SetEntityData {
            id: 106,
            values: vec![dv(17, M::Particles(option_particles()))],
        },
    );
    for (i, p) in option_particles().into_iter().enumerate() {
        add(
            out,
            &format!("play/set_entity_data_particle_{i:02}"),
            SetEntityData {
                id: 107,
                values: vec![dv(16, M::Particle(p))],
            },
        );
    }
}
