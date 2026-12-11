#![doc = "Locator bar waypoint packets the bot has seen."]

use magnetite_data::packets::play;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::TrackedWaypoint;

/// Tracked waypoint packets in order.
#[derive(Debug, Default, Clone)]
pub struct WaypointSeen {
    /// Every track, untrack and update received.
    pub packets: Vec<TrackedWaypoint>,
}

impl WaypointSeen {
    pub(crate) fn record(&mut self, id: i32, body: &[u8]) {
        if id == play::clientbound::WAYPOINT
            && let Ok(p) = TrackedWaypoint::decode(&mut &body[..])
        {
            self.packets.push(p);
        }
    }
}
