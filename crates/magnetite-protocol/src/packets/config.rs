use crate::types::{KnownPack, Raw, VarInt};
use crate::{Decode, DecodeResult, Encode, empty_packet, packet};
use magnetite_data::packets::configuration::{clientbound as cb, serverbound as sb};
use magnetite_text::Component;

/// Client settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ClientInformation {
    /// Locale.
    #[mc(max = 16)]
    pub language: String,
    /// View distance in chunks.
    pub view_distance: i8,
    /// 0 full, 1 system, 2 hidden.
    #[mc(varint)]
    pub chat_visibility: i32,
    /// Colored chat.
    pub chat_colors: bool,
    /// Skin layer mask.
    pub skin_parts: u8,
    /// 0 left, 1 right.
    #[mc(varint)]
    pub main_hand: i32,
    pub text_filtering: bool,
    /// Shown in server listing.
    pub allows_listing: bool,
    /// 0 all, 1 decreased, 2 minimal.
    #[mc(varint)]
    pub particle_status: i32,
}
packet!(
    ClientInformation,
    Configuration,
    Serverbound,
    sb::CLIENT_INFORMATION
);

/// Plugin channel message from the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct CustomPayload {
    /// Channel id.
    pub channel: String,
    /// Payload.
    #[mc(rest)]
    pub data: Vec<u8>,
}
packet!(
    CustomPayload,
    Configuration,
    Serverbound,
    sb::CUSTOM_PAYLOAD
);

/// Packs the server offers.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SelectKnownPacksOut {
    /// Offered packs.
    pub packs: Vec<KnownPack>,
}
packet!(
    SelectKnownPacksOut,
    Configuration,
    Clientbound,
    cb::SELECT_KNOWN_PACKS
);

/// Packs the client has.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SelectKnownPacksIn {
    /// Accepted packs.
    pub packs: Vec<KnownPack>,
}
packet!(
    SelectKnownPacksIn,
    Configuration,
    Serverbound,
    sb::SELECT_KNOWN_PACKS
);

/// One registry entry; data is pre-encoded network NBT.
#[derive(Debug, Clone, PartialEq)]
pub struct RegistryEntry {
    /// Entry id.
    pub id: String,
    /// Network NBT, omitted for known packs.
    pub data: Option<Raw>,
}

impl Encode for RegistryEntry {
    fn encode(&self, w: &mut Vec<u8>) {
        self.id.encode(w);
        self.data.encode(w);
    }
}

/// Registry contents.
#[derive(Debug, Clone, PartialEq)]
pub struct RegistryData {
    /// Registry id.
    pub registry: String,
    /// Entries in id order.
    pub entries: Vec<RegistryEntry>,
}

impl Encode for RegistryData {
    fn encode(&self, w: &mut Vec<u8>) {
        self.registry.encode(w);
        self.entries.encode(w);
    }
}

impl Decode for RegistryData {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let registry = String::decode(r)?;
        let n = crate::read_len(r, r.len())?;
        let mut entries = Vec::with_capacity(n);
        for _ in 0..n {
            let id = String::decode(r)?;
            let data = if bool::decode(r)? {
                let mut raw = Vec::new();
                magnetite_nbt::Tag::decode(r)?.encode(&mut raw);
                Some(Raw(raw))
            } else {
                None
            };
            entries.push(RegistryEntry { id, data });
        }
        Ok(Self { registry, entries })
    }
}
packet!(RegistryData, Configuration, Clientbound, cb::REGISTRY_DATA);

/// Tags of one registry.
pub type RegistryTags = (String, Vec<(String, Vec<VarInt>)>);

/// All tags, shared by configuration and play.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UpdateTags {
    /// Registry to tag lists.
    pub registries: Vec<RegistryTags>,
}

packet!(UpdateTags, Configuration, Clientbound, cb::UPDATE_TAGS);

/// Enabled feature flags.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UpdateEnabledFeatures {
    /// Feature ids.
    pub features: Vec<String>,
}
packet!(
    UpdateEnabledFeatures,
    Configuration,
    Clientbound,
    cb::UPDATE_ENABLED_FEATURES
);

/// Server rules shown before joining.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct CodeOfConduct {
    pub text: String,
}
packet!(
    CodeOfConduct,
    Configuration,
    Clientbound,
    cb::CODE_OF_CONDUCT
);

empty_packet!(
    /// Player accepted the code of conduct.
    AcceptCodeOfConduct
);
packet!(
    AcceptCodeOfConduct,
    Configuration,
    Serverbound,
    sb::ACCEPT_CODE_OF_CONDUCT
);

empty_packet!(
    /// Server finished configuration.
    FinishConfigurationOut
);
packet!(
    FinishConfigurationOut,
    Configuration,
    Clientbound,
    cb::FINISH_CONFIGURATION
);

empty_packet!(
    /// Client finished configuration.
    FinishConfigurationIn
);
packet!(
    FinishConfigurationIn,
    Configuration,
    Serverbound,
    sb::FINISH_CONFIGURATION
);

