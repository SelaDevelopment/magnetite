// JSON-RPC 2.0 framing of vanilla Connection, JsonRPCUtils and JsonRPCErrors.

use super::methods::{self, Method, Schema};
use serde_json::{Map, Value, json};

/// The vanilla error kinds with their codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Parse,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    Internal,
}

impl Kind {
    fn code(self) -> i32 {
        match self {
            Kind::Parse => -32700,
            Kind::InvalidRequest => -32600,
            Kind::MethodNotFound => -32601,
            Kind::InvalidParams => -32602,
            Kind::Internal => -32603,
        }
    }

    fn message(self) -> &'static str {
        match self {
            Kind::Parse => "Parse error",
            Kind::InvalidRequest => "Invalid Request",
            Kind::MethodNotFound => "Method not found",
            Kind::InvalidParams => "Invalid params",
            Kind::Internal => "Internal error",
        }
    }
}

/// A failed call, the kind and the text vanilla puts in data.
#[derive(Debug, PartialEq)]
pub(crate) struct RpcError {
    pub kind: Kind,
    pub data: Option<String>,
}

impl RpcError {
    /// Bad parameters with the decode message.
    pub fn params(data: impl Into<String>) -> Self {
        Self {
            kind: Kind::InvalidParams,
            data: Some(data.into()),
        }
    }

    /// An unexpected failure, sent without data.
    pub fn internal() -> Self {
        Self {
            kind: Kind::Internal,
            data: None,
        }
    }

    fn request(data: impl Into<String>) -> Self {
        Self {
            kind: Kind::InvalidRequest,
            data: Some(data.into()),
        }
    }
}

/// An error answer, data is left out when blank.
pub(crate) fn error(id: Value, kind: Kind, data: Option<&str>) -> Value {
    let mut e = json!({"code": kind.code(), "message": kind.message()});
    if let Some(d) = data.filter(|d| !d.trim().is_empty()) {
        e["data"] = json!(d);
    }
    json!({"jsonrpc": "2.0", "id": id, "error": e})
}

fn success(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// A server notification, its one parameter goes in an array.
pub(crate) fn notification(name: &str, param: Option<Value>) -> String {
    let mut m = Map::new();
    m.insert("jsonrpc".into(), json!("2.0"));
    m.insert(
        "method".into(),
        json!(format!("minecraft:notification/{name}")),
    );
    if let Some(p) = param {
        m.insert("params".into(), Value::Array(vec![p]));
    }
    Value::Object(m).to_string()
}

/// Splits an identifier into namespace and path, none when a character is not allowed.
pub(crate) fn identifier(s: &str) -> Option<(&str, &str)> {
    let (ns, path) = match s.find(':') {
        Some(0) => ("minecraft", &s[1..]),
        Some(i) => (&s[..i], &s[i + 1..]),
        None => ("minecraft", s),
    };
    let ns_ok = ns
        .bytes()
        .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.'));
    let path_ok = path
        .bytes()
        .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'/'));
    (ns_ok && path_ok).then_some((ns, path))
}

/// What one request object needs.
pub(crate) enum Step {
    /// Answer now, or stay silent.
    Reply(Option<Value>),
    /// Run a method on the game thread, then answer when there is an id.
    Call {
        id: Option<Value>,
        method: &'static Method,
        param: Option<Value>,
    },
}

/// Handles one request object up to the method call, like vanilla handleJsonObject.
pub(crate) fn step(obj: &Map<String, Value>, caller: u32) -> Step {
    let unknown = || {
        tracing::error!("Error while handling rpc request");
        Step::Reply(Some(error(
            Value::Null,
            Kind::Internal,
            Some("Unknown error handling request - check server logs for stack trace"),
        )))
    };
    let id = obj.get("id");
    let method = match obj.get("method") {
        None => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(b.to_string()),
        Some(_) => return unknown(),
    };
    let result = obj.get("result");
    let error_obj = match obj.get("error") {
        None => None,
        Some(Value::Object(e)) => Some(e),
        Some(_) => return unknown(),
    };
    match (&method, result, error_obj) {
        (Some(method), None, None) => {
            if id.is_some_and(|id| !matches!(id, Value::Null | Value::Number(_) | Value::String(_)))
            {
                return Step::Reply(Some(error(
                    Value::Null,
                    Kind::InvalidRequest,
                    Some("Invalid request id - only String, Number and NULL supported"),
                )));
            }
            request(id.cloned(), method, obj.get("params"), caller)
        }
        (None, Some(result), None) if id.is_some() => {
            let id = id.unwrap_or(&Value::Null);
            if id.is_number() {
                tracing::warn!("Received unknown response (id: {id}): {result}");
            } else {
                tracing::warn!("Received respose {result} with id {id} we did not request");
            }
            Step::Reply(None)
        }
        (None, None, Some(e)) => {
            let shown_id = id.map_or("null".to_owned(), |i| i.to_string());
            let shown = serde_json::Value::Object(e.clone()).to_string();
            tracing::error!("Received error (id: {shown_id}): {shown}");
            Step::Reply(None)
        }
        _ => Step::Reply(Some(error(
            id.cloned().unwrap_or(Value::Null),
            Kind::InvalidRequest,
            None,
        ))),
    }
}

