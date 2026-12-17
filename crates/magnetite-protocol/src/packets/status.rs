use crate::{Decode, Encode, empty_packet, packet};
use magnetite_data::packets::status::{clientbound as cb, serverbound as sb};

empty_packet!(
    /// Asks for the server list entry.
    StatusRequest
);
packet!(StatusRequest, Status, Serverbound, sb::STATUS_REQUEST);

/// Server list JSON.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct StatusResponse {
    /// Status JSON.
    pub json: String,
}
packet!(StatusResponse, Status, Clientbound, cb::STATUS_RESPONSE);

/// Latency probe.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PingRequest {
    /// Client time.
    pub time: i64,
}
packet!(PingRequest, Status, Serverbound, sb::PING_REQUEST);

/// Latency reply.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PongResponse {
    /// Echoed time.
    pub time: i64,
}
packet!(PongResponse, Status, Clientbound, cb::PONG_RESPONSE);

pub(crate) fn samples(out: &mut Vec<crate::samples::Sample>) {
    use crate::samples::add;
    add(out, "status/status_request", StatusRequest);
    let json = r#"{"description":"A Minecraft Server","players":{"max":20,"online":0},"version":{"name":"26.4.1","protocol":779}}"#;
    add(
        out,
        "status/status_response",
        StatusResponse { json: json.into() },
    );
    add(out, "status/ping_request", PingRequest { time: 123456789 });
    add(
        out,
        "status/pong_response",
        PongResponse { time: 123456789 },
    );
}
