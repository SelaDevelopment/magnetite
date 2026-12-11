use super::{BlockPos, GlobalPos, Holder, ItemStack, PaintingDef, Particle, ResolvableProfile};
use crate::{
    Decode, DecodeError, DecodeResult, Encode, read_varint, read_varlong, write_varint,
    write_varlong,
};
use magnetite_text::Component;
use uuid::Uuid;

/// Villager type, profession and level.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct VillagerData {
    /// Villager type registry id.
    #[mc(varint)]
    pub kind: i32,
    /// Profession registry id.
    #[mc(varint)]
    pub profession: i32,
    #[mc(varint)]
    pub level: i32,
}

/// One synched entity data value, by serializer.
#[derive(Debug, Clone, PartialEq)]
pub enum MetaValue {
    /// Serializer 0.
    Byte(i8),
    /// Serializer 1.
    Int(i32),
    /// Serializer 2.
    Long(i64),
    /// Serializer 3.
    Float(f32),
    /// Serializer 4.
    String(String),
    /// Serializer 5.
    Component(Component),
    /// Serializer 6.
    OptionalComponent(Option<Component>),
    /// Serializer 7.
    ItemStack(ItemStack),
    /// Serializer 8.
    Boolean(bool),
    /// Serializer 9.
    Rotations(f32, f32, f32),
    /// Serializer 10.
    BlockPos(BlockPos),
    /// Serializer 11.
    OptionalBlockPos(Option<BlockPos>),
    /// Serializer 12, direction id.
    Direction(i32),
    /// Serializer 13, referenced living entity.
    OptionalLivingEntity(Option<Uuid>),
    /// Serializer 14, block state id.
    BlockState(i32),
    /// Serializer 15, block state id or zero for none.
    OptionalBlockState(i32),
    /// Serializer 16.
    Particle(Particle),
    /// Serializer 17.
    Particles(Vec<Particle>),
    /// Serializer 18.
    VillagerData(VillagerData),
    /// Serializer 19.
    OptionalUnsignedInt(Option<i32>),
    /// Serializer 20, pose id.
    Pose(i32),
    /// Serializer 21, registry id.
    CatVariant(i32),
    /// Serializer 22, registry id.
    CatSoundVariant(i32),
    /// Serializer 23, registry id.
    CowVariant(i32),
    /// Serializer 24, registry id.
    CowSoundVariant(i32),
    /// Serializer 25, registry id.
    WolfVariant(i32),
    /// Serializer 26, registry id.
    WolfSoundVariant(i32),
    /// Serializer 27, registry id.
    FrogVariant(i32),
    /// Serializer 28, registry id.
    PigVariant(i32),
    /// Serializer 29, registry id.
    PigSoundVariant(i32),
    /// Serializer 30, registry id.
    ChickenVariant(i32),
    /// Serializer 31, registry id.
    ChickenSoundVariant(i32),
    /// Serializer 32, registry id.
    ZombieNautilusVariant(i32),
    /// Serializer 33.
    OptionalGlobalPos(Option<GlobalPos>),
    /// Serializer 34.
    PaintingVariant(Box<Holder<PaintingDef>>),
    /// Serializer 35, state id.
    SnifferState(i32),
    /// Serializer 36, state id.
    ArmadilloState(i32),
    /// Serializer 37, state id.
    CopperGolemState(i32),
    /// Serializer 38, state id.
    WeatheringCopperState(i32),
    /// Serializer 39.
    Vector3(f32, f32, f32),
    /// Serializer 40.
    Quaternion(f32, f32, f32, f32),
    /// Serializer 41.
    ResolvableProfile(ResolvableProfile),
    /// Serializer 42, arm id.
    HumanoidArm(i32),
    /// Serializer 43, dye color id.
    DyeColor(i32),
}

