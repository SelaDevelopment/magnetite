// Play copies of the common packets, plugin channels and state switches.

use crate::packets::config::{ClientInformation, RegistryTags};
use crate::packets::{LengthPrefixedTag, ServerLinkEntry};
use crate::samples::{Sample, add};
use crate::types::{ByteArray, Holder, VarInt};
use crate::{Decode, Encode, empty_packet, packet};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};
use magnetite_nbt::Tag;
use magnetite_text::Component;
use uuid::Uuid;

crate::state_copies!("Asks the client for a cookie." {
    /// Cookie key.
    key: String,
} =>
    CookieRequestPlay Play Clientbound cb::COOKIE_REQUEST;
);

crate::state_copies!("Cookie sent back by the client." {
    /// Cookie key.
    key: String,
    /// Cookie data, absent if unknown.
    payload: Option<ByteArray>,
} =>
    CookieResponsePlay Play Serverbound sb::COOKIE_RESPONSE;
);

crate::state_copies!("Stores a cookie on the client." {
    /// Cookie key.
    key: String,
    /// Cookie data up to 5120 bytes.
    payload: ByteArray,
} =>
    StoreCookiePlay Play Clientbound cb::STORE_COOKIE;
);

crate::state_copies!("Extra details for crash reports." {
    /// Key and value pairs.
    details: Vec<(String, String)>,
} =>
    CustomReportDetailsPlay Play Clientbound cb::CUSTOM_REPORT_DETAILS;
);

crate::state_copies!("Ping the client must answer with a pong." {
    /// Id to echo.
    id: i32,
} =>
    PingPlay Play Clientbound cb::PING;
);

crate::state_copies!("Answer to a ping." {
    /// Echoed id.
    id: i32,
} =>
    PongPlay Play Serverbound sb::PONG;
);

crate::state_copies!("Post processing effects to apply." {
    /// Effect ids.
    effects: Vec<String>,
} =>
    PostEffectsPlay Play Clientbound cb::POST_EFFECTS;
);

crate::state_copies!("Removes a resource pack or all of them." {
    /// Pack id, none for all.
    id: Option<Uuid>,
} =>
    ResourcePackPopPlay Play Clientbound cb::RESOURCE_PACK_POP;
);

crate::state_copies!("Offers a resource pack." {
    /// Pack id.
    id: Uuid,
    /// Download url.
    url: String,
    /// Sha1 hash in hex, up to 40 chars.
    #[mc(max = 40)]
    hash: String,
    /// Client must accept it.
    required: bool,
    /// Prompt text.
    prompt: Option<Component>,
} =>
    ResourcePackPushPlay Play Clientbound cb::RESOURCE_PACK_PUSH;
);

crate::state_copies!("Server links shown in the pause menu." {
    links: Vec<ServerLinkEntry>,
} =>
    ServerLinksPlay Play Clientbound cb::SERVER_LINKS;
);

crate::state_copies!("Shows a dialog, from the registry or inline as NBT." {
    /// Dialog holder.
    dialog: Holder<Tag>,
} =>
    ShowDialogPlay Play Clientbound cb::SHOW_DIALOG;
);

crate::state_copies!("Moves the client to another server." {
    /// Host name.
    host: String,
    #[mc(varint)]
    port: i32,
    /// String properties for the target server.
    properties: Vec<(String, String)>,
} =>
    TransferPlay Play Clientbound cb::TRANSFER;
);

crate::state_copies!("Client resource pack status." {
    /// Pack id.
    id: Uuid,
    /// 0 loaded, 1 declined, 2 failed download, 3 accepted, 4 downloaded, 5 invalid url, 6 failed reload, 7 discarded.
    #[mc(varint)]
    action: i32,
} =>
    ResourcePackPlay Play Serverbound sb::RESOURCE_PACK;
);

crate::state_copies!("Click on a custom dialog action." {
    /// Action id.
    id: String,
    /// Optional payload.
    payload: LengthPrefixedTag,
} =>
    CustomClickActionPlay Play Serverbound sb::CUSTOM_CLICK_ACTION;
);

