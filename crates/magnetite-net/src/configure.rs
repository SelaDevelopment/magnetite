// Plugins that act on connections before their players join.

use crate::Net;
use crate::late::LateState;
use magnetite_protocol::packets::ServerLinkEntry;
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::types::GameProfile;
use magnetite_text::Component;
use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_blocking};
use uuid::Uuid;

/// A connection that logs in.
#[derive(Debug, Clone)]
pub struct Caller {
    /// Number of the connection.
    pub id: i32,
    /// Player profile.
    pub profile: GameProfile,
    /// Name and player id the client claimed.
    pub claimed: (String, Uuid),
    /// Address of the client.
    pub addr: SocketAddr,
    /// Address the connection came from.
    pub socket: SocketAddr,
    /// Address of the proxy in front.
    pub haproxy: Option<SocketAddr>,
    /// Host and port the client connected to.
    pub virtual_host: String,
    /// Another server sent the client here.
    pub transferred: bool,
    /// Plugin pipeline id of a hooked connection.
    pub pipe: u64,
    /// The pipeline plugins can still hook.
    pub route: Route,
    /// The connection is gone.
    pub gone: Arc<AtomicBool>,
}

/// The plugin pipeline of a connection from its login to its end.
#[derive(Debug, Clone, Default)]
pub struct Route(pub(crate) Arc<LateState>);

impl Route {
    pub(crate) fn new(pipe: u64, threshold: Option<usize>, encrypted: bool) -> Self {
        let state = LateState::new(pipe, true);
        state.set_codec(threshold, encrypted);
        Self(Arc::new(state))
    }
}

/// A connection in the configuration phase.
#[derive(Debug, Clone)]
pub struct Configuring {
    /// Who connects.
    pub caller: Caller,
    /// Client settings.
    pub info: ClientInformation,
    /// Client brand.
    pub brand: String,
    /// Plugin channels the client listens to.
    pub channels: BTreeSet<String>,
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
        /// Cookie data.
        data: Option<Vec<u8>>,
    },
    /// A click on a custom action of a dialog.
    Click {
        /// Action id.
        id: String,
        /// What the client sent along.
        payload: Option<magnetite_nbt::Tag>,
    },
    /// The player joined or the connection ended.
    Closed,
}

/// What a plugin does with a connection.
#[derive(Debug)]
pub enum Order {
    /// Sends a configuration packet.
    Send(Vec<u8>),
    /// Asks for a cookie.
    AskCookie(String),
    /// Ends the connection with a reason.
    Kick(Component),
    /// Lets a player who came back from the game join again.
    Return,
}

/// The handshake of a login.
#[derive(Debug, Clone)]
pub struct Shake {
    /// Host field as the client sent it.
    pub host: String,
    /// Address the connection came from.
    pub socket: SocketAddr,
    /// The server reads proxy data from the host field by itself.
    pub proxied: bool,
}

/// What a plugin read from a handshake.
#[derive(Debug, Clone, Default)]
pub struct Shaken {
    /// Host the client connected to.
    pub host: Option<String>,
    /// Address of the client.
    pub address: Option<String>,
    /// Player id.
    pub id: Option<Uuid>,
    /// Profile properties as JSON.
    pub properties: Option<String>,
}

/// Where a player enters the game.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// World index.
    pub world: i32,
    /// Position.
    pub pos: [f64; 3],
    /// Yaw and pitch.
    pub turn: [f32; 2],
}

/// Plugin listeners of connections. Every method but listening may block.
pub trait ConnectionHook: Send + Sync {
    /// True when a plugin listens to handshakes.
    fn reads_handshakes(&self) -> bool;
    /// Lets plugins read a handshake. None leaves it to the server.
    fn handshake(&self, shake: &Shake) -> Option<Result<Shaken, Component>>;
    /// A connection starts its configuration.
    fn begin(&self, connection: &Configuring);
    /// Settles the links the client gets.
    fn links(&self, connection: &Configuring, links: Vec<ServerLinkEntry>) -> Vec<ServerLinkEntry>;
    /// Settles the code of conduct the client gets.
    fn conduct(&self, connection: &Configuring, text: Option<String>) -> Option<String>;
    /// True when a plugin holds connections before the join.
    fn holds(&self) -> bool;
    /// Runs the listeners that hold a connection. Returns where its player enters.
    fn hold(&self, connection: &Configuring) -> Option<Place>;
    /// A player came back to configuration from the game.
    fn came_back(&self, connection: &Configuring);
    /// True when a plugin settles where players enter.
    fn places(&self) -> bool;
    /// Settles where a player who came back enters.
    fn place(&self, connection: &Configuring) -> Option<Place>;
    /// Passes an answer of the client on.
    fn answer(&self, connection: i32, answer: Answer);
    /// True when plugins need the plugin messages of a connection.
    fn hears_messages(&self, _connection: i32) -> bool {
        false
    }
    /// Passes a plugin message of the client on.
    fn message(&self, _connection: &Configuring, _channel: &str, _data: &[u8]) {}
}

