use crate::flight::Ticket;
use crate::pipe::{self, PipeEvent, PipeFault, Up, Wire};
use crate::terms::Terms;
use magnetite_protocol::crypto::{Cfb8, StreamKey};
use magnetite_protocol::frame::{FrameDecoder, encode_frame};
use magnetite_protocol::{Packet, read_varint};
use std::io;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::mpsc;

/// Read side of a connection.
pub struct Reader {
    sock: OwnedReadHalf,
    dec: FrameDecoder,
    cipher: Option<Cfb8>,
    // The packet id that starts compression and its threshold.
    starts: Option<(i32, usize)>,
    hook: Option<HookedRead>,
}

// Frames of a hooked connection come back from the plugin pipeline.
struct HookedRead {
    wire: Arc<Wire>,
    rx: mpsc::UnboundedReceiver<Up>,
    batch: Vec<u8>,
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
    // Queued bytes the plugin pipeline already has.
    sent: usize,
    // The bursts whose packets are queued.
    tickets: Vec<Ticket>,
}

// Bytes of the queue of a hooked connection that stay allocated.
const MOST_KEPT: usize = 256 * 1024;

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
            dec: FrameDecoder::default(),
            cipher: None,
            starts: None,
            hook: None,
        },
        Writer {
            sink: Sink::Socket(w),
            cipher: None,
            threshold: None,
            buf: Vec::with_capacity(4096),
            sent: 0,
            tickets: Vec::new(),
        },
    )
}

// The next buffered packet. Compression starts here when this packet is the one that starts it.
fn take(dec: &mut FrameDecoder, starts: &mut Option<(i32, usize)>) -> io::Result<Option<Vec<u8>>> {
    let packet = dec.next_packet()?;
    if let (Some(p), Some((id, threshold))) = (&packet, *starts)
        && read_varint(&mut p.as_slice()).is_ok_and(|n| n == id)
    {
        dec.set_threshold(Some(threshold));
        *starts = None;
    }
    Ok(packet)
}

// Reads until at least one whole frame is buffered.
async fn read_frames(
    sock: &mut OwnedReadHalf,
    dec: &mut FrameDecoder,
    cipher: &mut Option<Cfb8>,
    starts: &mut Option<(i32, usize)>,
    batch: &mut Vec<u8>,
) -> io::Result<()> {
    loop {
        while let Some(p) = take(dec, starts)? {
            pipe::pack(batch, &p);
        }
        if !batch.is_empty() {
            return Ok(());
        }
        fill(sock, dec, cipher).await?;
    }
}

async fn fill(
    sock: &mut OwnedReadHalf,
    dec: &mut FrameDecoder,
    cipher: &mut Option<Cfb8>,
) -> io::Result<()> {
    let buf = dec.buffer();
    let start = buf.len();
    buf.reserve(8192);
    let n = sock.read_buf(buf).await?;
    if n == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    if let Some(c) = cipher {
        c.decrypt(&mut buf[start..]);
    }
    Ok(())
}

fn split_id(mut frame: Vec<u8>) -> io::Result<(i32, Vec<u8>)> {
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
                if let Some(p) = take(&mut self.dec, &mut self.starts)? {
                    let mut r = p.as_slice();
                    let id = read_varint(&mut r)?;
                    return Ok(Got::Packet(id, r.to_vec()));
                }
                fill(&mut self.sock, &mut self.dec, &mut self.cipher).await?;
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
                    Some(Up::Opened(_)) => {}
                    Some(Up::Fault(cause)) => {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, PipeFault(cause)));
                    }
                    Some(Up::Closed) | None => {
                        return Err(io::ErrorKind::ConnectionAborted.into());
                    }
                },
                got = read_frames(&mut self.sock, &mut self.dec, &mut self.cipher, &mut self.starts, &mut hook.batch) => {
                    if let Err(e) = got {
                        hook.wire.close();
                        return Err(e);
                    }
                    hook.wire.inbound(&hook.batch);
                    hook.batch.clear();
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
        self.cipher = Some(Cfb8::new(key));
    }

    /// Enables compression.
    pub fn set_threshold(&mut self, t: Option<usize>) {
        self.dec.set_threshold(t);
    }

    /// Enables compression right after the next packet with this id.
    pub(crate) fn compress_after(&mut self, id: i32, threshold: usize) {
        self.starts = Some((id, threshold));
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
        });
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
            sent: 0,
            tickets: Vec::new(),
        }
    }

    // Notes bursts that leave with the queued packets.
    pub(crate) fn hold(&mut self, tickets: impl IntoIterator<Item = Ticket>) {
        self.tickets.extend(tickets);
    }

    /// Queues one packet given as id and body bytes.
    pub fn push_raw(&mut self, packet: &[u8]) {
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
        let (Sink::Socket(_), Some(t)) = (&self.sink, self.threshold) else {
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
                    sock.write_all(&self.buf).await?;
                    self.buf.clear();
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
