// Plugins that act on a connection in the configuration phase, before its player joins.

use crate::Net;
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::types::GameProfile;
use magnetite_text::Component;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_blocking};
use uuid::Uuid;

/// A connection about to join, as plugins see it.
#[derive(Debug, Clone)]
pub struct Configuring {
    /// Number of the connection, which orders and answers name.
    pub id: i32,
    /// Player profile.
    pub profile: GameProfile,
    /// Address of the client.
    pub addr: SocketAddr,
    /// Address of the proxy in front, when it sent one.
    pub haproxy: Option<SocketAddr>,
    /// Host and port the client connected to.
    pub virtual_host: String,
    /// Another server sent the client here.
    pub transferred: bool,
    /// Client settings.
    pub info: ClientInformation,
    /// Client brand, empty when unknown.
    pub brand: String,
}

/// What a client answers while plugins act on its connection.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// State of a resource pack.
    Pack {
        /// Pack id.
        id: Uuid,
        /// Number of the state.
        action: i32,
    },
    /// A cookie a plugin asked for.
    Cookie {
        /// Cookie key.
        key: String,
        /// Cookie data, none when the client has no such cookie.
        data: Option<Vec<u8>>,
    },
    /// The player joined or the connection ended.
    Closed,
}

/// What a plugin does with a connection.
#[derive(Debug)]
pub enum Order {
    /// Sends a configuration packet, its id and body.
    Send(Vec<u8>),
    /// Asks for a cookie.
    AskCookie(String),
    /// Ends the connection with a reason.
    Kick(Component),
}

/// Plugin hook for the configuration phase, called on blocking workers.
pub trait ConfigureHook: Send + Sync {
    /// True when a plugin listens, checked before anything is built.
    fn listening(&self) -> bool;
    /// Runs the listeners, the client waits until they return.
    fn configure(&self, connection: &Configuring);
    /// Passes an answer of the client on.
    fn answer(&self, connection: i32, answer: Answer);
}

/// What the configuration loop has to do for the listeners next.
pub(crate) enum Step {
    /// A plugin gave an order.
    Order(Order),
    /// Every listener returned.
    Done,
}

/// The listeners of one connection, from their start until the player joined.
pub(crate) struct Listeners {
    id: i32,
    hook: Arc<dyn ConfigureHook>,
    orders: mpsc::UnboundedReceiver<Order>,
    running: Option<JoinHandle<()>>,
    // The end of the listeners was reported.
    over: bool,
    asked: Vec<String>,
}

impl Listeners {
    /// Starts the listeners for a connection. None when no plugin listens.
    pub(crate) fn start(net: &Net, make: impl FnOnce(i32) -> Configuring) -> Option<Self> {
        static NEXT: AtomicI32 = AtomicI32::new(1);
        let hook = net.configure.get().filter(|h| h.listening())?.clone();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, orders) = mpsc::unbounded_channel();
        net.configuring.lock().insert(id, tx);
        let (connection, runner) = (make(id), hook.clone());
        Some(Self {
            id,
            hook,
            orders,
            running: Some(spawn_blocking(move || runner.configure(&connection))),
            over: false,
            asked: Vec::new(),
        })
    }

    /// Waits for the next step. Orders come before the end of the listeners that gave them.
    pub(crate) async fn step(this: &mut Option<Self>) -> Step {
        let Some(s) = this.as_mut().filter(|s| !s.over) else {
            return std::future::pending().await;
        };
        if let Some(running) = &mut s.running {
            tokio::select! {
                biased;
                Some(order) = s.orders.recv() => return Step::Order(order),
                _ = running => s.running = None,
            }
        }
        match s.orders.try_recv() {
            Ok(order) => Step::Order(order),
            Err(_) => {
                s.over = true;
                Step::Done
            }
        }
    }

    /// Remembers a cookie a plugin asked for.
    pub(crate) fn ask(&mut self, key: &str) {
        self.asked.push(key.to_owned());
    }

    /// True once for each cookie a plugin asked for.
    pub(crate) fn asked(&mut self, key: &str) -> bool {
        let at = self.asked.iter().position(|k| k == key);
        at.is_some_and(|i| {
            self.asked.swap_remove(i);
            true
        })
    }

    /// Hands an answer of the client to the plugins, in the order the client sent them.
    pub(crate) async fn answer(&self, answer: Answer) {
        let (id, hook) = (self.id, self.hook.clone());
        let _ = spawn_blocking(move || hook.answer(id, answer)).await;
    }

    /// Ends the hold of plugins on the connection.
    pub(crate) async fn close(self, net: &Net) {
        net.configuring.lock().remove(&self.id);
        self.answer(Answer::Closed).await;
    }
}

impl Net {
    /// Installs the configuration hook of plugins.
    pub fn set_configure_hook(&self, hook: Arc<dyn ConfigureHook>) {
        let _ = self.configure.set(hook);
    }

    /// Gives an order for a connection in configuration. False when it joined or left.
    pub fn order(&self, connection: i32, order: Order) -> bool {
        let orders = self.configuring.lock();
        orders
            .get(&connection)
            .is_some_and(|tx| tx.send(order).is_ok())
    }
}
