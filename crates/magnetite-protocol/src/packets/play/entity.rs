// Entity packets.

use super::join::relative;
use crate::packets::play::SpawnInfo;
use crate::samples::Sample;
use crate::types::{Angle, LpVec3, VarInt};
use crate::{Decode, DecodeError, DecodeResult, Encode, packet, read_varint, write_varint};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};
use magnetite_text::Component;
use uuid::Uuid;

/// Plain three part vector of doubles.
#[derive(Debug, Clone, Copy, PartialEq, Default, Encode, Decode)]
pub struct EntityVec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Position with yaw and pitch in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Default, Encode, Decode)]
pub struct EntityPosRot {
    /// Position.
    pub pos: EntityVec3,
    pub yaw: f32,
    pub pitch: f32,
}

/// Wire enum sent as a varint ordinal.
macro_rules! varint_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $n:expr),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($(#[$vm])* $v),*
        }
        impl Encode for $name {
            fn encode(&self, w: &mut Vec<u8>) {
                write_varint(w, match self { $(Self::$v => $n),* });
            }
        }
        impl Decode for $name {
            fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
                match read_varint(r)? {
                    $($n => Ok(Self::$v),)*
                    _ => Err(DecodeError::Invalid(stringify!($name))),
                }
            }
        }
    };
}

varint_enum!(
    /// Part of an entity to look at.
    EntityAnchor {
        Feet = 0,
        Eyes = 1,
    }
);

varint_enum!(
    /// Hand used for an action.
    EntityHand {
        /// Main hand.
        Main = 0,
        /// Off hand.
        Off = 1,
    }
);

varint_enum!(
    /// Game mode.
    EntityGameMode {
        Survival = 0,
        Creative = 1,
        Adventure = 2,
        Spectator = 3,
    }
);

varint_enum!(
    ClientCommandKind {
        /// Respawn after death.
        PerformRespawn = 0,
        /// Ask for statistics.
        RequestStats = 1,
        /// Ask for game rule values.
        RequestGamerules = 2,
    }
);

varint_enum!(
    /// How an attribute modifier combines.
    ModifierOperation {
        /// Add the value.
        AddValue = 0,
        /// Add a multiple of the base.
        AddMultipliedBase = 1,
        /// Multiply the total.
        AddMultipliedTotal = 2,
    }
);

/// Entity animation.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Animate {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    /// Animation id.
    pub action: u8,
}
packet!(Animate, Play, Clientbound, cb::ANIMATE);

#[derive(Debug, Clone, PartialEq)]
pub struct DamageEvent {
    pub entity_id: i32,
    /// Damage type registry id.
    pub source_type: i32,
    /// Causing entity id or minus one.
    pub source_cause_id: i32,
    /// Direct entity id or minus one.
    pub source_direct_id: i32,
    /// Source position.
    pub source_pos: Option<EntityVec3>,
}
packet!(DamageEvent, Play, Clientbound, cb::DAMAGE_EVENT);

impl Encode for DamageEvent {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.entity_id);
        write_varint(w, self.source_type);
        write_varint(w, self.source_cause_id + 1);
        write_varint(w, self.source_direct_id + 1);
        self.source_pos.encode(w);
    }
}

