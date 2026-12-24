use crate::TapVerdict;
use crate::early::Ears;
use crate::flight::Ticket;
use crate::pipe::{self, Keys, PipeEvent, PipeFault, Up, Wire};
use crate::terms::Terms;
use magnetite_data::packets::login;
use magnetite_protocol::crypto::{Cfb8, StreamKey};
use magnetite_protocol::frame::{FrameDecoder, encode_frame, unpack};
use magnetite_protocol::{Packet, read_varint};
use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::mpsc;
use tokio::time::timeout;

/// Read side of a connection.
pub struct Reader {
    sock: OwnedReadHalf,
    input: Input,
    hook: Option<HookedRead>,
    pub(crate) ears: Option<Ears>,
}

// Frames of a hooked connection come back from the plugin pipeline.
struct HookedRead {
    wire: Arc<Wire>,
    rx: mpsc::UnboundedReceiver<Up>,
    batch: Vec<u8>,
    // The sizes of the batches the handlers still have.
    given: VecDeque<usize>,
    unread: usize,
}

impl HookedRead {
    // True when the handlers may get more of the client.
    fn has_room(&self) -> bool {
        self.unread < MOST_GIVEN
    }

    // Hands the batch to the handlers.
    fn give(&mut self) {
        let size = self.batch.len() + BATCH_ROOM;
        self.given.push_back(size);
        self.unread += size;
        self.wire.inbound(&self.batch);
        self.batch.clear();
        self.batch.shrink_to(MOST_KEPT);
    }

    // Notes that the handlers are done with the oldest batches.
    fn taken(&mut self, count: usize) {
        let count = count.min(self.given.len());
        self.unread -= self.given.drain(..count).sum::<usize>();
    }
}

/// What a connection brings next.
pub(crate) enum Got {
    /// A packet id and body.
    Packet(i32, Vec<u8>),
    /// What a plugin settled about the login.
    Terms(Box<Terms>),
}

/// Write side of a connection.
pub struct Writer {
    sink: Sink,
    cipher: Option<Cfb8>,
    threshold: Option<usize>,
    buf: Vec<u8>,
    // Flushes in a row that needed little of the queue.
    quiet: u8,
    // Queued bytes the plugin pipeline already has.
    sent: usize,
    // The bursts whose packets are queued.
    tickets: Vec<Ticket>,
    pub(crate) ears: Option<Ears>,
}

// Longest time a client takes nothing of what it is sent.
const MOST_STALLED: Duration = Duration::from_secs(30);
// Bytes of the queue of a hooked connection that stay allocated.
const MOST_KEPT: usize = 256 * 1024;
// The handlers get at most this many bytes of a client and one packet at once.
const MOST_BATCH: usize = 256 * 1024;
// Most bytes of a client the handlers hold before it has to wait.
pub(crate) const MOST_GIVEN: usize = 512 * 1024;
// What a batch takes besides its bytes.
const BATCH_ROOM: usize = 256;
// Bytes of the queue of a quiet connection that stay allocated.
const QUIET_KEPT: usize = 16 * 1024;
// Flushes in a row that need little of the queue before it shrinks.
const QUIET_FLUSHES: u8 = 40;

enum Sink {
    Socket(OwnedWriteHalf),
    // Packets go to the plugin pipeline.
    Wire(Arc<Wire>),
}

/// Splits a socket into framed halves.
pub fn split(stream: TcpStream) -> (Reader, Writer) {
    let _ = stream.set_nodelay(true);
    let (r, w) = stream.into_split();
    (
        Reader {
            sock: r,
            input: Input::default(),
            hook: None,
            ears: None,
        },
        Writer {
            sink: Sink::Socket(w),
            cipher: None,
            threshold: None,
            buf: Vec::with_capacity(4096),
            quiet: 0,
            sent: 0,
            tickets: Vec::new(),
            ears: None,
        },
    )
}

