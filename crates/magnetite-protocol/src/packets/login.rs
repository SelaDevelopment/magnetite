use crate::types::{ByteArray, GameProfile};
use crate::{Decode, DecodeResult, Encode, empty_packet, packet, read_varint, write_varint};
use magnetite_data::packets::login::{clientbound as cb, serverbound as sb};
use uuid::Uuid;

/// Login start.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LoginHello {
    /// Player name.
    #[mc(max = 16)]
    pub name: String,
    /// Client claimed UUID.
    pub uuid: Uuid,
}
packet!(LoginHello, Login, Serverbound, sb::HELLO);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct EncryptionRequest {
    /// Always empty on modern servers.
    #[mc(max = 20)]
    pub server_id: String,
    /// DER public key.
    pub public_key: ByteArray,
    /// Random challenge.
    pub challenge: ByteArray,
    /// Whether the client must authenticate with Mojang.
    pub should_authenticate: bool,
}
packet!(EncryptionRequest, Login, Clientbound, cb::HELLO);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct EncryptionResponse {
    /// RSA encrypted shared secret.
    pub secret: ByteArray,
    /// RSA encrypted challenge.
    pub challenge: ByteArray,
}
packet!(EncryptionResponse, Login, Serverbound, sb::KEY);

/// Enables compression.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LoginCompression {
    /// Threshold in bytes.
    #[mc(varint)]
    pub threshold: i32,
}
packet!(LoginCompression, Login, Clientbound, cb::LOGIN_COMPRESSION);

/// Login success.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LoginFinished {
    /// Final profile.
    pub profile: GameProfile,
    pub session_id: Uuid,
}
packet!(LoginFinished, Login, Clientbound, cb::LOGIN_FINISHED);

/// Disconnect during login.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LoginDisconnect {
    /// Reason as JSON text.
    pub reason_json: String,
}
packet!(LoginDisconnect, Login, Clientbound, cb::LOGIN_DISCONNECT);

empty_packet!(
    /// Client moves to configuration.
    LoginAcknowledged
);
packet!(
    LoginAcknowledged,
    Login,
    Serverbound,
    sb::LOGIN_ACKNOWLEDGED
);

crate::state_copies!("Asks the client for a cookie." {
    /// Cookie key.
    key: String,
} =>
    CookieRequestLogin Login Clientbound cb::COOKIE_REQUEST;
);

crate::state_copies!("Cookie sent back by the client." {
    /// Cookie key.
    key: String,
    /// Cookie data, absent if unknown.
    payload: Option<ByteArray>,
} =>
    CookieResponseLogin Login Serverbound sb::COOKIE_RESPONSE;
);

/// Query sent to the client during login. Vanilla drops the payload when reading.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct CustomQuery {
    #[mc(varint)]
    pub transaction_id: i32,
    /// Channel id.
    pub channel: String,
    /// Payload.
    #[mc(rest)]
    pub data: Vec<u8>,
}
packet!(CustomQuery, Login, Clientbound, cb::CUSTOM_QUERY);

/// Answer to a custom query. Vanilla keeps only whether data is present.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomQueryAnswer {
    pub transaction_id: i32,
    /// Payload, none if the client did not understand the query.
    pub payload: Option<Vec<u8>>,
}

impl Encode for CustomQueryAnswer {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.transaction_id);
        match &self.payload {
            Some(data) => {
                w.push(1);
                w.extend_from_slice(data);
            }
            None => w.push(0),
        }
    }
}

impl Decode for CustomQueryAnswer {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let transaction_id = read_varint(r)?;
        let payload = if bool::decode(r)? {
            let v = r.to_vec();
            *r = &r[r.len()..];
            Some(v)
        } else {
            None
        };
        Ok(Self {
            transaction_id,
            payload,
        })
    }
}
packet!(
    CustomQueryAnswer,
    Login,
    Serverbound,
    sb::CUSTOM_QUERY_ANSWER
);

pub(crate) fn samples(out: &mut Vec<crate::samples::Sample>) {
    use crate::samples::add;
    use crate::types::Property;
    let id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");
    add(
        out,
        "login/hello",
        LoginHello {
            name: "Steve".into(),
            uuid: id,
        },
    );
    add(
        out,
        "login/encryption_request",
        EncryptionRequest {
            server_id: String::new(),
            public_key: ByteArray(vec![1, 2, 3, 4]),
            challenge: ByteArray(vec![9, 8, 7, 6]),
            should_authenticate: true,
        },
    );
    add(
        out,
        "login/encryption_response",
        EncryptionResponse {
            secret: ByteArray(vec![5; 128]),
            challenge: ByteArray(vec![6; 128]),
        },
    );
    add(
        out,
        "login/login_compression",
        LoginCompression { threshold: 256 },
    );
    add(
        out,
        "login/login_finished",
        LoginFinished {
            profile: GameProfile {
                id,
                name: "Steve".into(),
                properties: vec![Property {
                    name: "textures".into(),
                    value: "abc".into(),
                    signature: Some("sig".into()),
                }],
            },
            session_id: id,
        },
    );
    add(
        out,
        "login/login_disconnect",
        LoginDisconnect {
            reason_json: r#""bye""#.into(),
        },
    );
    add(out, "login/login_acknowledged", LoginAcknowledged);
    add(
        out,
        "login/cookie_request",
        CookieRequestLogin {
            key: "minecraft:session".into(),
        },
    );
    add(
        out,
        "login/cookie_response",
        CookieResponseLogin {
            key: "minecraft:session".into(),
            payload: Some(ByteArray(vec![1, 2, 3])),
        },
    );
    add(
        out,
        "login/cookie_response_empty",
        CookieResponseLogin {
            key: "minecraft:session".into(),
            payload: None,
        },
    );
    // Vanilla discards query data, so samples carry none.
    add(
        out,
        "login/custom_query",
        CustomQuery {
            transaction_id: 3,
            channel: "magnetite:query".into(),
            data: Vec::new(),
        },
    );
    add(
        out,
        "login/custom_query_answer",
        CustomQueryAnswer {
            transaction_id: 3,
            payload: Some(Vec::new()),
        },
    );
}