impl Decode for DamageEvent {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            entity_id: read_varint(r)?,
            source_type: read_varint(r)?,
            source_cause_id: read_varint(r)?.wrapping_sub(1),
            source_direct_id: read_varint(r)?.wrapping_sub(1),
            source_pos: Option::decode(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct EntityEvent {
    pub entity_id: i32,
    /// Event id.
    pub event: i8,
}
packet!(EntityEvent, Play, Clientbound, cb::ENTITY_EVENT);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct HurtAnimation {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    /// Yaw of the hit.
    pub yaw: f32,
}
packet!(HurtAnimation, Play, Clientbound, cb::HURT_ANIMATION);

/// One minecart interpolation step.
#[derive(Debug, Clone, Copy, PartialEq, Encode, Decode)]
pub struct MinecartStep {
    /// Position.
    pub pos: EntityVec3,
    pub movement: EntityVec3,
    pub yaw: Angle,
    pub pitch: Angle,
    pub weight: f32,
}

/// Minecart movement along a track.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MoveMinecartAlongTrack {
    #[mc(varint)]
    pub entity_id: i32,
    pub steps: Vec<MinecartStep>,
}
packet!(
    MoveMinecartAlongTrack,
    Play,
    Clientbound,
    cb::MOVE_MINECART_ALONG_TRACK
);

/// Vehicle move from the server.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MoveVehicle {
    /// Target.
    pub to: EntityPosRot,
}
packet!(MoveVehicle, Play, Clientbound, cb::MOVE_VEHICLE);

/// Vehicle move from the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MoveVehicleIn {
    /// Target.
    pub to: EntityPosRot,
    pub on_ground: bool,
}
packet!(MoveVehicleIn, Play, Serverbound, sb::MOVE_VEHICLE);

/// Combat ended.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlayerCombatEnd {
    /// Duration in ticks.
    #[mc(varint)]
    pub duration: i32,
}
packet!(PlayerCombatEnd, Play, Clientbound, cb::PLAYER_COMBAT_END);

crate::empty_packet!(
    /// Combat started.
    PlayerCombatEnter
);
packet!(
    PlayerCombatEnter,
    Play,
    Clientbound,
    cb::PLAYER_COMBAT_ENTER
);

/// Player died in combat.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlayerCombatKill {
    /// Player entity id.
    #[mc(varint)]
    pub player_id: i32,
    /// Death message.
    pub message: Component,
}
packet!(PlayerCombatKill, Play, Clientbound, cb::PLAYER_COMBAT_KILL);

/// Make the player look at a point or entity.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerLookAt {
    /// Anchor on the player.
    pub from_anchor: EntityAnchor,
    /// Target position.
    pub pos: EntityVec3,
    /// Entity id and anchor when looking at an entity.
    pub entity: Option<(i32, EntityAnchor)>,
}
packet!(PlayerLookAt, Play, Clientbound, cb::PLAYER_LOOK_AT);

impl Encode for PlayerLookAt {
    fn encode(&self, w: &mut Vec<u8>) {
        self.from_anchor.encode(w);
        self.pos.encode(w);
        match &self.entity {
            Some((id, anchor)) => {
                true.encode(w);
                write_varint(w, *id);
                anchor.encode(w);
            }
            None => false.encode(w),
        }
    }
}

impl Decode for PlayerLookAt {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let from_anchor = EntityAnchor::decode(r)?;
        let pos = EntityVec3::decode(r)?;
        let entity = if bool::decode(r)? {
            Some((read_varint(r)?, EntityAnchor::decode(r)?))
        } else {
            None
        };
        Ok(Self {
            from_anchor,
            pos,
            entity,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlayerRotation {
    pub yaw: f32,
    /// Yaw is relative.
    pub relative_yaw: bool,
    pub pitch: f32,
    /// Pitch is relative.
    pub relative_pitch: bool,
}
packet!(PlayerRotation, Play, Clientbound, cb::PLAYER_ROTATION);

/// Projectile acceleration power.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ProjectilePower {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    /// Acceleration power.
    pub power: f64,
}
packet!(ProjectilePower, Play, Clientbound, cb::PROJECTILE_POWER);

/// Remove a mob effect.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RemoveMobEffect {
    #[mc(varint)]
    pub entity_id: i32,
    /// Mob effect registry id.
    #[mc(varint)]
    pub effect: i32,
}
packet!(RemoveMobEffect, Play, Clientbound, cb::REMOVE_MOB_EFFECT);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Respawn {
    /// Spawn info.
    pub spawn: SpawnInfo,
    /// Data to keep flags.
    pub data_to_keep: u8,
}
packet!(Respawn, Play, Clientbound, cb::RESPAWN);

/// Set the camera entity.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetCamera {
    /// Camera entity id.
    #[mc(varint)]
    pub camera_id: i32,
}
packet!(SetCamera, Play, Clientbound, cb::SET_CAMERA);

