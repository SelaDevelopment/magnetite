use crate::types::{ByteArray, GameProfile};
use crate::{
    Decode, DecodeResult, Encode, empty_packet, packet, read_bytes, read_varint, take, write_bytes,
    write_varint,
};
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

/// Largest X.509 encoded key vanilla reads.
pub const MAX_KEY_BYTES: usize = 384;
/// Length of the integrity signature that proves both sides derived the same keys.
pub const KEY_SIGNATURE_BYTES: usize = 32;
/// Connection option that turns on encryption.
pub const OPTION_ENCRYPTION: u8 = 1;
/// Connection option that turns on compression.
pub const OPTION_COMPRESSION: u8 = 2;

/// Starts the key exchange of an online mode login.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyRequest {
    /// Per connection salt mixed into every derived key.
    pub salt: i64,
    /// Name of the server side of the exchange.
    pub server_id: String,
    /// X.509 encoded X25519 public key of the server.
    pub server_key: Vec<u8>,
    /// Whether the client must authenticate with Mojang.
    pub should_authenticate: bool,
}

impl Encode for KeyRequest {
    fn encode(&self, w: &mut Vec<u8>) {
        self.salt.encode(w);
        self.server_id.encode(w);
        write_bytes(w, &self.server_key);
        self.should_authenticate.encode(w);
    }
}

impl Decode for KeyRequest {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let salt = i64::decode(r)?;
        let server_id = crate::read_string(r, 20)?;
        let server_key = read_bytes(r, MAX_KEY_BYTES)?;
        Ok(Self {
            salt,
            server_id,
            server_key,
            should_authenticate: bool::decode(r)?,
        })
    }
}
packet!(KeyRequest, Login, Clientbound, cb::KEY);

/// The client half of the key exchange.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyResponse {
    /// X.509 encoded X25519 public key of the client.
    pub client_key: Vec<u8>,
    /// Integrity digest the client computed from the derived keys.
    pub signature: [u8; KEY_SIGNATURE_BYTES],
}

impl Encode for KeyResponse {
    fn encode(&self, w: &mut Vec<u8>) {
        write_bytes(w, &self.client_key);
        w.extend_from_slice(&self.signature);
    }
}

impl Decode for KeyResponse {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let client_key = read_bytes(r, MAX_KEY_BYTES)?;
        let signature = take(r, KEY_SIGNATURE_BYTES)?.try_into().unwrap();
        Ok(Self {
            client_key,
            signature,
        })
    }
}
packet!(KeyResponse, Login, Serverbound, sb::KEY);

/// Tells the client the threshold that compression will use once it is on.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetupCompression {
    /// Threshold in bytes.
    #[mc(varint)]
    pub threshold: i32,
}
packet!(SetupCompression, Login, Clientbound, cb::SETUP_COMPRESSION);

/// Asks the client to turn on connection options, answered by options applied.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ApplyOptions {
    /// Option flags.
    pub options: u8,
}
packet!(ApplyOptions, Login, Clientbound, cb::APPLY_OPTIONS);

empty_packet!(
    /// The client turned on the options it was asked to, and both sides switch now.
    OptionsApplied
);
packet!(OptionsApplied, Login, Serverbound, sb::OPTIONS_APPLIED);

/// Login success.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LoginFinished {
    /// Final profile.
    pub profile: GameProfile,
    pub session_id: Uuid,
    /// Options both sides turn on once the client acknowledges the login.
    pub options: u8,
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
        "login/key",
        KeyRequest {
            salt: -42,
            server_id: "server".into(),
            server_key: crate::crypto::x509_x25519(&[7; 32]),
            should_authenticate: true,
        },
    );
    add(
        out,
        "login/key_response",
        KeyResponse {
            client_key: crate::crypto::x509_x25519(&[9; 32]),
            signature: [5; KEY_SIGNATURE_BYTES],
        },
    );
    add(
        out,
        "login/setup_compression",
        SetupCompression { threshold: 256 },
    );
    add(
        out,
        "login/apply_options",
        ApplyOptions {
            options: OPTION_ENCRYPTION,
        },
    );
    add(out, "login/options_applied", OptionsApplied);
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
            options: OPTION_COMPRESSION,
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
