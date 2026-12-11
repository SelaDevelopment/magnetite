// The vanilla JSON-RPC data shapes, read with the error texts of the DFU JsonOps codecs.

use magnetite_command::lists::{Ban, Profile};
use magnetite_command::rules::{GameRules, Kind, RULES, Value as RuleValue, index_of};
use magnetite_command::{Difficulty, GameMode};
use magnetite_text::Component;
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// A decode result whose error is the vanilla codec message.
pub(crate) type R<T> = Result<T, String>;

/// Source of bans made without one, like vanilla BAN_SOURCE.
pub(crate) const BAN_SOURCE: &str = "Management server";
/// Reason of bans made without one.
pub(crate) const BAN_REASON: &str = "Banned by an operator.";

pub(crate) fn bool_of(v: &Value) -> R<bool> {
    match v {
        Value::Bool(b) => Ok(*b),
        // JsonOps reads a number as a boolean by its low byte.
        Value::Number(_) => Ok(int_of(v)? as i8 != 0),
        _ => Err(format!("Not a boolean: {v}")),
    }
}

pub(crate) fn int_of(v: &Value) -> R<i32> {
    match v {
        Value::Number(n) => Ok(if let Some(i) = n.as_i64() {
            i as i32
        } else if let Some(u) = n.as_u64() {
            u as i32
        } else {
            n.as_f64().map_or(0, |f| f as i128 as i32)
        }),
        Value::Bool(b) => Ok(i32::from(*b)),
        _ => Err(format!("Not a number: {v}")),
    }
}

pub(crate) fn str_of(v: &Value) -> R<String> {
    match v {
        Value::String(s) => Ok(s.clone()),
        _ => Err(format!("Not a string: {v}")),
    }
}

pub(crate) fn list_of<T>(v: &Value, f: fn(&Value) -> R<T>) -> R<Vec<T>> {
    match v {
        Value::Array(a) => a.iter().map(f).collect(),
        _ => Err(format!("Not a json array: {v}")),
    }
}

fn map_of(v: &Value) -> R<&Map<String, Value>> {
    match v {
        Value::Object(m) => Ok(m),
        _ => Err(format!("Not a JSON object: {v}")),
    }
}

// JsonOps treats a null member like a missing one.
fn member<'a>(m: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    m.get(key).filter(|v| !v.is_null())
}

fn required<'a>(m: &'a Map<String, Value>, key: &str) -> R<&'a Value> {
    member(m, key).ok_or_else(|| format!("No key {key} in MapLike[{}]", Value::Object(m.clone())))
}

fn optional<T>(m: &Map<String, Value>, key: &str, f: impl Fn(&Value) -> R<T>) -> R<Option<T>> {
    member(m, key).map(f).transpose()
}

// A lenient optional field drops a value that does not decode.
fn lenient<T>(m: &Map<String, Value>, key: &str, f: impl Fn(&Value) -> R<T>) -> Option<T> {
    member(m, key).and_then(|v| f(v).ok())
}

fn uuid_of(v: &Value) -> R<Uuid> {
    let s = str_of(v)?;
    // Java UUID.fromString wants the dashed form.
    if s.split('-').count() == 5
        && let Ok(u) = Uuid::parse_str(&s)
    {
        return Ok(u);
    }
    Err(format!("Invalid UUID {s}: Invalid UUID string: {s}"))
}

// Reads an ISO 8601 instant like ISO_INSTANT, as milliseconds since 1970 like a Java Date.
fn instant_of(v: &Value) -> R<i64> {
    let s = str_of(v)?;
    let b = s.as_bytes();
    let digits =
        |r: std::ops::Range<usize>| b.get(r).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let mut ok = b.len() >= 20
        && digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && matches!(b[10], b'T' | b't')
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19);
    let mut millis = 0;
    let mut offset = 0;
    if ok {
        let mut rest = &s[19..];
        if let Some(frac) = rest.strip_prefix('.') {
            let n = frac.bytes().take_while(u8::is_ascii_digit).count();
            ok &= (1..=9).contains(&n);
            millis = format!("{:0<3}", &frac[..n.min(3)])
                .parse::<i64>()
                .unwrap_or(0);
            rest = &frac[n..];
        }
        let is_offset = |o: &str| {
            let o = o.as_bytes();
            o.len() == 6
                && matches!(o[0], b'+' | b'-')
                && o[1..3].iter().all(u8::is_ascii_digit)
                && o[3] == b':'
                && o[4..6].iter().all(u8::is_ascii_digit)
        };
        if is_offset(rest) {
            let n = |r: std::ops::Range<usize>| rest[r].parse::<i64>().unwrap_or(0);
            let sign = if rest.starts_with('-') { -1 } else { 1 };
            offset = sign * (n(1..3) * 3600 + n(4..6) * 60);
        } else {
            ok &= rest == "Z" || rest == "z";
        }
    }
    if ok {
        let n = |r: std::ops::Range<usize>| s[r].parse::<i64>().unwrap_or(0);
        let at = magnetite_command::lists::from_utc_parts(
            (n(0..4), n(5..7), n(8..10)),
            (n(11..13), n(14..16), n(17..19)),
        );
        Ok(at + millis - offset * 1000)
    } else {
        Err(format!("Text '{s}' could not be parsed at index 0"))
    }
}

