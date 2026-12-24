// Routes frames of hooked connections through plugin pipelines.

use crate::flight::Ticket;
use crate::terms::Terms;
use crate::{Reader, Writer};
use magnetite_data::packets::login;
use magnetite_protocol::crypto::StreamKey;
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;

/// Plugin packet pipelines. Frames are packet bytes and a batch packs them with a u32 length.
pub trait Pipelines: Send + Sync {
    /// Offers a new connection to plugins. True when a verdict follows through emit.
    fn open(&self, id: u64, remote: SocketAddr, local: SocketAddr) -> bool;
    /// Frames from the client.
    fn inbound(&self, id: u64, batch: &[u8]);
    /// Frames for the client.
    fn outbound(&self, id: u64, batch: &[u8]);
    /// A connection event.
    fn event(&self, id: u64, event: PipeEvent);
}

/// Connection events for a pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeEvent {
    /// The server ends the connection.
    Close,
    /// Compression starts with this threshold.
    Compression(Option<usize>),
    /// Encryption starts.
    Encryption,
    /// The next packet from the client confirms the encryption.
    Confirm,
    /// The connection enters the play phase.
    Play,
}

/// The open verdict with value 1 when hooked.
pub const EMIT_OPENED: i32 = 0;
/// Frames for the server.
pub const EMIT_TO_SERVER: i32 = 1;
/// Frames for the client.
pub const EMIT_TO_CLIENT: i32 = 2;
/// Compression starts here with the threshold as value.
pub const EMIT_COMPRESSION: i32 = 3;
/// Encryption starts here.
pub const EMIT_ENCRYPTION: i32 = 4;
/// The pipeline closed.
pub const EMIT_CLOSED: i32 = 5;
/// A handler failed. The pipeline waits for the disconnect and close.
pub const EMIT_FAULT: i32 = 6;

/// Batches for the client that passed the handlers with their count as value.
pub const EMIT_HANDLED: i32 = 7;
/// What a plugin settled about the login with its flags as value.
pub const EMIT_LOGIN: i32 = 8;
/// The key a plugin agreed on with the client for the direction in the value.
pub const EMIT_KEY: i32 = 9;

/// Batches from the client that passed the handlers with their count as value.
pub const EMIT_TAKEN: i32 = 10;

/// The direction of what the client sends.
pub const KEY_FROM_CLIENT: i64 = 0;
/// The direction of what the client gets.
pub const KEY_FOR_CLIENT: i64 = 1;

// The cause of a login that a plugin settled with nonsense.
const BROKEN_TERMS: &str = "a plugin gave a broken profile";
// The causes of a login whose encryption a plugin got wrong.
const BROKEN_KEY: &str = "a plugin gave a broken encryption key";
const LATE_KEY: &str = "a plugin gave an encryption key at the wrong time";

// The server takes no key of a plugin any more.
const KEYS_CLOSED: u8 = 1;
// A plugin asked the client for its key.
const KEY_ASKED: u8 = 2;
// The direction from the client has the key of a plugin.
const INBOUND_KEY: u8 = 4;
// The direction to the client has the key of a plugin.
const OUTBOUND_KEY: u8 = 8;

/// A plugin handler failed with this cause.
#[derive(Debug)]
pub struct PipeFault(pub String);

impl std::fmt::Display for PipeFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PipeFault {}

// What the pipeline hands the session.
pub(crate) enum Up {
    Opened(bool),
    Frame(Vec<u8>),
    Fault(String),
    Login(Box<Terms>),
    // The bytes after the last packet need this key.
    Key(StreamKey),
    // So many batches from the client passed the handlers.
    Taken(usize),
    Closed,
}

// What the pipeline hands the socket writer.
pub(crate) enum Down {
    Frames(Vec<u8>),
    Compression(Option<usize>),
    Encryption,
    // The frames that follow need this key.
    Key(StreamKey),
    // These bursts went out with the frames before.
    Done(Vec<Ticket>),
    // The server side gave up.
    Deadline,
    Close,
}

/// One hooked connection.
pub(crate) struct Wire {
    id: u64,
    pipes: Arc<dyn Pipelines>,
    up: mpsc::UnboundedSender<Up>,
    down: mpsc::UnboundedSender<Down>,
    secret: Mutex<Option<StreamKey>>,
    // What plugins did about the encryption.
    keys: AtomicU8,
    closing: AtomicBool,
    closed: AtomicBool,
    // The batches for the client that the handlers still have.
    waiting: Mutex<Waiting>,
    // Tells the writer that the handlers are done with some of them.
    freed: Notify,
    // Tells the socket writer that the server side gave up.
    ending: Notify,
}