/// Leash link between entities.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetEntityLink {
    /// Source entity id.
    pub source_id: i32,
    /// Holder entity id or zero.
    pub dest_id: i32,
}
packet!(SetEntityLink, Play, Clientbound, cb::SET_ENTITY_LINK);

/// Entity velocity.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetEntityMotion {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    /// Velocity.
    pub movement: LpVec3,
}
packet!(SetEntityMotion, Play, Clientbound, cb::SET_ENTITY_MOTION);

/// Adds velocity to an entity the receiving player moves, such as explosion knockback.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AddEntityMotion {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    /// Velocity to add.
    pub impulse: LpVec3,
}
packet!(AddEntityMotion, Play, Clientbound, cb::ADD_ENTITY_MOTION);

/// Experience bar.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetExperience {
    /// Progress from zero to one.
    pub progress: f32,
    #[mc(varint)]
    pub level: i32,
    /// Total experience.
    #[mc(varint)]
    pub total: i32,
}
packet!(SetExperience, Play, Clientbound, cb::SET_EXPERIENCE);

/// Health and food.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetHealth {
    pub health: f32,
    /// Food level.
    #[mc(varint)]
    pub food: i32,
    pub saturation: f32,
}
packet!(SetHealth, Play, Clientbound, cb::SET_HEALTH);

/// Passengers of a vehicle.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetPassengers {
    /// Vehicle entity id.
    #[mc(varint)]
    pub vehicle: i32,
    /// Passenger entity ids.
    pub passengers: Vec<VarInt>,
}
packet!(SetPassengers, Play, Clientbound, cb::SET_PASSENGERS);

/// Entity teleport.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TeleportEntity {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    /// Position.
    pub pos: EntityVec3,
    /// Velocity.
    pub delta: EntityVec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Relative flag bits from the relative module.
    pub relatives: i32,
    pub on_ground: bool,
}
packet!(TeleportEntity, Play, Clientbound, cb::TELEPORT_ENTITY);

/// One attribute modifier.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AttributeModifierEntry {
    /// Modifier id.
    pub id: String,
    pub amount: f64,
    pub operation: ModifierOperation,
}

/// One attribute with modifiers.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AttributeSnapshot {
    /// Attribute registry id.
    #[mc(varint)]
    pub attribute: i32,
    /// Base value.
    pub base: f64,
    pub modifiers: Vec<AttributeModifierEntry>,
}

/// Attribute update.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UpdateAttributes {
    #[mc(varint)]
    pub entity_id: i32,
    /// Attributes, at most 128.
    pub attributes: Vec<AttributeSnapshot>,
}
packet!(UpdateAttributes, Play, Clientbound, cb::UPDATE_ATTRIBUTES);

/// Mob effect update.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UpdateMobEffect {
    #[mc(varint)]
    pub entity_id: i32,
    /// Mob effect registry id.
    #[mc(varint)]
    pub effect: i32,
    #[mc(varint)]
    pub amplifier: i32,
    /// Duration in ticks.
    #[mc(varint)]
    pub duration: i32,
    /// Flags for ambient, visible, icon and blend.
    pub flags: u8,
}
packet!(UpdateMobEffect, Play, Clientbound, cb::UPDATE_MOB_EFFECT);

/// Attack an entity.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Attack {
    /// Target entity id.
    #[mc(varint)]
    pub entity_id: i32,
}
packet!(Attack, Play, Serverbound, sb::ATTACK);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChangeGameMode {
    pub mode: EntityGameMode,
}
packet!(ChangeGameMode, Play, Serverbound, sb::CHANGE_GAME_MODE);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ClientCommand {
    /// Command.
    pub action: ClientCommandKind,
}
packet!(ClientCommand, Play, Serverbound, sb::CLIENT_COMMAND);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct EntityTagQuery {
    #[mc(varint)]
    pub transaction_id: i32,
    #[mc(varint)]
    pub entity_id: i32,
}
packet!(EntityTagQuery, Play, Serverbound, sb::ENTITY_TAG_QUERY);