crate::state_copies!("All tags, same body as in configuration." {
    /// Registry to tag lists.
    registries: Vec<RegistryTags>,
} =>
    UpdateTagsPlay Play Clientbound cb::UPDATE_TAGS;
);

crate::state_copies!("Client settings, same body as in configuration." {
    /// Locale.
    #[mc(max = 16)]
    language: String,
    /// View distance in chunks.
    view_distance: i8,
    /// 0 full, 1 system, 2 hidden.
    #[mc(varint)]
    chat_visibility: i32,
    /// Colored chat.
    chat_colors: bool,
    /// Skin layer mask.
    skin_parts: u8,
    /// 0 left, 1 right.
    #[mc(varint)]
    main_hand: i32,
    text_filtering: bool,
    /// Shown in server listing.
    allows_listing: bool,
    /// 0 all, 1 decreased, 2 minimal.
    #[mc(varint)]
    particle_status: i32,
} =>
    ClientInformationPlay Play Serverbound sb::CLIENT_INFORMATION;
);

/// Plugin channel message to the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct CustomPayloadPlay {
    /// Channel id.
    pub channel: String,
    /// Payload.
    #[mc(rest)]
    pub data: Vec<u8>,
}
packet!(CustomPayloadPlay, Play, Clientbound, cb::CUSTOM_PAYLOAD);

/// Plugin channel message from the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct CustomPayloadPlayIn {
    /// Channel id.
    pub channel: String,
    /// Payload.
    #[mc(rest)]
    pub data: Vec<u8>,
}
packet!(CustomPayloadPlayIn, Play, Serverbound, sb::CUSTOM_PAYLOAD);

empty_packet!(
    /// Closes the open dialog.
    ClearDialogPlay
);
packet!(ClearDialogPlay, Play, Clientbound, cb::CLEAR_DIALOG);

empty_packet!(
    /// Server asks the client to go back to configuration.
    StartConfiguration
);
packet!(
    StartConfiguration,
    Play,
    Clientbound,
    cb::START_CONFIGURATION
);

empty_packet!(
    /// Client confirms the switch to configuration.
    ConfigurationAcknowledged
);
packet!(
    ConfigurationAcknowledged,
    Play,
    Serverbound,
    sb::CONFIGURATION_ACKNOWLEDGED
);

empty_packet!(
    /// Warns the client about low disk space.
    LowDiskSpaceWarning
);
packet!(
    LowDiskSpaceWarning,
    Play,
    Clientbound,
    cb::LOW_DISK_SPACE_WARNING
);

// Ping

/// Ping from the client on the game connection.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PingRequestPlay {
    /// Client time.
    pub time: i64,
}
packet!(PingRequestPlay, Play, Serverbound, sb::PING_REQUEST);

/// Answer to a ping request.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PongResponsePlay {
    /// Echoed time.
    pub time: i64,
}
packet!(PongResponsePlay, Play, Clientbound, cb::PONG_RESPONSE);

