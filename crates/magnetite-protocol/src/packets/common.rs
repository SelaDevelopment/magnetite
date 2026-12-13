// Packets shared by configuration and play, plus the remaining configuration packets.

use crate::samples::{Sample, add};
use crate::types::ByteArray;
use crate::{
    Decode, DecodeResult, Encode, empty_packet, packet, read_len, read_varint, take, write_varint,
};
use magnetite_data::packets::configuration::{clientbound as cb, serverbound as sb};
use magnetite_nbt::Tag;
use magnetite_text::Component;
use uuid::Uuid;

/// Optional NBT sent with a length prefix.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LengthPrefixedTag(pub Option<Tag>);

impl Encode for LengthPrefixedTag {
    fn encode(&self, w: &mut Vec<u8>) {
        let mut inner = Vec::new();
        magnetite_nbt::write_network(&mut inner, self.0.as_ref());
        write_varint(w, inner.len() as i32);
        w.extend_from_slice(&inner);
    }
}

impl Decode for LengthPrefixedTag {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let n = read_len(r, 65536)?;
        let mut inner = take(r, n)?;
        Ok(Self(magnetite_nbt::read_network(&mut inner)?))
    }
}

/// Link label, either a known type or custom text.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerLinkKind {
    /// Known type id from 0 bug report to 9 announcements.
    Known(i32),
    /// Custom label.
    Custom(Component),
}

impl Encode for ServerLinkKind {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Known(id) => {
                w.push(1);
                write_varint(w, *id);
            }
            Self::Custom(c) => {
                w.push(0);
                c.encode(w);
            }
        }
    }
}

impl Decode for ServerLinkKind {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(if bool::decode(r)? {
            Self::Known(read_varint(r)?)
        } else {
            Self::Custom(Component::decode(r)?)
        })
    }
}

/// One server link.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ServerLinkEntry {
    /// Label.
    pub kind: ServerLinkKind,
    /// Link url.
    pub url: String,
}

crate::state_copies!("Asks the client for a cookie." {
    /// Cookie key.
    key: String,
} =>
    CookieRequestConfig Configuration Clientbound cb::COOKIE_REQUEST;
);

crate::state_copies!("Cookie sent back by the client." {
    /// Cookie key.
    key: String,
    /// Cookie data, absent if unknown.
    payload: Option<ByteArray>,
} =>
    CookieResponseConfig Configuration Serverbound sb::COOKIE_RESPONSE;
);

crate::state_copies!("Stores a cookie on the client." {
    /// Cookie key.
    key: String,
    /// Cookie data up to 5120 bytes.
    payload: ByteArray,
} =>
    StoreCookieConfig Configuration Clientbound cb::STORE_COOKIE;
);

crate::state_copies!("Extra details for crash reports." {
    /// Key and value pairs.
    details: Vec<(String, String)>,
} =>
    CustomReportDetailsConfig Configuration Clientbound cb::CUSTOM_REPORT_DETAILS;
);

crate::state_copies!("Ping the client must answer with a pong." {
    /// Id to echo.
    id: i32,
} =>
    PingConfig Configuration Clientbound cb::PING;
);

crate::state_copies!("Answer to a ping." {
    /// Echoed id.
    id: i32,
} =>
    PongConfig Configuration Serverbound sb::PONG;
);

crate::state_copies!("Post processing effects to apply." {
    /// Effect ids.
    effects: Vec<String>,
} =>
    PostEffectsConfig Configuration Clientbound cb::POST_EFFECTS;
);

crate::state_copies!("Removes a resource pack or all of them." {
    /// Pack id, none for all.
    id: Option<Uuid>,
} =>
    ResourcePackPopConfig Configuration Clientbound cb::RESOURCE_PACK_POP;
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
    ResourcePackPushConfig Configuration Clientbound cb::RESOURCE_PACK_PUSH;
);

crate::state_copies!("Server links shown in the pause menu." {
    links: Vec<ServerLinkEntry>,
} =>
    ServerLinksConfig Configuration Clientbound cb::SERVER_LINKS;
);

crate::state_copies!("Shows a dialog. Configuration has no registry, so it is always inline NBT." {
    /// Dialog as NBT.
    dialog: Tag,
} =>
    ShowDialogConfig Configuration Clientbound cb::SHOW_DIALOG;
);

crate::state_copies!("Moves the client to another server." {
    /// Host name.
    host: String,
    #[mc(varint)]
    port: i32,
    /// String properties for the target server.
    properties: Vec<(String, String)>,
} =>
    TransferConfig Configuration Clientbound cb::TRANSFER;
);

crate::state_copies!("Client resource pack status." {
    /// Pack id.
    id: Uuid,
    /// 0 loaded, 1 declined, 2 failed download, 3 accepted, 4 downloaded, 5 invalid url, 6 failed reload, 7 discarded.
    #[mc(varint)]
    action: i32,
} =>
    ResourcePackConfig Configuration Serverbound sb::RESOURCE_PACK;
);