/// Interact with an entity.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Interact {
    #[mc(varint)]
    pub entity_id: i32,
    pub hand: EntityHand,
    /// Hit location.
    pub location: LpVec3,
    /// Sneaking.
    pub secondary_action: bool,
}
packet!(Interact, Play, Serverbound, sb::INTERACT);

/// Boat paddle state.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PaddleBoat {
    /// Left paddle.
    pub left: bool,
    /// Right paddle.
    pub right: bool,
}
packet!(PaddleBoat, Play, Serverbound, sb::PADDLE_BOAT);

/// Player abilities from the client.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerAbilitiesIn {
    pub flying: bool,
}
packet!(PlayerAbilitiesIn, Play, Serverbound, sb::PLAYER_ABILITIES);

impl Encode for PlayerAbilitiesIn {
    fn encode(&self, w: &mut Vec<u8>) {
        w.push(if self.flying { 2 } else { 0 });
    }
}

impl Decode for PlayerAbilitiesIn {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            flying: u8::decode(r)? & 2 != 0,
        })
    }
}

/// Spectator teleport request or stop.
#[derive(Debug, Clone, PartialEq)]
pub struct SpectatorAction {
    /// Entity to spectate.
    pub entity_id: Option<i32>,
}
packet!(SpectatorAction, Play, Serverbound, sb::SPECTATOR_ACTION);

impl Encode for SpectatorAction {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.entity_id.map_or(0, |i| i + 1));
    }
}

impl Decode for SpectatorAction {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let v = read_varint(r)?;
        Ok(Self {
            entity_id: (v != 0).then(|| v.wrapping_sub(1)),
        })
    }
}

/// Teleport to an entity.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TeleportToEntity {
    /// Target uuid.
    pub uuid: Uuid,
}
packet!(TeleportToEntity, Play, Serverbound, sb::TELEPORT_TO_ENTITY);

/// Use the held item.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UseItem {
    pub hand: EntityHand,
    /// Sequence number.
    #[mc(varint)]
    pub sequence: i32,
    pub yaw: f32,
    pub pitch: f32,
}
packet!(UseItem, Play, Serverbound, sb::USE_ITEM);