// Batches on their way through the handlers.
#[derive(Default)]
struct Waiting {
    bytes: usize,
    batches: VecDeque<(usize, Vec<Ticket>)>,
}

impl Waiting {
    fn add(&mut self, bytes: usize, tickets: Vec<Ticket>) {
        self.bytes += bytes;
        UNREAD.fetch_add(bytes, Ordering::Relaxed);
        self.batches.push_back((bytes, tickets));
    }

    // Takes the oldest batches out and returns their tickets.
    fn take(&mut self, count: usize) -> Vec<Ticket> {
        let count = count.min(self.batches.len());
        let mut tickets = Vec::new();
        for (bytes, of) in self.batches.drain(..count) {
            self.bytes -= bytes;
            UNREAD.fetch_sub(bytes, Ordering::Relaxed);
            tickets.extend(of);
        }
        tickets
    }

    // True when the handlers may get more.
    fn has_room(&self) -> bool {
        self.bytes < PIECE
            || self.bytes < MOST_UNREAD && UNREAD.load(Ordering::Relaxed) < MOST_UNREAD_OF_ALL
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        UNREAD.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

const SHARDS: usize = 16;
type Shard = Mutex<HashMap<u64, Arc<Wire>>>;
static WIRES: LazyLock<[Shard; SHARDS]> =
    LazyLock::new(|| std::array::from_fn(|_| Mutex::new(HashMap::new())));
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
// Bytes for clients that the handlers of all connections still have.
static UNREAD: AtomicUsize = AtomicUsize::new(0);
// Bytes the handlers of a connection get at once.
const PIECE: usize = 32 * 1024;
// The most bytes the handlers of a connection hold.
const MOST_UNREAD: usize = 512 * 1024;
// Above this many bytes for all connections each one gets a single piece at a time.
const MOST_UNREAD_OF_ALL: usize = 64 * 1024 * 1024;
// Handlers that take longer get everything.
const ROOM_TIMEOUT: Duration = Duration::from_secs(10);
// Batches handed to plugin pipelines.
static ROUTED: AtomicU64 = AtomicU64::new(0);
// The client gives up by then. No connection goes on without the plugins that want it.
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);
const CLOSE_GRACE: Duration = Duration::from_secs(5);

fn shard(id: u64) -> &'static Shard {
    &WIRES[id as usize % SHARDS]
}

fn find(id: u64) -> Option<Arc<Wire>> {
    shard(id).lock().get(&id).cloned()
}

fn forget(id: u64) {
    shard(id).lock().remove(&id);
}

/// Batches of frames handed to plugin pipelines since the start.
pub fn routed_batches() -> u64 {
    ROUTED.load(Ordering::Relaxed)
}

// A fresh pipeline id.
pub(crate) fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

// Removes a wire no task owns.
pub(crate) fn forget_wire(wire: &Wire) {
    forget(wire.id);
}

// A wire for a connection that is already open.
pub(crate) fn late_wire(
    pipes: &Arc<dyn Pipelines>,
    id: u64,
) -> (
    Arc<Wire>,
    mpsc::UnboundedReceiver<Up>,
    mpsc::UnboundedReceiver<Down>,
) {
    let (up, up_rx) = mpsc::unbounded_channel();
    let (down, down_rx) = mpsc::unbounded_channel();
    let wire = Arc::new(Wire {
        id,
        pipes: pipes.clone(),
        up,
        down,
        secret: Mutex::new(None),
        keys: AtomicU8::new(KEYS_CLOSED),
        closing: AtomicBool::new(false),
        closed: AtomicBool::new(false),
        waiting: Mutex::default(),
        freed: Notify::new(),
        ending: Notify::new(),
    });
    shard(id).lock().insert(id, wire.clone());
    (wire, up_rx, down_rx)
}

