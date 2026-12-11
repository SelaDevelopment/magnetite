// The listener, one task per connection and the status heartbeat, on the network runtime.

use super::rpc::{self, Kind, Step};
use super::{Call, Job, Out, Shared};
use magnetite_net::websocket::{self, Auth, HttpError, Message, Reader, WsError};
use serde_json::Value;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot, watch};

/// The first address of a host, IPv4 first like Java.
pub(super) async fn resolve(host: &str, port: u16) -> std::io::Result<SocketAddr> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = if host.is_empty() { "localhost" } else { host };
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await?.collect();
    addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or(addrs.first())
        .copied()
        .ok_or_else(|| std::io::Error::other(format!("no address for {host}")))
}

/// Accepts connections until the task is aborted.
pub(super) async fn accept(
    listener: TcpListener,
    shared: Arc<Shared>,
    auth: Arc<Auth>,
    shutdown: watch::Receiver<bool>,
) {
    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                let _ = stream.set_nodelay(true);
                tokio::spawn(connection(
                    stream,
                    addr,
                    shared.clone(),
                    auth.clone(),
                    shutdown.clone(),
                ));
            }
            // Out of sockets or similar, wait instead of spinning.
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

async fn connection(
    stream: TcpStream,
    addr: SocketAddr,
    shared: Arc<Shared>,
    auth: Arc<Auth>,
    mut shutdown: watch::Receiver<bool>,
) {
    let id = shared.next_id();
    tracing::info!("RPC Connection #{id}: Management connection opened for /{addr}");
    let (rd, mut wr) = stream.into_split();
    let mut reader = Reader::new(rd);
    if upgrade(&mut reader, &mut wr, &auth, addr).await {
        session(id, reader, wr, &shared, &mut shutdown).await;
    } else {
        let _ = wr.shutdown().await;
    }
    tracing::info!("RPC Connection #{id}: Management connection closed for /{addr}");
}

// Reads the request, checks the token and answers the upgrade, true once upgraded.
async fn upgrade(
    reader: &mut Reader<tokio::net::tcp::OwnedReadHalf>,
    wr: &mut OwnedWriteHalf,
    auth: &Auth,
    addr: SocketAddr,
) -> bool {
    let req = match tokio::time::timeout(Duration::from_secs(10), reader.request()).await {
        Ok(Ok(req)) => req,
        Ok(Err(HttpError::BadRequest)) => {
            let _ = wr.write_all(&websocket::bad_request()).await;
            return false;
        }
        Ok(Err(HttpError::TooLarge)) => {
            let _ = wr.write_all(&websocket::too_large()).await;
            return false;
        }
        Ok(Err(HttpError::Io(_))) | Err(_) => return false,
    };
    let echo = match auth.check(&req) {
        Ok(echo) => echo,
        Err(reason) => {
            tracing::debug!(
                "Authentication rejected for connection with ip {}: {reason}",
                addr.ip()
            );
            let _ = wr.write_all(&websocket::unauthorized(reason)).await;
            return false;
        }
    };
    match websocket::handshake(&req, echo) {
        Ok(answer) => wr.write_all(&answer).await.is_ok(),
        Err(answer) => {
            let _ = wr.write_all(&answer).await;
            false
        }
    }
}