// Turns the bytes of a socket into packets.
#[derive(Default)]
struct Input {
    dec: FrameDecoder,
    cipher: Option<Cfb8>,
    // The packet id that starts compression and its threshold.
    starts: Option<(i32, usize)>,
    // The id of the last packet before encryption.
    last_plain: Option<i32>,
    // The bytes that follow need the key first.
    waits_for_key: bool,
}

impl Input {
    // The next buffered packet. Compression and encryption start between two packets.
    fn take(&mut self, wire: Option<&Wire>) -> io::Result<Option<Vec<u8>>> {
        if self.waits_for_key {
            return Ok(None);
        }
        let packet = self.dec.next_packet()?;
        let last_plain = if wire.is_some_and(Wire::awaits_key) {
            Some(login::serverbound::OPTIONS_APPLIED)
        } else {
            self.last_plain
        };
        if let Some(p) = &packet
            && (self.starts.is_some() || last_plain.is_some())
            && let Ok(id) = read_varint(&mut p.as_slice())
        {
            let starts = |start| start == id || wire.is_some() && packs(p, start);
            if let Some((_, threshold)) = self.starts.take_if(|(start, _)| starts(*start)) {
                self.dec.set_threshold(Some(threshold));
            }
            self.waits_for_key = last_plain == Some(id);
        }
        Ok(packet)
    }

    // Reads until at least one whole frame is buffered. The rest of a long batch stays compressed.
    async fn read_frames(
        &mut self,
        sock: &mut OwnedReadHalf,
        wire: &Wire,
        batch: &mut Vec<u8>,
    ) -> io::Result<()> {
        loop {
            while batch.len() < MOST_BATCH
                && let Some(p) = self.take(Some(wire))?
            {
                pipe::pack(batch, &p);
            }
            if !batch.is_empty() {
                return Ok(());
            }
            self.fill(sock).await?;
        }
    }

    async fn fill(&mut self, sock: &mut OwnedReadHalf) -> io::Result<()> {
        if self.waits_for_key {
            return std::future::pending().await;
        }
        let buf = self.dec.buffer();
        let start = buf.len();
        buf.reserve(8192);
        let n = sock.read_buf(buf).await?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if let Some(c) = &mut self.cipher {
            c.decrypt(&mut buf[start..]);
        }
        Ok(())
    }

    // Everything after the last plain packet is encrypted.
    fn start_cipher(&mut self, key: &StreamKey) {
        let mut cipher = Cfb8::new(key);
        cipher.decrypt(&mut self.dec.buffer()[..]);
        self.cipher = Some(cipher);
        self.last_plain = None;
        self.waits_for_key = false;
    }
}

// Tells if a frame holds the packet with this id in the compression format of an older client.
fn packs(frame: &[u8], id: i32) -> bool {
    frame.len() < 32
        && unpack(frame, 0).is_ok_and(|p| read_varint(&mut p.as_slice()).is_ok_and(|n| n == id))
}

// Writes everything unless the client takes nothing for too long.
async fn write_all(sock: &mut OwnedWriteHalf, mut bytes: &[u8], most: Duration) -> io::Result<()> {
    while !bytes.is_empty() {
        let wrote = timeout(most, sock.write(bytes)).await;
        match wrote.map_err(|_| io::ErrorKind::TimedOut)?? {
            0 => return Err(io::ErrorKind::WriteZero.into()),
            n => bytes = &bytes[n..],
        }
    }
    Ok(())
}

pub(crate) fn split_id(mut frame: Vec<u8>) -> io::Result<(i32, Vec<u8>)> {
    let mut r = frame.as_slice();
    let id = read_varint(&mut r)?;
    let head = frame.len() - r.len();
    frame.drain(..head);
    Ok((id, frame))
}

impl Reader {
    /// Next packet id and body.
    pub async fn next(&mut self) -> io::Result<(i32, Vec<u8>)> {
        loop {
            // No plugin settles a login that already went on.
            if let Got::Packet(id, body) = self.get().await? {
                return Ok((id, body));
            }
        }
    }