/// A player named by id, name or both.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct PlayerRef {
    pub id: Option<Uuid>,
    pub name: Option<String>,
}

pub(crate) fn player_of(v: &Value) -> R<PlayerRef> {
    let m = map_of(v)?;
    Ok(PlayerRef {
        id: optional(m, "id", uuid_of)?,
        name: optional(m, "name", str_of)?,
    })
}

/// A player as vanilla PlayerDto writes it.
pub(crate) fn player_json(id: Uuid, name: &str) -> Value {
    json!({"id": id.to_string(), "name": name})
}

/// A player reference written back with only the fields it had.
pub(crate) fn player_ref_json(p: &PlayerRef) -> Value {
    let mut m = Map::new();
    if let Some(id) = p.id {
        m.insert("id".into(), json!(id.to_string()));
    }
    if let Some(name) = &p.name {
        m.insert("name".into(), json!(name));
    }
    Value::Object(m)
}

/// A moment as DateTimeFormatter.ISO_INSTANT writes a Java Date, milliseconds only when set.
pub(crate) fn instant_json(ms: i64) -> String {
    let ((y, mo, d), (h, mi, s), millis) = magnetite_command::lists::utc_parts(ms);
    let frac = if millis == 0 {
        String::new()
    } else {
        format!(".{millis:03}")
    };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}{frac}Z")
}

// The expiry of a ban object, kept only when it ends.
fn with_expiry(mut v: Value, b: &Ban) -> Value {
    if let Some(e) = b.expires {
        v["expires"] = json!(instant_json(e));
    }
    v
}

/// A user ban as the client sent it.
pub(crate) struct UserBanIn {
    pub player: PlayerRef,
    pub reason: Option<String>,
    pub source: Option<String>,
    pub expires: Option<i64>,
}

pub(crate) fn user_ban_of(v: &Value) -> R<UserBanIn> {
    let m = map_of(v)?;
    let player = player_of(required(m, "player")?)?;
    let reason = optional(m, "reason", str_of)?;
    let source = optional(m, "source", str_of)?;
    let expires = optional(m, "expires", instant_of)?;
    Ok(UserBanIn {
        player,
        reason,
        source,
        expires,
    })
}

/// A user ban as vanilla UserBanDto writes it.
pub(crate) fn user_ban_json(b: &Ban) -> Option<Value> {
    let p = b.profile.as_ref()?;
    Some(with_expiry(
        json!({"player": player_json(p.uuid, &p.name), "reason": b.reason, "source": b.source}),
        b,
    ))
}

/// An IP ban request that names an address or an online player.
pub(crate) struct IncomingIpBan {
    pub player: Option<PlayerRef>,
    pub ip: Option<String>,
    pub reason: Option<String>,
    pub source: Option<String>,
    pub expires: Option<i64>,
}

pub(crate) fn incoming_ip_ban_of(v: &Value) -> R<IncomingIpBan> {
    let m = map_of(v)?;
    let player = optional(m, "player", player_of)?;
    let ip = optional(m, "ip", str_of)?;
    let reason = optional(m, "reason", str_of)?;
    let source = optional(m, "source", str_of)?;
    let expires = optional(m, "expires", instant_of)?;
    Ok(IncomingIpBan {
        player,
        ip,
        reason,
        source,
        expires,
    })
}

/// An IP ban with its address.
pub(crate) struct IpBanIn {
    pub ip: String,
    pub reason: Option<String>,
    pub source: Option<String>,
    pub expires: Option<i64>,
}

pub(crate) fn ip_ban_of(v: &Value) -> R<IpBanIn> {
    let m = map_of(v)?;
    let ip = str_of(required(m, "ip")?)?;
    let reason = optional(m, "reason", str_of)?;
    let source = optional(m, "source", str_of)?;
    let expires = optional(m, "expires", instant_of)?;
    Ok(IpBanIn {
        ip,
        reason,
        source,
        expires,
    })
}

/// An IP ban as vanilla IpBanDto writes it.
pub(crate) fn ip_ban_json(b: &Ban) -> Option<Value> {
    let ip = b.ip.as_ref()?;
    Some(with_expiry(
        json!({"ip": ip, "reason": b.reason, "source": b.source}),
        b,
    ))
}

