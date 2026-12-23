use parking_lot::Mutex;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;
use std::time::{Duration, Instant};

// Rest between two log lines about refused connections.
const REPORT_PAUSE: Duration = Duration::from_secs(10);

/// Limits of connections that did not log in yet. Zero turns a limit off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Limits {
    /// Most connections that wait in total.
    pub waiting: usize,
    /// Most connections of one address that wait.
    pub waiting_per_address: usize,
    /// Time between two logins of one address.
    pub login_pause: Duration,
}

/// Counts the connections that did not log in yet.
pub struct Entrance {
    limits: Limits,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    total: usize,
    waiting: HashMap<IpAddr, usize>,
    // When an address last logged in.
    logins: HashMap<IpAddr, Instant>,
    swept: Option<Instant>,
    refused: usize,
    reported: Option<Instant>,
}

/// A connection over a limit.
#[derive(Debug, PartialEq, Eq)]
pub struct Refused {
    /// How many were refused since the last report once a new one is due.
    pub report: Option<usize>,
}

/// The place of one waiting connection.
pub struct Seat {
    entrance: Arc<Entrance>,
    source: IpAddr,
}

// One home usually owns a whole IPv6 network of 64 bits.
fn source(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let network = u128::from(v6) >> 64 << 64;
            IpAddr::V6(Ipv6Addr::from(network))
        }
        v4 => v4,
    }
}

impl State {
    fn add(&mut self, source: IpAddr) {
        self.total += 1;
        *self.waiting.entry(source).or_default() += 1;
    }

    fn remove(&mut self, source: IpAddr) {
        self.total = self.total.saturating_sub(1);
        if let Some(n) = self.waiting.get_mut(&source) {
            *n -= 1;
            if *n == 0 {
                self.waiting.remove(&source);
            }
        }
    }

    // Counts a refused connection.
    fn refuse(&mut self, now: Instant) -> Refused {
        self.refused += 1;
        let due = self
            .reported
            .is_none_or(|t| now.duration_since(t) >= REPORT_PAUSE);
        let report = due.then(|| std::mem::take(&mut self.refused));
        if due {
            self.reported = Some(now);
        }
        Refused { report }
    }
}

impl Entrance {
    /// An entrance with these limits.
    pub fn new(limits: Limits) -> Arc<Self> {
        Arc::new(Self {
            limits,
            state: Mutex::default(),
        })
    }

    /// Lets a connection in until its seat is dropped.
    pub fn enter(self: &Arc<Self>, ip: IpAddr) -> Result<Seat, Refused> {
        let source = source(ip);
        let over = |n: usize, most: usize| most > 0 && n >= most;
        let mut state = self.state.lock();
        let same = state.waiting.get(&source).copied().unwrap_or(0);
        if over(state.total, self.limits.waiting) || over(same, self.limits.waiting_per_address) {
            return Err(state.refuse(Instant::now()));
        }
        state.add(source);
        Ok(Seat {
            entrance: self.clone(),
            source,
        })
    }

    // How many connections wait now.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.state.lock().total
    }

    /// Whether an address logs in again too soon.
    pub fn too_soon(&self, ip: IpAddr) -> bool {
        self.too_soon_at(ip, Instant::now())
    }

    fn too_soon_at(&self, ip: IpAddr, now: Instant) -> bool {
        let (pause, source) = (self.limits.login_pause, source(ip));
        if pause.is_zero() || ip.to_canonical().is_loopback() {
            return false;
        }
        let recent = |t: Instant| now.duration_since(t) < pause;
        let mut state = self.state.lock();
        if !state.swept.is_some_and(recent) {
            state.logins.retain(|_, t| recent(*t));
            state.swept = Some(now);
        }
        if state.logins.get(&source).copied().is_some_and(recent) {
            return true;
        }
        state.logins.insert(source, now);
        false
    }
}