    /// Next packet or what a plugin settled before it.
    pub(crate) async fn get(&mut self) -> io::Result<Got> {
        let Some(hook) = &mut self.hook else {
            loop {
                if let Some(p) = self.input.take(None)? {
                    let mut r = p.as_slice();
                    let id = read_varint(&mut r)?;
                    return Ok(Got::Packet(id, r.to_vec()));
                }
                self.input.fill(&mut self.sock).await?;
            }
        };
        loop {
            tokio::select! {
                biased;
                up = hook.rx.recv() => match up {
                    Some(Up::Frame(f)) => {
                        let (id, body) = split_id(f)?;
                        return Ok(Got::Packet(id, body));
                    }
                    Some(Up::Login(terms)) => return Ok(Got::Terms(terms)),
                    Some(Up::Key(key)) => self.input.start_cipher(&key),
                    Some(Up::Taken(count)) => hook.taken(count),
                    Some(Up::Opened(_)) => {}
                    Some(Up::Fault(cause)) => {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, PipeFault(cause)));
                    }
                    Some(Up::Closed) | None => {
                        return Err(io::ErrorKind::ConnectionAborted.into());
                    }
                },
                got = self.input.read_frames(&mut self.sock, &hook.wire, &mut hook.batch),
                    if hook.has_room() =>
                {
                    if let Err(e) = got {
                        hook.wire.close();
                        return Err(e);
                    }
                    hook.give();
                }
            }
        }
    }

    /// True when plugins see the packets first.
    pub(crate) fn is_hooked(&self) -> bool {
        self.hook.is_some()
    }

    /// Reads and drops raw bytes.
    pub async fn discard(&mut self) -> io::Result<usize> {
        let mut scratch = [0u8; 4096];
        self.sock.read(&mut scratch).await
    }

    /// Starts decrypting.
    pub fn enable_encryption(&mut self, key: &StreamKey) {
        self.input.start_cipher(key);
    }

    /// Enables compression.
    pub fn set_threshold(&mut self, t: Option<usize>) {
        self.input.dec.set_threshold(t);
    }

    /// Enables compression right after the next packet with this id.
    pub(crate) fn compress_after(&mut self, id: i32, threshold: usize) {
        self.input.starts = Some((id, threshold));
    }

    /// The directions that plugins encrypted so far.
    pub(crate) fn keys(&self) -> Keys {
        self.hook.as_ref().map_or(Keys::None, |h| h.wire.keys())
    }

    /// Takes no more keys from plugins. Returns the directions they encrypted before.
    pub(crate) fn close_keys(&self) -> Keys {
        let hook = self.hook.as_ref();
        hook.map_or(Keys::None, |h| h.wire.close_keys())
    }

    /// Reads nothing after the next packet with this id until encryption starts.
    pub(crate) fn encrypt_after(&mut self, id: i32) {
        self.input.last_plain = Some(id);
    }

    // Routes the frames this reader decodes through the plugin pipeline of the wire.
    pub(crate) fn hooked(mut self, wire: Arc<Wire>, rx: mpsc::UnboundedReceiver<Up>) -> Self {
        self.hook_late(wire, rx);
        self
    }

    // Starts routing through the pipeline between two packets.
    pub(crate) fn hook_late(&mut self, wire: Arc<Wire>, rx: mpsc::UnboundedReceiver<Up>) {
        self.hook = Some(HookedRead {
            wire,
            rx,
            batch: Vec::new(),
            given: VecDeque::new(),
            unread: 0,
        });
    }
}

// Empties a sent queue. Its memory goes back once the queue stays small.
fn clear_queue(buf: &mut Vec<u8>, quiet: &mut u8) {
    let small = buf.len() < buf.capacity() / 4;
    buf.clear();
    *quiet = if small { quiet.saturating_add(1) } else { 0 };
    if *quiet >= QUIET_FLUSHES && buf.capacity() > QUIET_KEPT {
        buf.shrink_to((buf.capacity() / 4).max(QUIET_KEPT));
        *quiet = 0;
    }
}