// Finds the method and checks the parameter shape, like dispatchIncomingRequest and apply.
fn request(id: Option<Value>, name: &str, params: Option<&Value>, caller: u32) -> Step {
    let found = lookup(name).and_then(|m| match m {
        Found::Discover => parameterless(params).map(|()| None),
        Found::Method(m) => param(m, params).map(|p| Some((m, p))),
    });
    match found {
        Ok(Some((method, param))) => Step::Call { id, method, param },
        Ok(None) => Step::Reply(id.map(|id| success(id, discover().clone()))),
        Err(e) => {
            if e.kind == Kind::InvalidParams {
                tracing::debug!("RPC Connection #{caller}: Invalid parameter invocation {name}");
            }
            Step::Reply(id.map(|id| error(id, e.kind, e.data.as_deref())))
        }
    }
}

/// The answer to a finished call.
pub(crate) fn answer(id: Value, result: Result<Value, RpcError>) -> Value {
    match result {
        Ok(v) => success(id, v),
        Err(e) => error(id, e.kind, e.data.as_deref()),
    }
}

enum Found {
    Discover,
    Method(&'static Method),
}

fn lookup(name: &str) -> Result<Found, RpcError> {
    let Some((ns, path)) = identifier(name) else {
        return Err(RpcError::request(format!(
            "Failed to parse method value: {name}"
        )));
    };
    if ns == "minecraft" {
        if path == "rpc.discover" {
            return Ok(Found::Discover);
        }
        if let Some(m) = methods::METHODS.iter().find(|m| m.name == path) {
            return Ok(Found::Method(m));
        }
    }
    Err(RpcError {
        kind: Kind::MethodNotFound,
        data: Some(format!("Method not found: {name}")),
    })
}

fn parameterless(params: Option<&Value>) -> Result<(), RpcError> {
    match params {
        None => Ok(()),
        Some(Value::Array(a)) if a.is_empty() => Ok(()),
        _ => Err(RpcError::params("Expected no params, or an empty array")),
    }
}

fn param(m: &Method, params: Option<&Value>) -> Result<Option<Value>, RpcError> {
    let Some((name, _)) = m.param else {
        return parameterless(params).map(|()| None);
    };
    match params {
        Some(Value::Object(o)) => match o.get(name) {
            Some(v) => Ok(Some(v.clone())),
            None => Err(RpcError::params(format!(
                "Params passed by-name, but expected param [{name}] does not exist"
            ))),
        },
        Some(Value::Array(a)) if a.len() == 1 => Ok(Some(a[0].clone())),
        Some(Value::Array(_)) => Err(RpcError::params(
            "Expected exactly one element in the params array",
        )),
        _ => Err(RpcError::params("Expected params as array or named")),
    }
}

/// The OpenRPC document of rpc.discover, built once.
pub(crate) fn discover() -> &'static Value {
    static DOC: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    DOC.get_or_init(|| {
        let info = |name: String, description: &str, param: Option<(&str, Schema)>| {
            let params: Vec<Value> = param
                .iter()
                .map(|(n, s)| json!({"name": n, "schema": s.json(), "required": true}))
                .collect();
            json!({"name": name, "description": description, "params": params})
        };
        let mut list = Vec::new();
        for m in methods::METHODS {
            let mut v = info(format!("minecraft:{}", m.name), m.description, m.param);
            let (rn, rs) = m.result;
            v["result"] = json!({"name": rn, "schema": rs.json()});
            list.push(v);
        }
        for (name, description, param) in methods::NOTIFICATIONS {
            list.push(info(
                format!("minecraft:notification/{name}"),
                description,
                *param,
            ));
        }
        let schemas: Map<String, Value> = methods::COMPONENTS
            .iter()
            .map(|(n, s)| ((*n).to_owned(), s.json()))
            .collect();
        json!({
            "openrpc": "1.3.2",
            "info": {"title": "Minecraft Server JSON-RPC", "version": "3.1.0"},
            "methods": list,
            "components": {"schemas": schemas},
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(v: Value) -> Option<Value> {
        let Value::Object(o) = v else {
            panic!("object")
        };
        match step(&o, 1) {
            Step::Reply(r) => r,
            Step::Call { .. } => panic!("call"),
        }
    }

    fn code(v: &Option<Value>) -> i64 {
        v.as_ref().expect("reply")["error"]["code"]
            .as_i64()
            .expect("code")
    }

    #[test]
    fn identifiers_parse_like_vanilla() {
        assert_eq!(identifier("allowlist"), Some(("minecraft", "allowlist")));
        assert_eq!(identifier(":a/b"), Some(("minecraft", "a/b")));
        assert_eq!(identifier("x:rpc.discover"), Some(("x", "rpc.discover")));
        assert_eq!(identifier("Bad"), None);
        assert_eq!(identifier("a b"), None);
    }

    #[test]
    fn request_errors_like_connection() {
        let r = reply(json!({"jsonrpc": "2.0", "id": 1, "method": "nope/x"}));
        assert_eq!(code(&r), -32601);
        assert_eq!(
            r.as_ref().expect("r")["error"]["data"],
            "Method not found: nope/x"
        );
        let r = reply(json!({"id": 2, "method": "BAD"}));
        assert_eq!(code(&r), -32600);
        assert_eq!(r.as_ref().expect("r")["id"], 2);
        let r = reply(json!({"id": [1], "method": "players"}));
        assert_eq!(code(&r), -32600);
        assert_eq!(r.as_ref().expect("r")["id"], Value::Null);
        let r = reply(json!({"id": 3, "method": "players", "params": {}}));
        assert_eq!(code(&r), -32602);
        let r = reply(json!({"id": 4, "method": "allowlist/add", "params": {"x": 1}}));
        assert_eq!(
            r.as_ref().expect("r")["error"]["data"],
            "Params passed by-name, but expected param [add] does not exist"
        );
        let r = reply(json!({"id": 5, "method": "allowlist/add", "params": [1, 2]}));
        assert_eq!(
            r.as_ref().expect("r")["error"]["data"],
            "Expected exactly one element in the params array"
        );
        let r = reply(json!({"id": 6, "method": "allowlist/add"}));
        assert_eq!(
            r.as_ref().expect("r")["error"]["data"],
            "Expected params as array or named"
        );
        assert_eq!(code(&reply(json!({"id": 7}))), -32600);
        assert_eq!(code(&reply(json!({"method": {}}))), -32603);
        // Notifications and responses stay silent.
        assert!(reply(json!({"method": "nope"})).is_none());
        assert!(reply(json!({"id": 1, "result": 5})).is_none());
        assert!(reply(json!({"id": 1, "error": {"code": 1}})).is_none());
        let r = reply(json!({"id": null, "method": "nope"}));
        assert_eq!(r.as_ref().expect("r")["id"], Value::Null);
        let r = reply(json!({"id": "a", "method": "rpc.discover", "params": []}));
        assert_eq!(r.as_ref().expect("r")["result"]["openrpc"], "1.3.2");
        assert_eq!(
            error(json!(1), Kind::Internal, Some("  ")),
            json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32603, "message": "Internal error"}})
        );
    }

    #[test]
    fn notifications_wrap_their_parameter() {
        assert_eq!(
            notification("server/started", None),
            r#"{"jsonrpc":"2.0","method":"minecraft:notification/server/started"}"#
        );
        let v: Value =
            serde_json::from_str(&notification("ip_bans/removed", Some(json!("1.2.3.4"))))
                .expect("json");
        assert_eq!(v["params"], json!(["1.2.3.4"]));
    }

    #[test]
    fn discover_matches_vanilla_report() {
        let doc = discover();
        assert_eq!(doc["methods"].as_array().map(Vec::len), Some(89));
        // The report of the vanilla data generator, present in developer checkouts.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../generated/vanilla/reports/json-rpc-api-schema.json");
        if let Ok(text) = std::fs::read_to_string(&path) {
            let vanilla: Value = serde_json::from_str(&text).expect("report");
            assert_eq!(doc, &vanilla);
        } else {
            magnetite_data::skip_test("the vanilla reports are missing, run cargo xtask extract");
        }
    }
}