pub(crate) fn samples(out: &mut Vec<Sample>) {
    let id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");

    // Shared bodies
    add(
        out,
        "play/cookie_request",
        CookieRequestPlay {
            key: "minecraft:session".into(),
        },
    );
    add(
        out,
        "play/cookie_response",
        CookieResponsePlay {
            key: "minecraft:session".into(),
            payload: Some(ByteArray(vec![1, 2, 3])),
        },
    );
    add(
        out,
        "play/cookie_response_empty",
        CookieResponsePlay {
            key: "minecraft:session".into(),
            payload: None,
        },
    );
    add(
        out,
        "play/store_cookie",
        StoreCookiePlay {
            key: "minecraft:session".into(),
            payload: ByteArray(vec![9; 16]),
        },
    );
    add(
        out,
        "play/custom_report_details",
        CustomReportDetailsPlay {
            details: vec![("build".into(), "magnetite".into())],
        },
    );
    add(out, "play/ping", PingPlay { id: 7 });
    add(out, "play/pong", PongPlay { id: 7 });
    add(
        out,
        "play/post_effects",
        PostEffectsPlay {
            effects: vec!["minecraft:blur".into()],
        },
    );
    add(
        out,
        "play/resource_pack_pop",
        ResourcePackPopPlay { id: Some(id) },
    );
    add(
        out,
        "play/resource_pack_pop_all",
        ResourcePackPopPlay { id: None },
    );
    add(
        out,
        "play/resource_pack_push",
        ResourcePackPushPlay {
            id,
            url: "https://example.com/pack.zip".into(),
            hash: "0123456789abcdef0123456789abcdef01234567".into(),
            required: true,
            prompt: Some(Component::text("Please accept")),
        },
    );
    add(
        out,
        "play/resource_pack_push_plain",
        ResourcePackPushPlay {
            id,
            url: "https://example.com/pack.zip".into(),
            hash: String::new(),
            required: false,
            prompt: None,
        },
    );
    add(
        out,
        "play/server_links",
        ServerLinksPlay {
            links: vec![
                ServerLinkEntry {
                    kind: crate::packets::ServerLinkKind::Known(2),
                    url: "https://example.com".into(),
                },
                ServerLinkEntry {
                    kind: crate::packets::ServerLinkKind::Custom(Component::text("Wiki")),
                    url: "https://example.com/wiki".into(),
                },
            ],
        },
    );
    add(
        out,
        "play/show_dialog",
        ShowDialogPlay {
            dialog: Holder::Reference(crate::packets::sample_dialog_ref()),
        },
    );
    add(
        out,
        "play/show_dialog_inline",
        ShowDialogPlay {
            dialog: Holder::Direct(crate::packets::sample_dialog_tag()),
        },
    );
    add(
        out,
        "play/transfer",
        TransferPlay {
            host: "play.example.com".into(),
            port: 25565,
            properties: vec![("from".into(), "lobby".into())],
        },
    );
    add(
        out,
        "play/resource_pack",
        ResourcePackPlay { id, action: 0 },
    );
    add(
        out,
        "play/custom_click_action",
        CustomClickActionPlay {
            id: "magnetite:button".into(),
            payload: LengthPrefixedTag(Some(Tag::Compound(
                magnetite_nbt::compound! { "value" => 5i32 },
            ))),
        },
    );
    add(
        out,
        "play/custom_click_action_empty",
        CustomClickActionPlay {
            id: "magnetite:button".into(),
            payload: LengthPrefixedTag(None),
        },
    );
    add(out, "play/clear_dialog", ClearDialogPlay);
    add(
        out,
        "play/update_tags",
        UpdateTagsPlay {
            registries: vec![(
                "minecraft:block".into(),
                vec![("minecraft:logs".into(), vec![VarInt(1), VarInt(2)])],
            )],
        },
    );
    let info = ClientInformation {
        language: "en_us".into(),
        view_distance: 12,
        chat_visibility: 1,
        chat_colors: true,
        skin_parts: 0x7f,
        main_hand: 1,
        text_filtering: false,
        allows_listing: true,
        particle_status: 2,
    };
    add(
        out,
        "play/client_information",
        ClientInformationPlay {
            language: info.language,
            view_distance: info.view_distance,
            chat_visibility: info.chat_visibility,
            chat_colors: info.chat_colors,
            skin_parts: info.skin_parts,
            main_hand: info.main_hand,
            text_filtering: info.text_filtering,
            allows_listing: info.allows_listing,
            particle_status: info.particle_status,
        },
    );
    let mut brand = Vec::new();
    crate::write_string(&mut brand, "magnetite");
    add(
        out,
        "play/custom_payload_out",
        CustomPayloadPlay {
            channel: "minecraft:brand".into(),
            data: brand.clone(),
        },
    );
    add(
        out,
        "play/custom_payload_in",
        CustomPayloadPlayIn {
            channel: "minecraft:brand".into(),
            data: brand,
        },
    );

    // Plain
    add(out, "play/start_configuration", StartConfiguration);
    add(
        out,
        "play/configuration_acknowledged",
        ConfigurationAcknowledged,
    );
    add(out, "play/low_disk_space_warning", LowDiskSpaceWarning);
    add(
        out,
        "play/ping_request",
        PingRequestPlay { time: 123456789 },
    );
    add(
        out,
        "play/pong_response",
        PongResponsePlay { time: 123456789 },
    );
}