/// Hands pipeline output to its connection.
pub fn emit(id: u64, kind: i32, value: i64, data: &[u8]) -> i32 {
    let Some(wire) = find(id) else {
        return -1;
    };
    match kind {
        EMIT_OPENED => {
            let _ = wire.up.send(Up::Opened(value == 1));
        }
        EMIT_TO_SERVER => {
            for frame in frames(data) {
                let _ = wire.up.send(Up::Frame(frame.to_vec()));
            }
        }
        EMIT_TO_CLIENT => {
            wire.watch(data);
            let _ = wire.down.send(Down::Frames(data.to_vec()));
        }
        EMIT_HANDLED => {
            let count = usize::try_from(value).unwrap_or(0);
            let done = wire.waiting.lock().take(count);
            wire.freed.notify_one();
            if !done.is_empty() {
                let _ = wire.down.send(Down::Done(done));
            }
        }
        EMIT_TAKEN => {
            let count = usize::try_from(value).unwrap_or(0);
            let _ = wire.up.send(Up::Taken(count));
        }
        EMIT_COMPRESSION => {
            let t = usize::try_from(value).ok();
            let _ = wire.down.send(Down::Compression(t));
        }
        EMIT_ENCRYPTION => {
            let _ = wire.down.send(Down::Encryption);
        }
        EMIT_FAULT => {
            let cause = frames(data).next().unwrap_or_default();
            let _ = wire
                .up
                .send(Up::Fault(String::from_utf8_lossy(cause).into_owned()));
        }
        EMIT_LOGIN => {
            let up = match Terms::read(value, data) {
                Some(terms) => Up::Login(Box::new(terms)),
                None => Up::Fault(BROKEN_TERMS.into()),
            };
            let _ = wire.up.send(up);
        }
        EMIT_KEY => {
            if let Err(cause) = wire.take_key(value, data) {
                let _ = wire.up.send(Up::Fault(cause.into()));
            }
        }
        EMIT_CLOSED => {
            wire.closed.store(true, Ordering::Relaxed);
            wire.freed.notify_one();
            let _ = wire.up.send(Up::Closed);
            let _ = wire.down.send(Down::Close);
        }
        _ => return -1,
    }
    0
}

// A key and its first cipher register of exactly sixteen bytes each.
fn stream_key(data: &[u8]) -> Option<StreamKey> {
    let mut parts = frames(data);
    let key = parts.next()?.try_into().ok()?;
    let iv = parts.next()?.try_into().ok()?;
    parts.next().is_none().then_some(StreamKey { key, iv })
}

/// Splits a packed batch into frames.
pub fn frames(batch: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = batch;
    std::iter::from_fn(move || {
        let (len, tail) = rest.split_first_chunk::<4>()?;
        let n = u32::from_le_bytes(*len) as usize;
        if tail.len() < n {
            rest = &[];
            return None;
        }
        let (frame, tail) = tail.split_at(n);
        rest = tail;
        Some(frame)
    })
}

/// The length of the first frames of a long packed batch. None when the rest is short enough.
pub(crate) fn piece(batch: &[u8]) -> Option<usize> {
    if batch.len() <= PIECE {
        return None;
    }
    let mut end = 0;
    for frame in frames(batch) {
        let next = end + 4 + frame.len();
        if end > 0 && next > PIECE {
            break;
        }
        end = next;
    }
    (end < batch.len()).then_some(end)
}

/// Appends one frame to a packed batch.
pub fn pack(batch: &mut Vec<u8>, frame: &[u8]) {
    batch.extend_from_slice(&(frame.len() as u32).to_le_bytes());
    batch.extend_from_slice(frame);
}

impl Wire {
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn inbound(&self, batch: &[u8]) {
        if !batch.is_empty() && !self.closed.load(Ordering::Relaxed) {
            ROUTED.fetch_add(1, Ordering::Relaxed);
            self.pipes.inbound(self.id, batch);
        }
    }

    pub(crate) fn outbound(&self, batch: &[u8], tickets: Vec<Ticket>) {
        if !batch.is_empty() && !self.closed.load(Ordering::Relaxed) {
            ROUTED.fetch_add(1, Ordering::Relaxed);
            self.waiting.lock().add(batch.len(), tickets);
            self.pipes.outbound(self.id, batch);
        }
    }

    /// Waits until the handlers can take more. False when they closed or take too long.
    pub(crate) async fn room(&self) -> bool {
        let wait = async {
            while !self.is_closed() {
                if self.waiting.lock().has_room() {
                    return true;
                }
                self.freed.notified().await;
            }
            false
        };
        tokio::time::timeout(ROOM_TIMEOUT, wait)
            .await
            .unwrap_or(false)
    }

    pub(crate) fn event(&self, event: PipeEvent) {
        if !self.closed.load(Ordering::Relaxed) {
            self.pipes.event(self.id, event);
        }
    }

    pub(crate) fn set_secret(&self, secret: StreamKey) {
        *self.secret.lock() = Some(secret);
    }