impl Writer {
    // The plugin pipeline id of a hooked connection.
    pub(crate) fn pipe_id(&self) -> u64 {
        match &self.sink {
            Sink::Wire(wire) => wire.id(),
            Sink::Socket(_) => 0,
        }
    }

    // The compression threshold and whether the socket is encrypted.
    pub(crate) fn codec(&self) -> (Option<usize>, bool) {
        (self.threshold, self.cipher.is_some())
    }

    // Tells the plugin pipeline that the next packet from the client confirms the encryption.
    pub(crate) fn await_confirm(&self) {
        if let Sink::Wire(wire) = &self.sink {
            wire.event(PipeEvent::Confirm);
        }
    }

    // Tells the plugin pipeline that play starts after the packets queued so far.
    pub(crate) fn enter_play(&mut self) {
        if let Sink::Wire(wire) = &self.sink {
            Self::hand_over(wire, &mut self.buf, &mut self.sent, &mut self.tickets);
            wire.event(PipeEvent::Play);
        }
    }

    // A writer that hands packets to the plugin pipeline of the wire.
    pub(crate) fn wire(wire: Arc<Wire>) -> Self {
        Self {
            sink: Sink::Wire(wire),
            cipher: None,
            threshold: None,
            buf: Vec::with_capacity(4096),
            quiet: 0,
            sent: 0,
            tickets: Vec::new(),
            ears: None,
        }
    }

    // Notes bursts that leave with the queued packets.
    pub(crate) fn hold(&mut self, tickets: impl IntoIterator<Item = Ticket>) {
        self.tickets.extend(tickets);
    }

    /// Queues one packet given as id and body bytes.
    pub fn push_raw(&mut self, packet: &[u8]) {
        match self.heard(packet) {
            None | Some(TapVerdict::Pass) => self.queue(packet),
            Some(TapVerdict::Cancel) => {}
            Some(TapVerdict::Replace(b)) => self.queue(&b),
        }
    }

    fn queue(&mut self, packet: &[u8]) {
        if let Sink::Wire(_) = self.sink {
            pipe::pack(&mut self.buf, packet);
            return;
        }
        let start = self.buf.len();
        encode_frame(packet, self.threshold, &mut self.buf);
        if let Some(c) = &mut self.cipher {
            c.encrypt(&mut self.buf[start..]);
        }
    }

    /// Queues shared packet bytes.
    pub fn push_arc(&mut self, packet: &Arc<Vec<u8>>) {
        self.push_shared(packet, false);
    }

    /// Queues the packets of a batch.
    pub fn push_batch(&mut self, batch: &Arc<[Arc<Vec<u8>>]>) {
        let shared = Arc::strong_count(batch) > 1;
        for p in batch.iter() {
            self.push_shared(p, shared);
        }
    }

    fn push_shared(&mut self, packet: &Arc<Vec<u8>>, shared: bool) {
        let wanted = self.is_wanted(packet);
        let (Sink::Socket(_), Some(t), false) = (&self.sink, self.threshold, wanted) else {
            self.push_raw(packet);
            return;
        };
        let start = self.buf.len();
        crate::shared::push_frame(packet, t, shared, &mut self.buf);
        if let Some(c) = &mut self.cipher {
            c.encrypt(&mut self.buf[start..]);
        }
    }

    /// Queues a typed packet.
    pub fn push<P: Packet>(&mut self, p: &P) {
        self.push_raw(&p.to_bytes());
    }