impl MetaValue {
    /// Serializer id on the wire.
    pub fn serializer(&self) -> i32 {
        use MetaValue as M;
        match self {
            M::Byte(_) => 0,
            M::Int(_) => 1,
            M::Long(_) => 2,
            M::Float(_) => 3,
            M::String(_) => 4,
            M::Component(_) => 5,
            M::OptionalComponent(_) => 6,
            M::ItemStack(_) => 7,
            M::Boolean(_) => 8,
            M::Rotations(..) => 9,
            M::BlockPos(_) => 10,
            M::OptionalBlockPos(_) => 11,
            M::Direction(_) => 12,
            M::OptionalLivingEntity(_) => 13,
            M::BlockState(_) => 14,
            M::OptionalBlockState(_) => 15,
            M::Particle(_) => 16,
            M::Particles(_) => 17,
            M::VillagerData(_) => 18,
            M::OptionalUnsignedInt(_) => 19,
            M::Pose(_) => 20,
            M::CatVariant(_) => 21,
            M::CatSoundVariant(_) => 22,
            M::CowVariant(_) => 23,
            M::CowSoundVariant(_) => 24,
            M::WolfVariant(_) => 25,
            M::WolfSoundVariant(_) => 26,
            M::FrogVariant(_) => 27,
            M::PigVariant(_) => 28,
            M::PigSoundVariant(_) => 29,
            M::ChickenVariant(_) => 30,
            M::ChickenSoundVariant(_) => 31,
            M::ZombieNautilusVariant(_) => 32,
            M::OptionalGlobalPos(_) => 33,
            M::PaintingVariant(_) => 34,
            M::SnifferState(_) => 35,
            M::ArmadilloState(_) => 36,
            M::CopperGolemState(_) => 37,
            M::WeatheringCopperState(_) => 38,
            M::Vector3(..) => 39,
            M::Quaternion(..) => 40,
            M::ResolvableProfile(_) => 41,
            M::HumanoidArm(_) => 42,
            M::DyeColor(_) => 43,
        }
    }

    fn encode_value(&self, w: &mut Vec<u8>) {
        use MetaValue as M;
        match self {
            M::Byte(v) => v.encode(w),
            M::Int(v)
            | M::BlockState(v)
            | M::OptionalBlockState(v)
            | M::Direction(v)
            | M::Pose(v)
            | M::CatVariant(v)
            | M::CatSoundVariant(v)
            | M::CowVariant(v)
            | M::CowSoundVariant(v)
            | M::WolfVariant(v)
            | M::WolfSoundVariant(v)
            | M::FrogVariant(v)
            | M::PigVariant(v)
            | M::PigSoundVariant(v)
            | M::ChickenVariant(v)
            | M::ChickenSoundVariant(v)
            | M::ZombieNautilusVariant(v)
            | M::SnifferState(v)
            | M::ArmadilloState(v)
            | M::CopperGolemState(v)
            | M::WeatheringCopperState(v)
            | M::HumanoidArm(v)
            | M::DyeColor(v) => write_varint(w, *v),
            M::Long(v) => write_varlong(w, *v),
            M::Float(v) => v.encode(w),
            M::String(v) => v.encode(w),
            M::Component(v) => v.encode(w),
            M::OptionalComponent(v) => v.encode(w),
            M::ItemStack(v) => v.encode(w),
            M::Boolean(v) => v.encode(w),
            M::Rotations(x, y, z) | M::Vector3(x, y, z) => {
                x.encode(w);
                y.encode(w);
                z.encode(w);
            }
            M::BlockPos(v) => v.encode(w),
            M::OptionalBlockPos(v) => v.encode(w),
            M::OptionalLivingEntity(v) => v.encode(w),
            M::Particle(v) => v.encode(w),
            M::Particles(v) => v.encode(w),
            M::VillagerData(v) => v.encode(w),
            M::OptionalUnsignedInt(v) => write_varint(w, v.map_or(0, |x| x + 1)),
            M::OptionalGlobalPos(v) => v.encode(w),
            M::PaintingVariant(v) => v.as_ref().encode(w),
            M::Quaternion(x, y, z, q) => {
                x.encode(w);
                y.encode(w);
                z.encode(w);
                q.encode(w);
            }
            M::ResolvableProfile(v) => v.encode(w),
        }
    }