    // Notes that a plugin asks the client for its key.
    fn watch(&self, batch: &[u8]) {
        if self.keys.load(Ordering::Acquire) & (KEYS_CLOSED | KEY_ASKED) == 0
            && frames(batch).any(|f| f.first() == Some(&(login::clientbound::KEY as u8)))
        {
            self.keys.fetch_or(KEY_ASKED, Ordering::AcqRel);
        }
    }

    // Starts the cipher of one direction with the key of a plugin.
    fn take_key(&self, way: i64, data: &[u8]) -> Result<(), &'static str> {
        let given = match way {
            KEY_FROM_CLIENT => INBOUND_KEY,
            KEY_FOR_CLIENT => OUTBOUND_KEY,
            _ => return Err(BROKEN_KEY),
        };
        let key = stream_key(data).ok_or(BROKEN_KEY)?;
        self.keys
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |now| {
                (now & (KEYS_CLOSED | given) == 0).then_some(now | given)
            })
            .map_err(|_| LATE_KEY)?;
        if given == INBOUND_KEY {
            let _ = self.up.send(Up::Key(key));
        } else {
            let _ = self.down.send(Down::Key(key));
        }
        Ok(())
    }

    /// True while the client owes a plugin the switch to encryption.
    pub(crate) fn awaits_key(&self) -> bool {
        self.keys.load(Ordering::Acquire) & (KEYS_CLOSED | KEY_ASKED | INBOUND_KEY) == KEY_ASKED
    }

    /// The directions that plugins encrypted so far.
    pub(crate) fn keys(&self) -> Keys {
        Keys::of(self.keys.load(Ordering::Acquire))
    }

    /// Takes no more keys from plugins. Returns the directions they encrypted before.
    pub(crate) fn close_keys(&self) -> Keys {
        Keys::of(self.keys.fetch_or(KEYS_CLOSED, Ordering::AcqRel))
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed) || self.closing.load(Ordering::Relaxed)
    }

    // Waits until the server side gives up.
    async fn ends(&self) {
        while !self.closing.load(Ordering::Relaxed) {
            self.ending.notified().await;
        }
    }

    // Asks the pipeline to close after what it already has. Safe to call more than once.
    pub(crate) fn close(&self) {
        if self.closing.swap(true, Ordering::Relaxed) {
            return;
        }
        self.freed.notify_one();
        self.ending.notify_one();
        self.event(PipeEvent::Close);
        let _ = self.down.send(Down::Deadline);
    }
}

/// The directions of a connection that plugins encrypted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keys {
    None,
    One,
    Both,
}

impl Keys {
    fn of(bits: u8) -> Self {
        match bits & (INBOUND_KEY | OUTBOUND_KEY) {
            0 => Self::None,
            INBOUND_KEY | OUTBOUND_KEY => Self::One,
            _ => Self::Both,
        }
    }
}

/// Offers the connection to plugins. Returns the halves unchanged when no plugin hooked it.
pub(crate) async fn attach(
    pipes: &Arc<dyn Pipelines>,
    r: Reader,
    w: Writer,
    remote: SocketAddr,
    local: SocketAddr,
) -> (Reader, Writer) {
    let id = next_id();
    let (up, mut up_rx) = mpsc::unbounded_channel();
    let (down, down_rx) = mpsc::unbounded_channel();
    let wire = Arc::new(Wire {
        id,
        pipes: pipes.clone(),
        up,
        down,
        secret: Mutex::new(None),
        keys: AtomicU8::new(0),
        closing: AtomicBool::new(false),
        closed: AtomicBool::new(false),
        waiting: Mutex::default(),
        freed: Notify::new(),
        ending: Notify::new(),
    });
    shard(id).lock().insert(id, wire.clone());
    if !pipes.open(id, remote, local) {
        forget(id);
        return (r, w);
    }
    let hooked = matches!(
        tokio::time::timeout(OPEN_TIMEOUT, up_rx.recv()).await,
        Ok(Some(Up::Opened(true)))
    );
    if !hooked {
        forget(id);
        pipes.event(id, PipeEvent::Close);
        return (r, w);
    }
    tokio::spawn(socket_writer(w, down_rx, wire.clone()));
    (r.hooked(wire.clone(), up_rx), Writer::wire(wire))
}