crate::state_copies!("Click on a custom dialog action." {
    /// Action id.
    id: String,
    /// Optional payload.
    payload: LengthPrefixedTag,
} =>
    CustomClickActionConfig Configuration Serverbound sb::CUSTOM_CLICK_ACTION;
);

empty_packet!(
    /// Closes the open dialog.
    ClearDialogConfig
);
packet!(
    ClearDialogConfig,
    Configuration,
    Clientbound,
    cb::CLEAR_DIALOG
);

empty_packet!(
    /// Clears the chat.
    ResetChat
);
packet!(ResetChat, Configuration, Clientbound, cb::RESET_CHAT);

/// Dialog as inline NBT, a notice with one text.
pub(crate) fn sample_dialog_tag() -> Tag {
    Tag::Compound(magnetite_nbt::compound! {
        "type" => "minecraft:notice",
        "title" => "Hello",
    })
}

/// First dialog of the synced registry.
pub(crate) fn sample_dialog_ref() -> i32 {
    let reg = magnetite_data::network::registry("minecraft:dialog").unwrap();
    reg.id_of(&reg.entries[0].id).unwrap() as i32
}

pub(crate) fn samples(out: &mut Vec<Sample>) {
    let id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");
    add(
        out,
        "configuration/cookie_request",
        CookieRequestConfig {
            key: "minecraft:session".into(),
        },
    );
    add(
        out,
        "configuration/cookie_response",
        CookieResponseConfig {
            key: "minecraft:session".into(),
            payload: Some(ByteArray(vec![1, 2, 3])),
        },
    );
    add(
        out,
        "configuration/cookie_response_empty",
        CookieResponseConfig {
            key: "minecraft:session".into(),
            payload: None,
        },
    );
    add(
        out,
        "configuration/store_cookie",
        StoreCookieConfig {
            key: "minecraft:session".into(),
            payload: ByteArray(vec![9; 16]),
        },
    );
    add(
        out,
        "configuration/custom_report_details",
        CustomReportDetailsConfig {
            details: vec![
                ("build".into(), "magnetite".into()),
                ("mode".into(), "test".into()),
            ],
        },
    );
    add(out, "configuration/ping", PingConfig { id: 7 });
    add(out, "configuration/pong", PongConfig { id: 7 });
    add(
        out,
        "configuration/post_effects",
        PostEffectsConfig {
            effects: vec!["minecraft:blur".into(), "minecraft:invert".into()],
        },
    );
    add(
        out,
        "configuration/resource_pack_pop",
        ResourcePackPopConfig { id: Some(id) },
    );
    add(
        out,
        "configuration/resource_pack_pop_all",
        ResourcePackPopConfig { id: None },
    );
    add(
        out,
        "configuration/resource_pack_push",
        ResourcePackPushConfig {
            id,
            url: "https://example.com/pack.zip".into(),
            hash: "0123456789abcdef0123456789abcdef01234567".into(),
            required: true,
            prompt: Some(Component::text("Please accept")),
        },
    );
    add(
        out,
        "configuration/resource_pack_push_plain",
        ResourcePackPushConfig {
            id,
            url: "https://example.com/pack.zip".into(),
            hash: String::new(),
            required: false,
            prompt: None,
        },
    );
    add(
        out,
        "configuration/server_links",
        ServerLinksConfig {
            links: vec![
                ServerLinkEntry {
                    kind: ServerLinkKind::Known(6),
                    url: "https://example.com".into(),
                },
                ServerLinkEntry {
                    kind: ServerLinkKind::Custom(Component::text("Wiki")),
                    url: "https://example.com/wiki".into(),
                },
            ],
        },
    );
    add(
        out,
        "configuration/show_dialog",
        ShowDialogConfig {
            dialog: sample_dialog_tag(),
        },
    );
    add(
        out,
        "configuration/transfer",
        TransferConfig {
            host: "play.example.com".into(),
            port: 25565,
            properties: vec![("from".into(), "lobby".into())],
        },
    );
    add(
        out,
        "configuration/resource_pack",
        ResourcePackConfig { id, action: 3 },
    );
    add(
        out,
        "configuration/custom_click_action",
        CustomClickActionConfig {
            id: "magnetite:button".into(),
            payload: LengthPrefixedTag(Some(Tag::Compound(
                magnetite_nbt::compound! { "value" => 5i32 },
            ))),
        },
    );
    add(
        out,
        "configuration/custom_click_action_empty",
        CustomClickActionConfig {
            id: "magnetite:button".into(),
            payload: LengthPrefixedTag(None),
        },
    );
    add(out, "configuration/clear_dialog", ClearDialogConfig);
    add(out, "configuration/reset_chat", ResetChat);
}
