// Hooks a connection into the plugin packet pipeline after play.

use crate::pipe::{self, Down, Pipelines, Up, Wire};
use parking_lot::Mutex;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use tokio::sync::{Notify, mpsc};

/// Why a connection could not be hooked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookError {
    /// Nothing carries this connection that could route it.
    NotHookable,
    /// The connection already closed.
    Closed,
}

// A switch the session tasks have not picked up yet.
struct Pending {
    wire: Arc<Wire>,
    up: Option<mpsc::UnboundedReceiver<Up>>,
    down: Option<mpsc::UnboundedReceiver<Down>>,
}

/// Pipeline state of one connection.
pub(crate) struct LateState {
    // The pipeline id once hooked.
    pipe: AtomicU64,
    // The id a passive channel uses until the connection is hooked.
    reserved: AtomicU64,
    pending: Mutex<Option<Pending>>,
    wake: Notify,
    hookable: bool,
    // The compression threshold or minus one.
    threshold: AtomicI64,
    encrypted: AtomicBool,
}

impl Default for LateState {
    fn default() -> Self {
        Self::new(0, true)
    }
}

impl fmt::Debug for LateState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LateState")
            .field("pipe", &self.pipe)
            .field("reserved", &self.reserved)
            .finish_non_exhaustive()
    }
}

// A connection may end before its session picks up a switch.
impl Drop for LateState {
    fn drop(&mut self) {
        self.abandon();
    }
}

impl LateState {
    pub(crate) fn new(pipe: u64, hookable: bool) -> Self {
        Self {
            pipe: AtomicU64::new(pipe),
            reserved: AtomicU64::new(0),
            pending: Mutex::new(None),
            wake: Notify::new(),
            hookable,
            threshold: AtomicI64::new(-1),
            encrypted: AtomicBool::new(false),
        }
    }

    pub(crate) fn set_codec(&self, threshold: Option<usize>, encrypted: bool) {
        self.threshold
            .store(threshold.map_or(-1, |t| t as i64), Ordering::Relaxed);
        self.encrypted.store(encrypted, Ordering::Relaxed);
    }

    pub(crate) fn pipe(&self) -> u64 {
        self.pipe.load(Ordering::Relaxed)
    }

    pub(crate) fn reserve(&self) -> u64 {
        let hooked = self.pipe();
        if hooked != 0 {
            return hooked;
        }
        let fresh = pipe::next_id();
        match self
            .reserved
            .compare_exchange(0, fresh, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => fresh,
            Err(known) => known,
        }
    }

    pub(crate) fn reserved(&self) -> u64 {
        self.reserved.load(Ordering::Relaxed)
    }