/// An operator as the client sent it.
pub(crate) struct OperatorIn {
    pub player: PlayerRef,
    pub level: Option<u8>,
    pub bypass: Option<bool>,
}

pub(crate) fn operator_of(v: &Value) -> R<OperatorIn> {
    let m = map_of(v)?;
    Ok(OperatorIn {
        player: player_of(required(m, "player")?)?,
        level: optional(m, "permissionLevel", permission_level_of)?,
        bypass: optional(m, "bypassesPlayerLimit", bool_of)?,
    })
}

/// A permission level, clamped into range like the vanilla id map.
pub(crate) fn permission_level_of(v: &Value) -> R<u8> {
    Ok(int_of(v)?.clamp(0, 4) as u8)
}

/// An operator as vanilla OperatorDto writes it.
pub(crate) fn operator_json(p: &Profile, level: u8, bypass: bool) -> Value {
    json!({"player": player_json(p.uuid, &p.name), "permissionLevel": level, "bypassesPlayerLimit": bypass})
}

/// A chat message as literal text or a translation key.
pub(crate) struct MessageIn {
    pub literal: Option<String>,
    pub translatable: Option<String>,
    pub params: Option<Vec<String>>,
}

impl MessageIn {
    /// The component, none when the message has neither form.
    pub fn component(&self) -> Option<Component> {
        if let Some(key) = &self.translatable {
            let args = self
                .params
                .iter()
                .flatten()
                .map(|p| Component::text(p.clone()))
                .collect();
            return Some(Component::translate(key.clone(), args));
        }
        self.literal.as_ref().map(|l| Component::text(l.clone()))
    }
}

pub(crate) fn message_of(v: &Value) -> R<MessageIn> {
    let m = map_of(v)?;
    Ok(MessageIn {
        literal: optional(m, "literal", str_of)?,
        translatable: optional(m, "translatable", str_of)?,
        params: lenient(m, "translatableParams", |v| list_of(v, str_of)),
    })
}

/// A kick request.
pub(crate) struct KickIn {
    pub player: PlayerRef,
    pub message: Option<MessageIn>,
}

pub(crate) fn kick_of(v: &Value) -> R<KickIn> {
    let m = map_of(v)?;
    Ok(KickIn {
        player: player_of(required(m, "player")?)?,
        message: optional(m, "message", message_of)?,
    })
}

/// A system message request.
pub(crate) struct SystemMessageIn {
    pub message: MessageIn,
    pub overlay: bool,
    pub receivers: Option<Vec<PlayerRef>>,
}

pub(crate) fn system_message_of(v: &Value) -> R<SystemMessageIn> {
    let m = map_of(v)?;
    Ok(SystemMessageIn {
        message: message_of(required(m, "message")?)?,
        overlay: bool_of(required(m, "overlay")?)?,
        receivers: lenient(m, "receivingPlayers", |v| list_of(v, player_of)),
    })
}

fn enum_of<T>(v: &Value, parse: fn(&str) -> Option<T>) -> R<T> {
    let s = str_of(v)?;
    parse(&s).ok_or_else(|| format!("Unknown element name:{s}"))
}

pub(crate) fn difficulty_of(v: &Value) -> R<Difficulty> {
    enum_of(v, Difficulty::parse)
}

pub(crate) fn game_mode_of(v: &Value) -> R<GameMode> {
    enum_of(v, GameMode::parse)
}

// A game rule id read like the registry name codec.
fn rule_key_of(v: &Value) -> R<usize> {
    let s = str_of(v)?;
    let Some((ns, path)) = super::rpc::identifier(&s) else {
        return Err(format!("Not a valid resource location: {s}"));
    };
    if ns != "minecraft" {
        return Err(format!(
            "Unknown registry key in ResourceKey[minecraft:root / minecraft:game_rule]: {ns}:{path}"
        ));
    }
    index_of(path).ok_or_else(|| {
        format!(
            "Unknown registry key in ResourceKey[minecraft:root / minecraft:game_rule]: {ns}:{path}"
        )
    })
}

/// A game rule update, the rule index and checked value.
pub(crate) fn rule_update_of(v: &Value) -> R<(usize, RuleValue)> {
    let m = map_of(v)?;
    let Some(key) = member(m, "key") else {
        return Err(format!(
            "Input does not contain a key [key]: MapLike[{}]",
            Value::Object(m.clone())
        ));
    };
    let i = rule_key_of(key)?;
    let value = required(m, "value")?;
    let v = match RULES[i].kind {
        Kind::Bool => RuleValue::Bool(bool_of(value)?),
        Kind::Int { min, max } => {
            let x = int_of(value)?;
            if !(min..=max).contains(&x) {
                return Err(format!("Value {x} outside of range [{min}:{max}]"));
            }
            RuleValue::Int(x)
        }
    };
    Ok((i, v))
}