impl Seat {
    /// Counts the connection for another address.
    pub fn belongs_to(&mut self, ip: IpAddr) {
        let to = source(ip);
        let mut state = self.entrance.state.lock();
        state.remove(self.source);
        state.add(to);
        self.source = to;
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.entrance.state.lock().remove(self.source);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn entrance(waiting: usize, waiting_per_address: usize) -> Arc<Entrance> {
        Entrance::new(Limits {
            waiting,
            waiting_per_address,
            login_pause: Duration::from_secs(4),
        })
    }

    #[test]
    fn one_address_keeps_only_so_many_places() {
        let e = entrance(0, 2);
        let first = e.enter(ip("10.0.0.1")).ok().unwrap();
        let _second = e.enter(ip("10.0.0.1")).ok().unwrap();
        assert!(e.enter(ip("10.0.0.1")).is_err());
        assert!(e.enter(ip("::ffff:10.0.0.1")).is_err());
        let _other = e.enter(ip("10.0.0.2")).ok().unwrap();
        drop(first);
        assert!(e.enter(ip("10.0.0.1")).is_ok());
    }

    #[test]
    fn an_ipv6_network_counts_as_one_address() {
        let e = entrance(0, 1);
        let _first = e.enter(ip("2001:db8:1:2::1")).ok().unwrap();
        assert!(e.enter(ip("2001:db8:1:2:ffff::9")).is_err());
        assert!(e.enter(ip("2001:db8:1:3::1")).is_ok());
    }

    #[test]
    fn all_addresses_share_the_total() {
        let e = entrance(2, 0);
        let first = e.enter(ip("10.0.0.1")).ok().unwrap();
        let _second = e.enter(ip("10.0.0.2")).ok().unwrap();
        assert!(e.enter(ip("10.0.0.3")).is_err());
        drop(first);
        assert!(e.enter(ip("10.0.0.3")).is_ok());
    }

    #[test]
    fn zero_lets_a_thousand_clients_of_one_address_in() {
        let e = entrance(0, 0);
        let all: Vec<Seat> = (0..1000)
            .map(|_| e.enter(ip("127.0.0.1")).ok().unwrap())
            .collect();
        assert_eq!(e.state.lock().total, 1000);
        drop(all);
        let state = e.state.lock();
        assert_eq!((state.total, state.waiting.len()), (0, 0));
    }

    #[test]
    fn a_seat_moves_to_the_real_address() {
        let e = entrance(0, 1);
        let mut seat = e.enter(ip("10.0.0.1")).ok().unwrap();
        seat.belongs_to(ip("10.0.0.2"));
        assert!(e.enter(ip("10.0.0.2")).is_err());
        assert!(e.enter(ip("10.0.0.1")).is_ok());
        drop(seat);
        assert!(e.state.lock().waiting.is_empty());
    }

    #[test]
    fn refused_connections_are_reported_together() {
        let mut state = State::default();
        let start = Instant::now();
        assert_eq!(state.refuse(start).report, Some(1));
        for _ in 0..5 {
            assert_eq!(state.refuse(start).report, None);
        }
        assert_eq!(state.refuse(start + REPORT_PAUSE).report, Some(6));
    }

    #[test]
    fn logins_of_one_address_need_a_pause() {
        let e = entrance(0, 0);
        let start = Instant::now();
        let after = |ms: u64| start + Duration::from_millis(ms);
        assert!(!e.too_soon_at(ip("10.0.0.1"), start));
        assert!(!e.too_soon_at(ip("10.0.0.2"), start));
        assert!(e.too_soon_at(ip("10.0.0.1"), after(3000)));
        // A refused login does not start the pause again.
        assert!(!e.too_soon_at(ip("10.0.0.1"), after(4000)));
        assert!(e.too_soon_at(ip("10.0.0.1"), after(5000)));
        assert!(!e.too_soon_at(ip("10.0.0.3"), after(60_000)));
        assert_eq!(e.state.lock().logins.len(), 1, "old logins are forgotten");
    }

    #[test]
    fn this_computer_never_waits_between_logins() {
        let e = entrance(0, 0);
        for address in ["127.0.0.1", "::1", "::ffff:127.0.0.1"] {
            assert!(!e.too_soon(ip(address)));
            assert!(!e.too_soon(ip(address)));
        }
    }
}