    pub(crate) fn codec(&self) -> (Option<usize>, bool) {
        let t = self.threshold.load(Ordering::Relaxed);
        (
            usize::try_from(t).ok(),
            self.encrypted.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn hook(&self, pipes: &Arc<dyn Pipelines>, closed: bool) -> Result<u64, HookError> {
        if !self.hookable {
            return Err(HookError::NotHookable);
        }
        if closed {
            return Err(HookError::Closed);
        }
        let mut pending = self.pending.lock();
        let hooked = self.pipe();
        if hooked != 0 {
            return Ok(hooked);
        }
        let id = self.reserve();
        let (wire, up, down) = pipe::late_wire(pipes, id);
        *pending = Some(Pending {
            wire,
            up: Some(up),
            down: Some(down),
        });
        self.pipe.store(id, Ordering::Relaxed);
        drop(pending);
        self.wake.notify_one();
        Ok(id)
    }

    // The writer half of a switch.
    pub(crate) fn take_writer(&self) -> Option<(Arc<Wire>, mpsc::UnboundedReceiver<Down>)> {
        let mut pending = self.pending.lock();
        let p = pending.as_mut()?;
        let down = p.down.take()?;
        let wire = p.wire.clone();
        if p.up.is_none() {
            *pending = None;
        }
        Some((wire, down))
    }

    // The reader half of a switch.
    pub(crate) fn take_reader(&self) -> Option<(Arc<Wire>, mpsc::UnboundedReceiver<Up>)> {
        let mut pending = self.pending.lock();
        let p = pending.as_mut()?;
        let up = p.up.take()?;
        let wire = p.wire.clone();
        if p.down.is_none() {
            *pending = None;
        }
        Some((wire, up))
    }

    pub(crate) fn wake(&self) -> &Notify {
        &self.wake
    }

    // Closes a switch no task picked up.
    pub(crate) fn abandon(&self) {
        if let Some(p) = self.pending.lock().take()
            && p.down.is_some()
        {
            // The writer never switched.
            p.wire.close();
            pipe::forget_wire(&p.wire);
        }
    }
}

/// Carries packets of a detached hookable link to its receiver.
pub(crate) fn pump(
    link: std::sync::Weak<crate::Link>,
    mut rx: mpsc::UnboundedReceiver<crate::Out>,
    tx: mpsc::UnboundedSender<crate::Out>,
) {
    let spawned = std::thread::Builder::new()
        .name("Magnetite detached link".into())
        .spawn(move || {
            let mut wire: Option<Arc<Wire>> = None;
            while let Some(mut m) = rx.blocking_recv() {
                let ticket = match &mut m {
                    crate::Out::Burst(b) => b.ticket.take(),
                    _ => None,
                };
                if matches!(m, crate::Out::Hooked) {
                    if let Some(l) = link.upgrade()
                        && let Some((w, down)) = l.late.take_writer()
                    {
                        forward(w.clone(), down, tx.clone());
                        wire = Some(w);
                    }
                    continue;
                }
                let Some(w) = &wire else {
                    if tx.send(m).is_err() {
                        break;
                    }
                    continue;
                };
                let mut batch = Vec::new();
                let close = matches!(m, crate::Out::Close(_));
                match &m {
                    crate::Out::Packet(p)
                    | crate::Out::Unheard(p)
                    | crate::Out::Close(p)
                    | crate::Out::Leave(p) => {
                        pipe::pack(&mut batch, p);
                    }
                    crate::Out::Batch(b) => b.iter().for_each(|p| pipe::pack(&mut batch, p)),
                    crate::Out::Burst(b) => b.for_each(|p, _| pipe::pack(&mut batch, p)),
                    crate::Out::Hooked => {}
                }
                w.outbound(&batch, ticket.into_iter().collect());
                if close {
                    w.close();
                }
            }
            if let Some(w) = wire {
                w.close();
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("could not start a detached link thread, {e}");
    }
}

// Hands what leaves the pipeline of a detached link to its receiver.
fn forward(
    wire: Arc<Wire>,
    mut down: mpsc::UnboundedReceiver<Down>,
    tx: mpsc::UnboundedSender<crate::Out>,
) {
    let spawned = std::thread::Builder::new()
        .name("Magnetite detached pipeline".into())
        .spawn(move || {
            while let Some(d) = down.blocking_recv() {
                match d {
                    Down::Frames(batch) => {
                        for f in pipe::frames(&batch) {
                            let _ = tx.send(crate::Out::Packet(Arc::new(f.to_vec())));
                        }
                    }
                    Down::Close => break,
                    _ => {}
                }
            }
            pipe::forget_wire(&wire);
        });
    if let Err(e) = spawned {
        tracing::warn!("could not start a detached pipeline thread, {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipe::{EMIT_CLOSED, EMIT_TO_CLIENT, EMIT_TO_SERVER, PipeEvent, emit, frames, pack};
    use crate::{Out, Reader, Writer, split};
    use magnetite_protocol::Packet;
    use magnetite_protocol::types::GameProfile;
    use std::net::SocketAddr;
    use std::time::Duration;
    use tokio::net::{TcpListener, TcpStream};

    // A pipeline that bumps the packet id of every frame it carries.
    struct Bump;

    fn bumped(batch: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for f in frames(batch) {
            let mut f = f.to_vec();
            f[0] += 1;
            pack(&mut out, &f);
        }
        out
    }

    impl Pipelines for Bump {
        fn open(&self, _: u64, _: SocketAddr, _: SocketAddr) -> bool {
            false
        }

        fn inbound(&self, id: u64, batch: &[u8]) {
            emit(id, EMIT_TO_SERVER, 0, &bumped(batch));
        }

        fn outbound(&self, id: u64, batch: &[u8]) {
            emit(id, EMIT_TO_CLIENT, 0, &bumped(batch));
        }

        fn event(&self, id: u64, event: PipeEvent) {
            if event == PipeEvent::Close {
                emit(id, EMIT_CLOSED, 0, &[]);
            }
        }
    }

    async fn sockets() -> ((Reader, Writer), (Reader, Writer)) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let client = TcpStream::connect(addr).await.unwrap();
        let (server, _) = listener.accept().await.unwrap();
        (split(server), split(client))
    }

    #[test]
    fn a_reserved_id_stays_until_the_hook_and_each_half_is_taken_once() {
        let pipes: Arc<dyn Pipelines> = Arc::new(Bump);
        let state = LateState::new(0, true);
        let id = state.reserve();
        assert_eq!(state.reserve(), id);
        assert_eq!(state.pipe(), 0);
        assert_eq!(state.hook(&pipes, false), Ok(id));
        assert_eq!(state.pipe(), id);
        // A second hook changes nothing.
        assert_eq!(state.hook(&pipes, false), Ok(id));
        assert!(state.take_writer().is_some());
        assert!(state.take_writer().is_none());
        assert!(state.take_reader().is_some());
        assert!(state.take_reader().is_none());
        state.abandon();

        assert_eq!(
            LateState::new(0, false).hook(&pipes, false),
            Err(HookError::NotHookable)
        );
        assert_eq!(
            LateState::new(0, true).hook(&pipes, true),
            Err(HookError::Closed)
        );
        // A connection hooked at the handshake keeps its id.
        assert_eq!(LateState::new(7, true).reserve(), 7);
        // A connection that ends before the game takes its pipeline along.
        let state = LateState::default();
        let id = state.hook(&pipes, false).unwrap();
        assert_eq!(emit(id, EMIT_TO_CLIENT, 0, &[]), 0);
        drop(state);
        assert_eq!(emit(id, EMIT_TO_CLIENT, 0, &[]), -1);
    }

    #[tokio::test]
    async fn a_late_hook_keeps_cipher_and_compression_mid_stream() {
        let ((mut sr, mut sw), (mut cr, mut cw)) = sockets().await;
        let secret = magnetite_protocol::crypto::StreamKey {
            key: [5; 16],
            iv: [6; 16],
        };
        for (r, w) in [(&mut sr, &mut sw), (&mut cr, &mut cw)] {
            r.enable_encryption(&secret);
            w.enable_encryption(&secret);
            r.set_threshold(Some(4));
            w.set_threshold(Some(4));
        }
        sw.push_raw(&[7, 0, 0, 0, 0, 0, 0]);
        sw.flush().await.unwrap();
        assert_eq!(cr.next().await.unwrap(), (7, vec![0; 6]));
        cw.push_raw(&[3, 1]);
        cw.flush().await.unwrap();
        assert_eq!(sr.next().await.unwrap(), (3, vec![1]));

        // The switch the play phase makes when a plugin hooks the passive channel.
        let before = pipe::routed_batches();
        let pipes: Arc<dyn Pipelines> = Arc::new(Bump);
        let state = LateState::new(0, true);
        state.hook(&pipes, false).unwrap();
        let (wire, down) = state.take_writer().unwrap();
        let socket = std::mem::replace(&mut sw, Writer::wire(wire.clone()));
        tokio::spawn(pipe::socket_writer(socket, down, wire));
        let (wire, up) = state.take_reader().unwrap();
        sr.hook_late(wire, up);

        sw.push_raw(&[9, 0, 0, 0, 0, 0, 0]);
        sw.flush().await.unwrap();
        assert_eq!(cr.next().await.unwrap(), (10, vec![0; 6]));
        cw.push_raw(&[20, 0, 0, 0, 0, 0, 0, 0]);
        cw.flush().await.unwrap();
        assert_eq!(sr.next().await.unwrap(), (21, vec![0; 7]));
        assert!(pipe::routed_batches() >= before + 2);
        // Closing goes through the pipeline and ends the socket after the last packet.
        sw.push_raw(&[30]);
        drop(sw);
        assert_eq!(cr.next().await.unwrap(), (31, vec![]));
        assert!(cr.next().await.is_err());
    }

    fn profile() -> GameProfile {
        GameProfile {
            id: uuid::Uuid::from_u128(1),
            name: "p0".into(),
            properties: Vec::new(),
        }
    }

    fn next(rx: &mut mpsc::UnboundedReceiver<Out>) -> Vec<u8> {
        for _ in 0..500 {
            match rx.try_recv() {
                Ok(Out::Packet(p) | Out::Unheard(p) | Out::Close(p) | Out::Leave(p)) => {
                    return p.to_vec();
                }
                Ok(Out::Batch(b)) => return b[0].to_vec(),
                Ok(Out::Burst(b)) => return b.to_packets()[0].to_vec(),
                Ok(Out::Hooked) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        panic!("no packet");
    }

    #[test]
    fn packets_sent_before_a_hook_leave_first_and_as_they_are() {
        let (link, mut rx) =
            crate::Link::detached_hookable(profile(), "127.0.0.1:1".parse().unwrap());
        for n in 0..50 {
            link.send_raw(Arc::new(vec![4, n]));
        }
        let pipes: Arc<dyn Pipelines> = Arc::new(Bump);
        let id = link.hook(&pipes).unwrap();
        link.send_raw(Arc::new(vec![4, 50]));
        for n in 0..50 {
            assert_eq!(next(&mut rx), vec![4, n]);
        }
        assert_eq!(next(&mut rx), vec![5, 50]);
        // A plugin that writes right after the hook does not wait for the server.
        assert_eq!(emit(id, EMIT_TO_CLIENT, 0, &packed(&[9])), 0);
        assert_eq!(next(&mut rx), vec![9]);
    }

    fn packed(packet: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        pack(&mut out, packet);
        out
    }

    #[test]
    fn nothing_reaches_a_joining_client_before_its_login_packet() {
        let (link, mut rx) = crate::Link::detached(profile(), "127.0.0.1:1".parse().unwrap());
        link.hold();
        link.send_raw(Arc::new(vec![1]));
        link.send_batch(&vec![Arc::new(vec![2])].into());
        link.send_unheard(Arc::new(vec![3]));
        assert!(rx.try_recv().is_err());
        let login = magnetite_protocol::packets::play::PongResponsePlay { time: 7 };
        link.begin(&login);
        link.send_raw(Arc::new(vec![4]));
        assert_eq!(next(&mut rx), login.to_bytes());
        for n in 1..=4 {
            assert_eq!(next(&mut rx), vec![n]);
        }
    }

    #[test]
    fn detached_hookable_links_pass_the_pipeline_once_hooked() {
        let (link, mut rx) =
            crate::Link::detached_hookable(profile(), "127.0.0.1:1".parse().unwrap());
        link.send_raw(Arc::new(vec![4, 1]));
        assert_eq!(next(&mut rx), vec![4, 1]);
        let pipes: Arc<dyn Pipelines> = Arc::new(Bump);
        let id = link.reserve_pipe();
        assert_eq!(link.pipe_id(), 0);
        assert_eq!(link.hook(&pipes), Ok(id));
        assert_eq!(link.pipe_id(), id);
        link.send_raw(Arc::new(vec![4, 2]));
        assert_eq!(next(&mut rx), vec![5, 2]);
        // Plain detached links cannot be hooked.
        let (plain, _rx) = crate::Link::detached(profile(), "127.0.0.1:1".parse().unwrap());
        assert_eq!(plain.hook(&pipes), Err(HookError::NotHookable));
    }
}