/// What the configuration loop has to do for plugins next.
pub(crate) enum Step {
    /// A plugin gave an order.
    Order(Order),
    /// Every listener returned.
    Done(Option<Place>),
}

// The listeners that hold the connection.
enum Hold {
    None,
    Running(JoinHandle<Option<Place>>),
    Over(Option<Place>),
}

/// Plugin side of one connection until its player joins.
pub(crate) struct Talk {
    pub id: i32,
    orders: mpsc::UnboundedReceiver<Order>,
    hold: Hold,
    asked: Vec<String>,
    /// Who passed the login listeners.
    pub passed: Option<Caller>,
}

/// The next number of a connection.
pub(crate) fn number() -> i32 {
    static NEXT: AtomicI32 = AtomicI32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Talk {
    /// Lets plugins give orders to a numbered connection.
    pub(crate) fn open(net: &Net, id: i32) -> Self {
        let (tx, orders) = mpsc::unbounded_channel();
        net.configuring.lock().insert(id, tx);
        Self {
            id,
            orders,
            hold: Hold::None,
            asked: Vec::new(),
            passed: None,
        }
    }

    /// Starts the listeners that hold the connection. False when there are none.
    pub(crate) fn hold(&mut self, net: &Net, make: impl FnOnce() -> Configuring) -> bool {
        let Some(hook) = net.connections.get().filter(|h| h.holds()).cloned() else {
            return false;
        };
        let connection = make();
        self.hold = Hold::Running(spawn_blocking(move || hook.hold(&connection)));
        true
    }

    /// Asks plugins where a player who came back enters. False when none cares.
    pub(crate) fn place(&mut self, net: &Net, make: impl FnOnce() -> Configuring) -> bool {
        let Some(hook) = net.connections.get().filter(|h| h.places()).cloned() else {
            return false;
        };
        let connection = make();
        self.hold = Hold::Running(spawn_blocking(move || hook.place(&connection)));
        true
    }

    /// Waits for the next step. Orders come before the end of the listeners that gave them.
    pub(crate) async fn step(&mut self) -> Step {
        if let Hold::Running(running) = &mut self.hold {
            tokio::select! {
                biased;
                Some(order) = self.orders.recv() => return Step::Order(order),
                place = running => self.hold = Hold::Over(place.ok().flatten()),
            }
        }
        if let Hold::Over(place) = self.hold {
            if let Ok(order) = self.orders.try_recv() {
                return Step::Order(order);
            }
            self.hold = Hold::None;
            return Step::Done(place);
        }
        match self.orders.recv().await {
            Some(order) => Step::Order(order),
            None => std::future::pending().await,
        }
    }

    /// An order that already waits.
    pub(crate) fn waiting(&mut self) -> Option<Order> {
        self.orders.try_recv().ok()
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

    /// Hands an answer of the client to the plugins.
    pub(crate) async fn answer(&self, net: &Net, answer: Answer) {
        let id = self.id;
        net.hook(move |h| h.answer(id, answer)).await;
    }

    /// Ends the hold of plugins on the connection.
    pub(crate) async fn close(self, net: &Net) {
        net.configuring.lock().remove(&self.id);
        self.answer(net, Answer::Closed).await;
    }
}

impl Net {
    /// Notes a connection that ended before its player joined.
    pub(crate) fn lose(&self, caller: Caller) {
        caller.gone.store(true, Ordering::Release);
        self.lost.push(caller);
    }

    /// Tells whether plugins need the plugin messages of a connection.
    pub(crate) fn hears_messages(&self, connection: i32) -> bool {
        self.connections
            .get()
            .is_some_and(|h| h.hears_messages(connection))
    }

    /// Installs the connection hook of plugins.
    pub fn set_connection_hook(&self, hook: Arc<dyn ConnectionHook>) {
        let _ = self.connections.set(hook);
    }

    /// Gives an order to a connection. False when its player joined or left.
    pub fn order(&self, connection: i32, order: Order) -> bool {
        let orders = self.configuring.lock();
        orders
            .get(&connection)
            .is_some_and(|tx| tx.send(order).is_ok())
    }

    /// Runs plugin listeners on a thread that may block. None without plugins.
    pub(crate) async fn hook<R: Send + 'static>(
        &self,
        run: impl FnOnce(&dyn ConnectionHook) -> R + Send + 'static,
    ) -> Option<R> {
        let hook = self.connections.get()?.clone();
        spawn_blocking(move || run(hook.as_ref())).await.ok()
    }
}