    /// Writes all queued bytes.
    pub async fn flush(&mut self) -> io::Result<()> {
        match &mut self.sink {
            Sink::Socket(sock) => {
                if !self.buf.is_empty() {
                    write_all(sock, &self.buf, MOST_STALLED).await?;
                    clear_queue(&mut self.buf, &mut self.quiet);
                }
                self.tickets.clear();
            }
            Sink::Wire(wire) => {
                let mut room = self.buf.is_empty() || wire.room().await;
                while room && let Some(n) = pipe::piece(&self.buf[self.sent..]) {
                    let end = self.sent + n;
                    wire.outbound(&self.buf[self.sent..end], Vec::new());
                    self.sent = end;
                    room = wire.room().await;
                }
                if wire.is_closed() {
                    self.buf.clear();
                    self.sent = 0;
                    self.tickets.clear();
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                Self::hand_over(wire, &mut self.buf, &mut self.sent, &mut self.tickets);
            }
        }
        Ok(())
    }

    fn hand_over(wire: &Wire, buf: &mut Vec<u8>, sent: &mut usize, tickets: &mut Vec<Ticket>) {
        if !buf.is_empty() {
            wire.outbound(&buf[*sent..], std::mem::take(tickets));
            buf.clear();
            // A long queue leaves its memory behind.
            buf.shrink_to(MOST_KEPT);
        }
        *sent = 0;
        tickets.clear();
    }

    /// Sends one packet now.
    pub async fn send<P: Packet>(&mut self, p: &P) -> io::Result<()> {
        self.push(p);
        self.flush().await
    }

    /// Starts encrypting.
    pub fn enable_encryption(&mut self, key: &StreamKey) {
        match &self.sink {
            Sink::Socket(_) => self.cipher = Some(Cfb8::new(key)),
            Sink::Wire(wire) => {
                Self::hand_over(wire, &mut self.buf, &mut self.sent, &mut self.tickets);
                wire.set_secret(*key);
                wire.event(PipeEvent::Encryption);
            }
        }
    }

    /// Enables compression.
    pub fn set_threshold(&mut self, t: Option<usize>) {
        match &self.sink {
            Sink::Socket(_) => self.threshold = t,
            Sink::Wire(wire) => {
                Self::hand_over(wire, &mut self.buf, &mut self.sent, &mut self.tickets);
                wire.event(PipeEvent::Compression(t));
            }
        }
    }

    /// Closes the socket.
    pub async fn shutdown(&mut self) {
        match &mut self.sink {
            Sink::Socket(sock) => {
                let _ = sock.shutdown().await;
            }
            Sink::Wire(wire) => {
                Self::hand_over(wire, &mut self.buf, &mut self.sent, &mut self.tickets);
                wire.close();
            }
        }
    }
}

impl Drop for Writer {
    // A hooked connection closes once its last packets passed the pipeline.
    fn drop(&mut self) {
        if let Sink::Wire(wire) = &self.sink {
            Self::hand_over(wire, &mut self.buf, &mut self.sent, &mut self.tickets);
            wire.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn quiet_queues_give_their_memory_back() {
        let (mut buf, mut quiet) = (Vec::with_capacity(1 << 20), 0);
        for _ in 0..200 {
            buf.resize(300_000, 0);
            clear_queue(&mut buf, &mut quiet);
        }
        assert!(buf.capacity() >= 1 << 20);
        for _ in 0..500 {
            buf.resize(100, 0);
            clear_queue(&mut buf, &mut quiet);
        }
        assert!(buf.is_empty() && buf.capacity() < 1 << 16);
    }

    #[tokio::test]
    async fn a_client_that_takes_nothing_ends_the_write() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _client = TcpStream::connect(addr).await.unwrap();
        let (server, _) = listener.accept().await.unwrap();
        let (_r, mut w) = server.into_split();
        let most = Duration::from_millis(200);
        write_all(&mut w, &[1; 100], most).await.unwrap();
        // Windows takes a single write of any size.
        let part = vec![0; 1 << 20];
        for _ in 0..256 {
            if let Err(e) = write_all(&mut w, &part, most).await {
                assert_eq!(e.kind(), io::ErrorKind::TimedOut);
                return;
            }
        }
        panic!("every write went through");
    }
}