/// A game rule with its type, like the vanilla typed codec.
pub(crate) fn rule_json(i: usize, v: RuleValue) -> Value {
    let key = format!("minecraft:{}", RULES[i].id);
    match v {
        RuleValue::Bool(b) => json!({"key": key, "type": "boolean", "value": b}),
        RuleValue::Int(x) => json!({"key": key, "type": "integer", "value": x}),
    }
}

/// Every rule of a world with its value.
pub(crate) fn rules_json(rules: &GameRules) -> Value {
    Value::Array(
        (0..RULES.len())
            .map(|i| rule_json(i, rules.get(i)))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalars_read_like_json_ops() {
        assert_eq!(bool_of(&json!(true)), Ok(true));
        assert_eq!(bool_of(&json!(2)), Ok(true));
        assert_eq!(bool_of(&json!(256)), Ok(false));
        assert_eq!(bool_of(&json!("x")), Err("Not a boolean: \"x\"".into()));
        assert_eq!(int_of(&json!(3.9)), Ok(3));
        assert_eq!(int_of(&json!(true)), Ok(1));
        assert_eq!(int_of(&json!("3")), Err("Not a number: \"3\"".into()));
        assert_eq!(str_of(&json!(3)), Err("Not a string: 3".into()));
        assert_eq!(
            list_of(&json!({}), str_of),
            Err("Not a json array: {}".into())
        );
    }

    #[test]
    fn players_and_bans() {
        let id = "853c80ef-3c37-49fd-aa49-938b674adae6";
        let p = player_of(&json!({"id": id, "name": null})).expect("player");
        assert_eq!(p.id, Some(Uuid::parse_str(id).expect("uuid")));
        assert_eq!(p.name, None);
        assert!(player_of(&json!({"id": "853c80ef3c3749fdaa49938b674adae6"})).is_err());
        assert_eq!(
            user_ban_of(&json!({"reason": "x"})).err(),
            Some("No key player in MapLike[{\"reason\":\"x\"}]".into())
        );
        let ok = json!({"player": {"name": "a"}, "expires": "2030-01-02T03:04:05.123Z"});
        assert!(user_ban_of(&ok).is_ok());
        let bad = json!({"player": {"name": "a"}, "expires": "tomorrow"});
        assert!(user_ban_of(&bad).is_err());
        assert!(
            ip_ban_of(&json!({"ip": "1.2.3.4", "expires": "2030-01-02T03:04:05+01:00"})).is_ok()
        );
        assert_eq!(permission_level_of(&json!(9)), Ok(4));
        assert_eq!(permission_level_of(&json!(-3)), Ok(0));
    }

    #[test]
    fn messages_and_lenient_fields() {
        let m =
            message_of(&json!({"translatable": "a.b", "translatableParams": 5})).expect("message");
        assert!(m.params.is_none());
        assert!(m.component().is_some());
        let none = message_of(&json!({})).expect("message");
        assert!(none.component().is_none());
        let s = system_message_of(
            &json!({"message": {"literal": "hi"}, "overlay": false, "receivingPlayers": "x"}),
        )
        .expect("system message");
        assert!(s.receivers.is_none());
        assert!(system_message_of(&json!({"message": {"literal": "hi"}})).is_err());
    }

    #[test]
    fn game_rule_updates() {
        let (i, v) =
            rule_update_of(&json!({"key": "keep_inventory", "value": true})).expect("rule");
        assert_eq!(RULES[i].id, "keep_inventory");
        assert_eq!(v, RuleValue::Bool(true));
        assert!(rule_update_of(&json!({"key": "minecraft:random_tick_speed", "value": 7})).is_ok());
        assert_eq!(
            rule_update_of(&json!({"key": "random_tick_speed", "value": -1})).err(),
            Some("Value -1 outside of range [0:2147483647]".into())
        );
        assert!(
            rule_update_of(&json!({"key": "nope", "value": 1}))
                .err()
                .is_some_and(|e| e.starts_with("Unknown registry key"))
        );
        assert!(
            rule_update_of(&json!({"value": 1}))
                .err()
                .is_some_and(|e| e.starts_with("Input does not contain a key [key]"))
        );
        assert_eq!(
            rule_json(i, v),
            json!({"key": "minecraft:keep_inventory", "type": "boolean", "value": true})
        );
        assert_eq!(difficulty_of(&json!("hard")), Ok(Difficulty::Hard));
        assert_eq!(
            game_mode_of(&json!("x")),
            Err("Unknown element name:x".into())
        );
    }
}