    fn decode_value(serializer: i32, r: &mut &[u8]) -> DecodeResult<Self> {
        use MetaValue as M;
        let var = |r: &mut &[u8]| read_varint(r);
        Ok(match serializer {
            0 => M::Byte(i8::decode(r)?),
            1 => M::Int(var(r)?),
            2 => M::Long(read_varlong(r)?),
            3 => M::Float(f32::decode(r)?),
            4 => M::String(String::decode(r)?),
            5 => M::Component(Component::decode(r)?),
            6 => M::OptionalComponent(Decode::decode(r)?),
            7 => M::ItemStack(ItemStack::decode(r)?),
            8 => M::Boolean(bool::decode(r)?),
            9 => M::Rotations(f32::decode(r)?, f32::decode(r)?, f32::decode(r)?),
            10 => M::BlockPos(BlockPos::decode(r)?),
            11 => M::OptionalBlockPos(Decode::decode(r)?),
            12 => M::Direction(var(r)?),
            13 => M::OptionalLivingEntity(Decode::decode(r)?),
            14 => M::BlockState(var(r)?),
            15 => M::OptionalBlockState(var(r)?),
            16 => M::Particle(Particle::decode(r)?),
            17 => M::Particles(Decode::decode(r)?),
            18 => M::VillagerData(VillagerData::decode(r)?),
            19 => M::OptionalUnsignedInt(match var(r)? {
                0 => None,
                n => Some(n - 1),
            }),
            20 => M::Pose(var(r)?),
            21 => M::CatVariant(var(r)?),
            22 => M::CatSoundVariant(var(r)?),
            23 => M::CowVariant(var(r)?),
            24 => M::CowSoundVariant(var(r)?),
            25 => M::WolfVariant(var(r)?),
            26 => M::WolfSoundVariant(var(r)?),
            27 => M::FrogVariant(var(r)?),
            28 => M::PigVariant(var(r)?),
            29 => M::PigSoundVariant(var(r)?),
            30 => M::ChickenVariant(var(r)?),
            31 => M::ChickenSoundVariant(var(r)?),
            32 => M::ZombieNautilusVariant(var(r)?),
            33 => M::OptionalGlobalPos(Decode::decode(r)?),
            34 => M::PaintingVariant(Box::new(Decode::decode(r)?)),
            35 => M::SnifferState(var(r)?),
            36 => M::ArmadilloState(var(r)?),
            37 => M::CopperGolemState(var(r)?),
            38 => M::WeatheringCopperState(var(r)?),
            39 => M::Vector3(f32::decode(r)?, f32::decode(r)?, f32::decode(r)?),
            40 => M::Quaternion(
                f32::decode(r)?,
                f32::decode(r)?,
                f32::decode(r)?,
                f32::decode(r)?,
            ),
            41 => M::ResolvableProfile(Decode::decode(r)?),
            42 => M::HumanoidArm(var(r)?),
            43 => M::DyeColor(var(r)?),
            _ => return Err(DecodeError::Invalid("entity data serializer")),
        })
    }
}

/// One entity data slot with its value.
#[derive(Debug, Clone, PartialEq)]
pub struct DataValue {
    /// Slot index.
    pub index: u8,
    pub value: MetaValue,
}

impl Encode for DataValue {
    fn encode(&self, w: &mut Vec<u8>) {
        w.push(self.index);
        write_varint(w, self.value.serializer());
        self.value.encode_value(w);
    }
}

impl DataValue {
    /// Decodes after the index byte was read.
    pub fn decode_after_index(index: u8, r: &mut &[u8]) -> DecodeResult<Self> {
        let serializer = read_varint(r)?;
        Ok(Self {
            index,
            value: MetaValue::decode_value(serializer, r)?,
        })
    }
}