// Writes what is queued. A client that takes nothing gets only a short time once the end came.
async fn write_out(w: &mut Writer, wire: &Wire, deadline: &mut Option<Instant>) -> bool {
    let late = async {
        wire.ends().await;
        let at = *deadline.get_or_insert_with(|| Instant::now() + CLOSE_GRACE);
        tokio::time::sleep_until(at).await;
    };
    tokio::select! {
        biased;
        sent = w.flush() => sent.is_ok(),
        _ = late => false,
    }
}

// Writes what leaves the pipeline to the socket.
pub(crate) async fn socket_writer(
    mut w: Writer,
    mut rx: mpsc::UnboundedReceiver<Down>,
    wire: Arc<Wire>,
) {
    let mut deadline: Option<Instant> = None;
    'outer: loop {
        let msg = match deadline {
            Some(at) => match tokio::time::timeout_at(at, rx.recv()).await {
                Ok(m) => m,
                Err(_) => break,
            },
            None => rx.recv().await,
        };
        let Some(mut msg) = msg else { break };
        loop {
            match msg {
                Down::Frames(batch) => {
                    for frame in frames(&batch) {
                        w.push_raw(frame);
                    }
                }
                Down::Done(tickets) => w.hold(tickets),
                Down::Compression(t) => w.set_threshold(t),
                Down::Encryption => {
                    if let Some(secret) = *wire.secret.lock() {
                        w.enable_encryption(&secret);
                    }
                }
                Down::Key(key) => w.enable_encryption(&key),
                Down::Deadline => {
                    deadline.get_or_insert_with(|| Instant::now() + CLOSE_GRACE);
                }
                Down::Close => {
                    // The pipeline has nothing more.
                    wire.close();
                    write_out(&mut w, &wire, &mut deadline).await;
                    break 'outer;
                }
            }
            match rx.try_recv() {
                Ok(m) => msg = m,
                Err(_) => break,
            }
        }
        if !write_out(&mut w, &wire, &mut deadline).await {
            break;
        }
    }
    w.shutdown().await;
    // The pipeline and the session stop once the socket is gone.
    wire.close();
    wire.closed.store(true, Ordering::Relaxed);
    let _ = wire.up.send(Up::Closed);
    forget(wire.id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::split;
    use tokio::net::{TcpListener, TcpStream};

    // A pipeline that answers at once and bumps the packet id of every frame it carries.
    struct Bump {
        hook: bool,
        fault: bool,
    }

    const HELD: u8 = 99;
    // Handlers never say that they are done with batches that start like this.
    const STUCK: u8 = 97;
    // Handlers encrypt right behind packets with this id.
    const KEYED: u8 = 98;
    const KEY: StreamKey = StreamKey {
        key: [3; 16],
        iv: [4; 16],
    };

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
        fn open(&self, id: u64, _: SocketAddr, _: SocketAddr) -> bool {
            emit(id, EMIT_OPENED, i64::from(self.hook), &[]);
            true
        }

        fn inbound(&self, id: u64, batch: &[u8]) {
            if self.fault {
                let mut cause = Vec::new();
                pack(&mut cause, b"java.lang.IllegalStateException: boom");
                emit(id, EMIT_FAULT, 0, &cause);
                return;
            }
            emit(id, EMIT_TO_SERVER, 0, &bumped(batch));
            if batch.get(4) != Some(&STUCK) {
                emit(id, EMIT_TAKEN, 1, &[]);
            }
        }

        fn outbound(&self, id: u64, batch: &[u8]) {
            emit(id, EMIT_TO_CLIENT, 0, &bumped(batch));
            if batch.get(4) == Some(&KEYED) {
                let mut key = Vec::new();
                pack(&mut key, &KEY.key);
                pack(&mut key, &KEY.iv);
                emit(id, EMIT_KEY, KEY_FOR_CLIENT, &key);
                emit(id, EMIT_TO_CLIENT, 0, &bumped(batch));
            }
            // Handlers keep packets with this id for later.
            if batch.get(4) != Some(&HELD) {
                emit(id, EMIT_HANDLED, 1, &[]);
            }
        }

        fn event(&self, id: u64, event: PipeEvent) {
            let _ = match event {
                PipeEvent::Close => emit(id, EMIT_CLOSED, 0, &[]),
                PipeEvent::Compression(t) => {
                    emit(id, EMIT_COMPRESSION, t.map_or(-1, |t| t as i64), &[])
                }
                PipeEvent::Encryption => emit(id, EMIT_ENCRYPTION, 0, &[]),
                PipeEvent::Play | PipeEvent::Confirm => 0,
            };
        }
    }

    async fn pair(hook: bool, fault: bool) -> ((Reader, Writer), (Reader, Writer)) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let client = TcpStream::connect(addr).await.unwrap();
        let (server, remote) = listener.accept().await.unwrap();
        let (r, w) = split(server);
        let pipes: Arc<dyn Pipelines> = Arc::new(Bump { hook, fault });
        let hooked = attach(&pipes, r, w, remote, addr).await;
        (hooked, split(client))
    }

    #[tokio::test]
    async fn hooked_frames_pass_the_pipeline_with_codec_changes_in_order() {
        let ((mut sr, mut sw), (mut cr, mut cw)) = pair(true, false).await;
        cw.push_raw(&[5, 1, 2]);
        cw.flush().await.unwrap();
        assert_eq!(sr.next().await.unwrap(), (6, vec![1, 2]));
        sw.push_raw(&[7, 9]);
        sw.flush().await.unwrap();
        assert_eq!(cr.next().await.unwrap(), (8, vec![9]));
        // Both sides switch the cipher between packets.
        let secret = StreamKey {
            key: [3; 16],
            iv: [4; 16],
        };
        sw.enable_encryption(&secret);
        sr.enable_encryption(&secret);
        cr.enable_encryption(&secret);
        cw.enable_encryption(&secret);
        // The compression packet itself goes out before compression starts.
        sw.push_raw(&[2]);
        sw.set_threshold(Some(4));
        sr.set_threshold(Some(4));
        sw.push_raw(&[3, 0, 0, 0, 0, 0, 0, 0, 0]);
        sw.flush().await.unwrap();
        assert_eq!(cr.next().await.unwrap(), (3, vec![]));
        cr.set_threshold(Some(4));
        cw.set_threshold(Some(4));
        assert_eq!(cr.next().await.unwrap(), (4, vec![0; 8]));
        cw.push_raw(&[10, 0, 0, 0, 0, 0, 0, 0]);
        cw.flush().await.unwrap();
        assert_eq!(sr.next().await.unwrap(), (11, vec![0; 7]));
        // Dropping the server writer closes after the last packet.
        sw.push_raw(&[20]);
        drop(sw);
        assert_eq!(cr.next().await.unwrap(), (21, vec![]));
        assert!(cr.next().await.is_err());
    }

    #[tokio::test]
    async fn compression_starts_between_packets_that_arrive_together() {
        for hook in [false, true] {
            let ((mut sr, _sw), (_cr, mut cw)) = pair(hook, false).await;
            sr.compress_after(3, 4);
            // The last two frames hold their uncompressed length first.
            cw.push_raw(&[2, 8]);
            cw.push_raw(&[3]);
            cw.push_raw(&[0, 6, 1]);
            cw.push_raw(&[0, 3, 5]);
            cw.flush().await.unwrap();
            let bump = i32::from(hook);
            for (id, body) in [(2, vec![8]), (3, vec![]), (6, vec![1]), (3, vec![5])] {
                assert_eq!(sr.next().await.unwrap(), (id + bump, body));
            }
        }
    }

    #[tokio::test]
    async fn compression_starts_after_an_answer_in_the_compression_format() {
        for threshold in [0, 256] {
            let ((mut sr, _sw), (_cr, mut cw)) = pair(true, false).await;
            sr.compress_after(3, threshold);
            cw.set_threshold(Some(threshold));
            for packet in [&[3][..], &[6, 1], &[3, 5]] {
                cw.push_raw(packet);
            }
            cw.flush().await.unwrap();
            // The handler of a translator would unpack the first frame.
            assert!(sr.next().await.is_ok());
            assert_eq!(sr.next().await.unwrap(), (7, vec![1]));
            assert_eq!(sr.next().await.unwrap(), (4, vec![5]));
        }
    }

    #[tokio::test]
    async fn a_handler_fault_ends_the_read_with_its_cause() {
        let ((mut sr, mut sw), (mut cr, mut cw)) = pair(true, true).await;
        cw.push_raw(&[5]);
        cw.flush().await.unwrap();
        let e = sr.next().await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidData);
        let cause = e.get_ref().and_then(|c| c.downcast_ref::<PipeFault>());
        assert_eq!(
            cause.map(|c| c.0.as_str()),
            Some("java.lang.IllegalStateException: boom")
        );
        // The disconnect packet still goes out before the close.
        sw.push_raw(&[29]);
        sw.shutdown().await;
        assert_eq!(cr.next().await.unwrap(), (30, vec![]));
        assert!(cr.next().await.is_err());
    }

    #[tokio::test]
    async fn waiting_batches_count_until_the_handlers_are_done() {
        let ((_sr, mut sw), _client) = pair(true, false).await;
        let id = sw.pipe_id();
        let flight = Arc::new(crate::flight::Flight::default());
        let left = async || {
            for _ in 0..500 {
                if flight.behind() == Duration::ZERO {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            panic!("the burst never left");
        };
        sw.push_raw(&[7]);
        sw.hold([flight.board()]);
        sw.flush().await.unwrap();
        left().await;
        sw.push_raw(&[HELD]);
        sw.hold([flight.board()]);
        sw.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(flight.behind() >= Duration::from_millis(20));
        // A count past the end empties the queue.
        emit(id, EMIT_HANDLED, 5, &[]);
        left().await;
    }

    #[tokio::test]
    async fn handlers_get_a_long_queue_in_pieces() {
        const LONG: usize = 1000;
        let ((_sr, mut sw), (mut cr, _cw)) = pair(true, false).await;
        let id = sw.pipe_id();
        let wire = find(id).unwrap();
        let held = || wire.waiting.lock().bytes;
        let count = 2 * MOST_UNREAD / LONG;
        for i in 0..count {
            let mut packet = vec![HELD; LONG];
            packet[1..5].copy_from_slice(&(i as u32).to_be_bytes());
            sw.push_raw(&packet);
        }
        let writer = tokio::spawn(async move {
            sw.flush().await.unwrap();
            sw
        });
        for i in 0..count {
            // Reading goes on only while the handlers finish batches.
            let (_, body) = loop {
                match tokio::time::timeout(Duration::from_millis(50), cr.next()).await {
                    Ok(packet) => break packet.unwrap(),
                    Err(_) => {
                        assert!(held() >= MOST_UNREAD && held() < MOST_UNREAD + PIECE);
                        emit(id, EMIT_HANDLED, 4, &[]);
                    }
                }
            };
            assert_eq!(body[..4], (i as u32).to_be_bytes());
        }
        let mut sw = writer.await.unwrap();
        // A connection that closes ends the wait.
        while held() < MOST_UNREAD {
            wire.outbound(&vec![0; PIECE], Vec::new());
        }
        sw.push_raw(&[HELD]);
        let writer = tokio::spawn(async move { sw.flush().await.is_err() });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!writer.is_finished());
        wire.close();
        assert!(writer.await.unwrap());
    }

    #[tokio::test]
    async fn a_client_waits_while_the_handlers_have_too_much_of_it() {
        const LONG: usize = 10_000;
        for id in [5, STUCK] {
            let ((mut sr, sw), (_cr, mut cw)) = pair(true, false).await;
            let count = 1000;
            tokio::spawn(async move {
                for i in 0..count {
                    let mut packet = vec![id; LONG];
                    packet[1..5].copy_from_slice(&(i as u32).to_be_bytes());
                    cw.push_raw(&packet);
                }
                let _ = cw.flush().await;
                std::future::pending::<()>().await;
            });
            let (mut seen, mut waits) = (0, 0);
            while seen < count {
                match tokio::time::timeout(Duration::from_millis(200), sr.next()).await {
                    Ok(packet) => {
                        let (_, body) = packet.unwrap();
                        assert_eq!(body[..4], (seen as u32).to_be_bytes());
                        seen += 1;
                    }
                    Err(_) => {
                        assert_eq!(id, STUCK, "nothing holds the reader");
                        waits += 1;
                        assert!(seen * LONG < waits * crate::conn::MOST_GIVEN * 2);
                        emit(sw.pipe_id(), EMIT_TAKEN, i64::MAX, &[]);
                    }
                }
            }
            assert_eq!(waits > 3, id == STUCK);
        }
    }

    #[tokio::test]
    async fn a_client_that_reads_nothing_does_not_hold_a_closed_connection() {
        let ((_sr, mut sw), _client) = pair(true, false).await;
        let id = sw.pipe_id();
        let mut big = Vec::new();
        pack(&mut big, &vec![7; 1 << 20]);
        for _ in 0..64 {
            emit(id, EMIT_TO_CLIENT, 0, &big);
            tokio::task::yield_now().await;
        }
        sw.push_raw(&[1]);
        sw.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(find(id).is_some());
        drop(sw);
        let gone = async {
            while find(id).is_some() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let most = CLOSE_GRACE + Duration::from_secs(5);
        assert!(tokio::time::timeout(most, gone).await.is_ok());
    }

    #[tokio::test]
    async fn bytes_after_the_last_plain_packet_need_the_key() {
        for hook in [false, true] {
            let ((mut sr, _sw), (_cr, mut cw)) = pair(hook, false).await;
            let bump = i32::from(hook);
            let key = StreamKey {
                key: [3; 16],
                iv: [4; 16],
            };
            sr.encrypt_after(4);
            cw.push_raw(&[4]);
            cw.enable_encryption(&key);
            cw.push_raw(&[6, 1]);
            cw.flush().await.unwrap();
            assert_eq!(sr.next().await.unwrap(), (4 + bump, vec![]));
            sr.enable_encryption(&key);
            assert_eq!(sr.next().await.unwrap(), (6 + bump, vec![1]));

            // Plain bytes are not taken for a packet.
            let ((mut sr, _sw), (_cr, mut cw)) = pair(hook, false).await;
            sr.encrypt_after(4);
            cw.push_raw(&[4]);
            cw.push_raw(&[6, 1]);
            cw.flush().await.unwrap();
            assert_eq!(sr.next().await.unwrap(), (4 + bump, vec![]));
            sr.enable_encryption(&key);
            drop(cw);
            assert!(!matches!(sr.next().await, Ok((id, _)) if id == 6 + bump));
        }
    }

    #[tokio::test]
    async fn the_key_of_a_plugin_counts_from_the_next_packet_on() {
        let ((_sr, mut sw), (mut cr, _cw)) = pair(true, false).await;
        sw.push_raw(&[KEYED, 1]);
        sw.flush().await.unwrap();
        let sent = (i32::from(KEYED + 1), vec![1]);
        assert_eq!(cr.next().await.unwrap(), sent);
        cr.enable_encryption(&KEY);
        assert_eq!(cr.next().await.unwrap(), sent);
    }

    #[tokio::test]
    async fn only_a_client_that_a_plugin_asked_waits_for_a_key() {
        for (asked, closed) in [(false, false), (true, false), (true, true)] {
            let ((mut sr, mut sw), (mut cr, mut cw)) = pair(true, false).await;
            if closed {
                assert_eq!(sr.close_keys(), Keys::None);
            }
            let question = login::clientbound::KEY as u8 - u8::from(asked);
            sw.push_raw(&[question]);
            sw.flush().await.unwrap();
            cr.next().await.unwrap();
            cw.push_raw(&[login::serverbound::OPTIONS_APPLIED as u8]);
            cw.push_raw(&[20]);
            cw.flush().await.unwrap();
            assert_eq!(
                sr.next().await.unwrap().0,
                login::serverbound::OPTIONS_APPLIED + 1
            );
            let next = tokio::time::timeout(Duration::from_millis(100), sr.next()).await;
            assert_eq!(next.is_err(), asked && !closed);
        }
    }

    #[test]
    fn long_batches_split_between_frames() {
        let mut batch = Vec::new();
        assert_eq!(piece(&batch), None);
        pack(&mut batch, &vec![1; 2 * PIECE]);
        assert_eq!(piece(&batch), None);
        pack(&mut batch, &[2; 100]);
        assert_eq!(piece(&batch), Some(4 + 2 * PIECE));
        let mut batch = Vec::new();
        for _ in 0..PIECE / 100 {
            pack(&mut batch, &[3; 100]);
        }
        let first = piece(&batch).unwrap();
        assert_eq!(first % 104, 0);
        assert!(first <= PIECE && first + 104 > PIECE);
    }

    #[tokio::test]
    async fn unhooked_connections_stay_direct() {
        let ((mut sr, mut sw), (mut cr, mut cw)) = pair(false, false).await;
        cw.push_raw(&[5, 1]);
        cw.flush().await.unwrap();
        assert_eq!(sr.next().await.unwrap(), (5, vec![1]));
        sw.push_raw(&[7]);
        sw.flush().await.unwrap();
        assert_eq!(cr.next().await.unwrap(), (7, vec![]));
    }

    #[test]
    fn batches_round_trip() {
        let mut b = Vec::new();
        pack(&mut b, &[1, 2, 3]);
        pack(&mut b, &[]);
        pack(&mut b, &[9]);
        let got: Vec<&[u8]> = frames(&b).collect();
        assert_eq!(got, vec![&[1u8, 2, 3][..], &[][..], &[9][..]]);
        // A cut batch yields the whole frames only.
        assert_eq!(frames(&b[..b.len() - 1]).count(), 2);
    }
}