pub(crate) fn samples(out: &mut Vec<Sample>) {
    use crate::samples::add;
    use crate::types::{BlockPos, GlobalPos};
    use magnetite_data::registries as reg;

    let v = |x, y, z| EntityVec3 { x, y, z };
    let damage = magnetite_data::network::registry("minecraft:damage_type")
        .unwrap()
        .id_of("minecraft:generic")
        .unwrap() as i32;
    let dim_type = magnetite_data::network::registry("minecraft:dimension_type")
        .unwrap()
        .id_of("minecraft:overworld")
        .unwrap() as i32;
    let speed = reg::MOB_EFFECT.id("minecraft:speed").unwrap() as i32;
    let max_health = reg::ATTRIBUTE.id("minecraft:max_health").unwrap() as i32;

    add(out, "play/animate", Animate { id: 5, action: 0 });
    add(
        out,
        "play/damage_event",
        DamageEvent {
            entity_id: 5,
            source_type: damage,
            source_cause_id: -1,
            source_direct_id: -1,
            source_pos: None,
        },
    );
    add(
        out,
        "play/damage_event_full",
        DamageEvent {
            entity_id: 5,
            source_type: damage,
            source_cause_id: 7,
            source_direct_id: 8,
            source_pos: Some(v(1.5, 64.0, -2.5)),
        },
    );
    add(
        out,
        "play/entity_event",
        EntityEvent {
            entity_id: 5,
            event: 3,
        },
    );
    add(
        out,
        "play/hurt_animation",
        HurtAnimation { id: 5, yaw: 90.0 },
    );
    let step = MinecartStep {
        pos: v(1.0, 64.0, 2.0),
        movement: v(0.1, 0.0, 0.2),
        yaw: Angle(64),
        pitch: Angle(0),
        weight: 1.0,
    };
    add(
        out,
        "play/move_minecart_along_track",
        MoveMinecartAlongTrack {
            entity_id: 9,
            steps: vec![step, step],
        },
    );
    add(
        out,
        "play/move_minecart_along_track_empty",
        MoveMinecartAlongTrack {
            entity_id: 9,
            steps: vec![],
        },
    );
    let pr = EntityPosRot {
        pos: v(1.0, 65.0, 3.0),
        yaw: 45.0,
        pitch: 10.0,
    };
    add(out, "play/move_vehicle", MoveVehicle { to: pr });
    add(
        out,
        "play/move_vehicle_in",
        MoveVehicleIn {
            to: pr,
            on_ground: true,
        },
    );
    add(
        out,
        "play/player_combat_end",
        PlayerCombatEnd { duration: 40 },
    );
    add(out, "play/player_combat_enter", PlayerCombatEnter);
    add(
        out,
        "play/player_combat_kill",
        PlayerCombatKill {
            player_id: 1,
            message: Component::text("Steve died"),
        },
    );
    add(
        out,
        "play/player_look_at",
        PlayerLookAt {
            from_anchor: EntityAnchor::Eyes,
            pos: v(0.0, 64.0, 0.0),
            entity: None,
        },
    );
    add(
        out,
        "play/player_look_at_entity",
        PlayerLookAt {
            from_anchor: EntityAnchor::Feet,
            pos: v(0.0, 64.0, 0.0),
            entity: Some((12, EntityAnchor::Eyes)),
        },
    );
    add(
        out,
        "play/player_rotation",
        PlayerRotation {
            yaw: 90.0,
            relative_yaw: false,
            pitch: 5.0,
            relative_pitch: true,
        },
    );
    add(
        out,
        "play/projectile_power",
        ProjectilePower { id: 4, power: 0.1 },
    );
    add(
        out,
        "play/remove_mob_effect",
        RemoveMobEffect {
            entity_id: 1,
            effect: speed,
        },
    );
    let info = |mode, last_death, cooldown| SpawnInfo {
        dimension_type: dim_type,
        dimension: "minecraft:overworld".into(),
        game_mode: mode,
        previous_game_mode: mode,
        is_flat: mode == 1,
        last_death,
        portal_cooldown: cooldown,
        sea_level: 63,
    };
    add(
        out,
        "play/respawn",
        Respawn {
            spawn: info(0, None, 0),
            data_to_keep: 1,
        },
    );
    add(
        out,
        "play/respawn_death",
        Respawn {
            spawn: info(
                1,
                Some(GlobalPos {
                    dimension: "minecraft:overworld".into(),
                    pos: BlockPos { x: 1, y: 70, z: 2 },
                }),
                5,
            ),
            data_to_keep: 3,
        },
    );
    add(out, "play/set_camera", SetCamera { camera_id: 3 });
    add(
        out,
        "play/set_entity_link",
        SetEntityLink {
            source_id: 3,
            dest_id: 4,
        },
    );
    add(
        out,
        "play/add_entity_motion",
        AddEntityMotion {
            id: 3,
            impulse: LpVec3 {
                x: 0.75,
                y: 0.5,
                z: -1.25,
            },
        },
    );
    add(
        out,
        "play/set_entity_motion",
        SetEntityMotion {
            id: 3,
            movement: LpVec3 {
                x: 0.5,
                y: -0.25,
                z: 0.0,
            },
        },
    );
    add(
        out,
        "play/set_experience",
        SetExperience {
            progress: 0.5,
            level: 7,
            total: 120,
        },
    );
    add(
        out,
        "play/set_health",
        SetHealth {
            health: 18.0,
            food: 20,
            saturation: 5.0,
        },
    );
    add(
        out,
        "play/set_passengers",
        SetPassengers {
            vehicle: 2,
            passengers: vec![VarInt(3), VarInt(4)],
        },
    );
    add(
        out,
        "play/teleport_entity",
        TeleportEntity {
            id: 2,
            pos: v(10.0, 64.0, -10.0),
            delta: v(0.0, 0.0, 0.0),
            yaw: 30.0,
            pitch: 15.0,
            relatives: 0,
            on_ground: true,
        },
    );
    add(
        out,
        "play/teleport_entity_relative",
        TeleportEntity {
            id: 2,
            pos: v(1.0, 0.0, 1.0),
            delta: v(0.0, 0.1, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            relatives: relative::X
                | relative::Z
                | relative::YAW
                | relative::PITCH
                | relative::ROTATE_DELTA,
            on_ground: false,
        },
    );
    let m = |id: &str, amount, operation| AttributeModifierEntry {
        id: id.into(),
        amount,
        operation,
    };
    add(
        out,
        "play/update_attributes",
        UpdateAttributes {
            entity_id: 1,
            attributes: vec![
                AttributeSnapshot {
                    attribute: max_health,
                    base: 20.0,
                    modifiers: vec![],
                },
                AttributeSnapshot {
                    attribute: max_health,
                    base: 20.0,
                    modifiers: vec![
                        m("minecraft:test", 2.0, ModifierOperation::AddValue),
                        m("minecraft:test2", 0.5, ModifierOperation::AddMultipliedBase),
                        m(
                            "minecraft:test3",
                            0.1,
                            ModifierOperation::AddMultipliedTotal,
                        ),
                    ],
                },
            ],
        },
    );
    add(
        out,
        "play/update_mob_effect",
        UpdateMobEffect {
            entity_id: 1,
            effect: speed,
            amplifier: 1,
            duration: 600,
            flags: 0b0111,
        },
    );
    add(out, "play/attack", Attack { entity_id: 6 });
    add(
        out,
        "play/change_game_mode",
        ChangeGameMode {
            mode: EntityGameMode::Creative,
        },
    );
    add(
        out,
        "play/client_command",
        ClientCommand {
            action: ClientCommandKind::PerformRespawn,
        },
    );
    add(
        out,
        "play/client_command_stats",
        ClientCommand {
            action: ClientCommandKind::RequestStats,
        },
    );
    add(
        out,
        "play/entity_tag_query",
        EntityTagQuery {
            transaction_id: 2,
            entity_id: 6,
        },
    );
    add(
        out,
        "play/interact",
        Interact {
            entity_id: 6,
            hand: EntityHand::Main,
            location: LpVec3 {
                x: 0.25,
                y: 0.5,
                z: -0.25,
            },
            secondary_action: false,
        },
    );
    add(
        out,
        "play/interact_off",
        Interact {
            entity_id: 6,
            hand: EntityHand::Off,
            location: LpVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            secondary_action: true,
        },
    );
    add(
        out,
        "play/paddle_boat",
        PaddleBoat {
            left: true,
            right: false,
        },
    );
    add(
        out,
        "play/player_abilities",
        PlayerAbilitiesIn { flying: true },
    );
    add(
        out,
        "play/player_abilities_off",
        PlayerAbilitiesIn { flying: false },
    );
    add(
        out,
        "play/spectator_action",
        SpectatorAction { entity_id: Some(6) },
    );
    add(
        out,
        "play/spectator_action_none",
        SpectatorAction { entity_id: None },
    );
    add(
        out,
        "play/teleport_to_entity",
        TeleportToEntity {
            uuid: uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
        },
    );
    add(
        out,
        "play/use_item",
        UseItem {
            hand: EntityHand::Main,
            sequence: 3,
            yaw: 10.0,
            pitch: -5.0,
        },
    );
}
