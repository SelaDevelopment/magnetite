// Plugin packet pipelines through the Java bridge.

use magnetite_jvm::Bridge;
use magnetite_net::{PipeEvent, Pipelines};
use std::net::SocketAddr;
use std::sync::Arc;

/// Routes hooked connections through the Java channel pipelines.
struct JvmPipelines(Bridge);

// The raw IP bytes followed by the port in two big endian bytes.
pub(crate) fn address(a: SocketAddr) -> Vec<u8> {
    let mut out = match a.ip() {
        std::net::IpAddr::V4(ip) => ip.octets().to_vec(),
        std::net::IpAddr::V6(ip) => ip.octets().to_vec(),
    };
    out.extend_from_slice(&a.port().to_be_bytes());
    out
}

impl Pipelines for JvmPipelines {
    fn open(&self, id: u64, remote: SocketAddr, local: SocketAddr) -> bool {
        self.0.channel_open(id, &address(remote), &address(local))
    }

    fn inbound(&self, id: u64, batch: &[u8]) {
        self.0.channel_frames(id, 0, batch);
    }

    fn outbound(&self, id: u64, batch: &[u8]) {
        self.0.channel_frames(id, 1, batch);
    }

    fn event(&self, id: u64, event: PipeEvent) {
        let (kind, value) = match event {
            PipeEvent::Close => (0, 0),
            PipeEvent::Compression(t) => (1, t.map_or(-1, |t| t as i64)),
            PipeEvent::Encryption => (2, 0),
            PipeEvent::Play => (3, 0),
            PipeEvent::Confirm => (4, 0),
        };
        self.0.channel_event(id, kind, value);
    }
}

/// Host call for the pipeline of a player connection.
pub(crate) const PLAYER_PIPELINE: i32 = 161;

/// Sub operations of the player pipeline call.
pub(crate) mod sub {
    /// The id of the passive channel of a player.
    pub const ATTACH: i32 = 0;
    /// Routes the frames of the player through its pipeline from the next packet on.
    pub const HOOK: i32 = 1;
    /// Puts the calling thread below the tick.
    pub const LOWER: i32 = 2;
}

impl crate::host::GameHost {
    /// Answers the player pipeline call. The input is the entity id and the sub op.
    pub(crate) fn player_pipeline(
        &self,
        r: &mut magnetite_jvm::wire::WireReader<'_>,
        w: &mut magnetite_jvm::wire::WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let op = r.int().ok_or(-1)?;
        if op == sub::LOWER {
            magnetite_lattice::lower_thread();
            return Ok(());
        }
        let link = self.player(id).ok_or(-1)?.link.clone();
        match op {
            sub::ATTACH => {
                let hooked = link.pipe_id() != 0;
                let (threshold, encrypted) = link.codec();
                w.long(link.reserve_pipe() as i64)
                    .int(i32::from(hooked))
                    .int(threshold.map_or(-1, |t| t.min(i32::MAX as usize) as i32))
                    .int(i32::from(encrypted));
            }
            sub::HOOK => {
                let pipes = self.net.get().and_then(|n| n.pipelines()).ok_or(-2)?;
                let pipe = link.hook(pipes).map_err(|e| match e {
                    magnetite_net::HookError::NotHookable => -2,
                    magnetite_net::HookError::Closed => -1,
                })?;
                w.long(pipe as i64);
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

/// Offers new connections to plugin channel listeners once the bridge runs.
pub(crate) fn install(net: &magnetite_net::Net, bridge: Bridge) {
    magnetite_jvm::set_channel_sink(magnetite_net::emit_frames);
    net.set_pipelines(Arc::new(JvmPipelines(bridge)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_end_with_the_port() {
        let a: SocketAddr = "10.1.2.3:25565".parse().unwrap();
        assert_eq!(address(a), vec![10, 1, 2, 3, 0x63, 0xdd]);
        let b: SocketAddr = "[::1]:80".parse().unwrap();
        assert_eq!(address(b).len(), 18);
    }
}