async fn session(
    id: u32,
    mut reader: Reader<tokio::net::tcp::OwnedReadHalf>,
    wr: OwnedWriteHalf,
    shared: &Arc<Shared>,
    shutdown: &mut watch::Receiver<bool>,
) {
    let (tx, rx) = mpsc::unbounded_channel();
    let writer = tokio::spawn(write(wr, rx));
    shared.join(id, tx.clone());
    loop {
        if *shutdown.borrow() {
            break;
        }
        let msg = tokio::select! {
            m = reader.message() => m,
            _ = shutdown.changed() => break,
        };
        match msg {
            Ok(Message::Text(text)) => match handle(&text, shared, id, shutdown).await {
                Ok(Some(v)) => {
                    let _ = tx.send(Out::Text(v.to_string().into()));
                }
                Ok(None) => {}
                Err(()) => break,
            },
            Ok(Message::Ping(p)) => {
                let _ = tx.send(Out::Frame(websocket::frame(0xA, &p)));
            }
            Ok(Message::Close(p)) => {
                let _ = tx.send(Out::Frame(websocket::frame(0x8, &p)));
                break;
            }
            Ok(Message::Binary(_) | Message::Pong(_)) => {}
            Err(WsError::Protocol(code, why)) => {
                let _ = tx.send(Out::Frame(websocket::close_frame(code, &why)));
                break;
            }
            Err(WsError::TooLong | WsError::Io(_)) => break,
        }
    }
    shared.leave(id);
    drop(tx);
    let _ = writer.await;
}

async fn write(mut wr: OwnedWriteHalf, mut rx: mpsc::UnboundedReceiver<Out>) {
    while let Some(out) = rx.recv().await {
        let bytes = match out {
            Out::Text(t) => websocket::text_frame(&t),
            Out::Frame(f) => f,
        };
        if wr.write_all(&bytes).await.is_err() {
            break;
        }
    }
    let _ = wr.shutdown().await;
}

/// Answers one text message like vanilla channelRead0, an error closes the connection.
pub(super) async fn handle(
    text: &str,
    shared: &Shared,
    caller: u32,
    shutdown: &mut watch::Receiver<bool>,
) -> Result<Option<Value>, ()> {
    // Gson reads an empty document as null.
    let parsed = if text.trim().is_empty() {
        Ok(Value::Null)
    } else {
        serde_json::from_str::<Value>(text)
    };
    match parsed {
        Err(e) => Ok(Some(rpc::error(
            Value::Null,
            Kind::Parse,
            Some(&e.to_string()),
        ))),
        Ok(Value::Object(o)) => object(&o, shared, caller, shutdown).await,
        Ok(Value::Array(batch)) => {
            let mut out = Vec::new();
            for entry in &batch {
                // A batch entry that is not an object fails the whole connection in vanilla.
                let Value::Object(o) = entry else {
                    return Err(());
                };
                if let Some(v) = object(o, shared, caller, shutdown).await? {
                    out.push(v);
                }
            }
            Ok(Some(Value::Array(out)))
        }
        Ok(_) => Ok(Some(rpc::error(Value::Null, Kind::InvalidRequest, None))),
    }
}

async fn object(
    o: &serde_json::Map<String, Value>,
    shared: &Shared,
    caller: u32,
    shutdown: &mut watch::Receiver<bool>,
) -> Result<Option<Value>, ()> {
    let (id, method, param) = match rpc::step(o, caller) {
        Step::Reply(r) => return Ok(r),
        Step::Call { id, method, param } => (id, method, param),
    };
    let (reply, rx) = oneshot::channel();
    shared.jobs.push(Job::Call(Call {
        method,
        param,
        caller,
        reply,
    }));
    let result = tokio::select! {
        r = rx => r.map_err(|_| ())?,
        _ = shutdown.changed() => return Err(()),
    };
    Ok(id.map(|id| rpc::answer(id, result)))
}

/// Sends status heartbeats at a fixed rate, the period follows the watch and zero stops them.
pub(super) async fn heartbeat(shared: Arc<Shared>, mut period: watch::Receiver<u64>) {
    loop {
        let secs = *period.borrow_and_update();
        if secs == 0 {
            if period.changed().await.is_err() {
                return;
            }
            continue;
        }
        let every = Duration::from_secs(secs);
        let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
        loop {
            tokio::select! {
                _ = ticks.tick() => shared.heartbeat(),
                r = period.changed() => {
                    if r.is_err() {
                        return;
                    }
                    break;
                }
            }
        }
    }
}