/// Keep alive, both directions.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct KeepAlive {
    /// Id to echo.
    pub id: i64,
}
packet!(KeepAlive, Configuration, Clientbound, cb::KEEP_ALIVE);

/// Disconnect with a reason.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Disconnect {
    pub reason: Component,
}
packet!(Disconnect, Configuration, Clientbound, cb::DISCONNECT);

/// Serverbound configuration packets the server handles.
#[derive(Debug)]
pub enum Inbound {
    /// Settings.
    ClientInformation(ClientInformation),
    /// Plugin message.
    CustomPayload(CustomPayload),
    /// Known packs reply.
    SelectKnownPacks(SelectKnownPacksIn),
    /// Finished.
    Finish,
    /// Keep alive reply.
    KeepAlive(i64),
    /// Code of conduct accepted.
    AcceptCodeOfConduct,
    /// Anything else, ignored.
    Other(i32),
}

impl Inbound {
    /// Decodes a packet body by id.
    pub fn decode(id: i32, body: &[u8]) -> DecodeResult<Self> {
        use crate::decode_exact as d;
        Ok(match id {
            sb::CLIENT_INFORMATION => Self::ClientInformation(d(body)?),
            sb::CUSTOM_PAYLOAD => Self::CustomPayload(d(body)?),
            sb::SELECT_KNOWN_PACKS => Self::SelectKnownPacks(d(body)?),
            sb::FINISH_CONFIGURATION => Self::Finish,
            sb::KEEP_ALIVE => Self::KeepAlive(d::<KeepAlive>(body)?.id),
            sb::ACCEPT_CODE_OF_CONDUCT => Self::AcceptCodeOfConduct,
            other => Self::Other(other),
        })
    }
}

/// Plugin channel message to the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct CustomPayloadOut {
    /// Channel id.
    pub channel: String,
    /// Payload.
    #[mc(rest)]
    pub data: Vec<u8>,
}
packet!(
    CustomPayloadOut,
    Configuration,
    Clientbound,
    cb::CUSTOM_PAYLOAD
);

/// Keep alive reply from the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct KeepAliveIn {
    /// Echoed id.
    pub id: i64,
}
packet!(KeepAliveIn, Configuration, Serverbound, sb::KEEP_ALIVE);

pub(crate) fn samples(out: &mut Vec<crate::samples::Sample>) {
    use crate::samples::add;
    add(
        out,
        "configuration/client_information",
        ClientInformation {
            language: "en_us".into(),
            view_distance: 12,
            chat_visibility: 1,
            chat_colors: true,
            skin_parts: 0x7f,
            main_hand: 1,
            text_filtering: false,
            allows_listing: true,
            particle_status: 2,
        },
    );
    let mut brand = Vec::new();
    crate::write_string(&mut brand, "vanilla");
    add(
        out,
        "configuration/custom_payload_in",
        CustomPayload {
            channel: "minecraft:brand".into(),
            data: brand.clone(),
        },
    );
    add(
        out,
        "configuration/custom_payload_out",
        CustomPayloadOut {
            channel: "minecraft:brand".into(),
            data: brand,
        },
    );
    let core = KnownPack {
        namespace: "minecraft".into(),
        id: "core".into(),
        version: "26.3".into(),
    };
    add(
        out,
        "configuration/select_known_packs_out",
        SelectKnownPacksOut {
            packs: vec![core.clone()],
        },
    );
    add(
        out,
        "configuration/select_known_packs_in",
        SelectKnownPacksIn { packs: vec![core] },
    );
    add(
        out,
        "configuration/registry_data",
        RegistryData {
            registry: "minecraft:dimension_type".into(),
            entries: vec![
                RegistryEntry {
                    id: "minecraft:overworld".into(),
                    data: None,
                },
                RegistryEntry {
                    id: "minecraft:the_nether".into(),
                    data: None,
                },
            ],
        },
    );
    add(
        out,
        "configuration/update_tags",
        UpdateTags {
            registries: vec![(
                "minecraft:block".into(),
                vec![("minecraft:logs".into(), vec![VarInt(1), VarInt(2)])],
            )],
        },
    );
    add(
        out,
        "configuration/update_enabled_features",
        UpdateEnabledFeatures {
            features: vec!["minecraft:vanilla".into()],
        },
    );
    add(
        out,
        "configuration/code_of_conduct",
        CodeOfConduct {
            text: "Be nice".into(),
        },
    );
    add(
        out,
        "configuration/accept_code_of_conduct",
        AcceptCodeOfConduct,
    );
    add(
        out,
        "configuration/finish_configuration_out",
        FinishConfigurationOut,
    );
    add(
        out,
        "configuration/finish_configuration_in",
        FinishConfigurationIn,
    );
    add(out, "configuration/keep_alive_out", KeepAlive { id: 42 });
    add(out, "configuration/keep_alive_in", KeepAliveIn { id: 42 });
    add(
        out,
        "configuration/disconnect",
        Disconnect {
            reason: Component::text("bye"),
        },
    );
}
