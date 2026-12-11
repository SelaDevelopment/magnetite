// Compares the locator bar upkeep with the plain pass that redoes every pair on every due tick.

use super::*;
use crate::game::test_server::TestServer;
use parking_lot::Mutex;

// The former upkeep, every due receiver walks every source.
#[derive(Default)]
struct Plain {
    conns: HashMap<i32, HashMap<i32, (Mode, Uuid, WaypointIcon)>>,
}

impl Plain {
    fn run(&mut self, tick: u64, enabled: bool, ids: &[i32], sources: &[Source], due: &[Recv<'_>]) {
        if ids.is_empty() {
            self.conns.clear();
            return;
        }
        if tick.is_multiple_of(100) {
            self.conns.retain(|r, _| ids.contains(r));
            for row in self.conns.values_mut() {
                row.retain(|s, _| ids.contains(s));
            }
        }
        let by_id: HashMap<i32, usize> =
            sources.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        for r in due {
            let mut row = self.conns.remove(&r.rid).unwrap_or_default();
            plain_row(r, &mut row, sources, &by_id, enabled);
            if !row.is_empty() {
                self.conns.insert(r.rid, row);
            }
        }
    }
}

fn plain_row(
    r: &Recv<'_>,
    row: &mut HashMap<i32, (Mode, Uuid, WaypointIcon)>,
    sources: &[Source],
    by_id: &HashMap<i32, usize>,
    enabled: bool,
) {
    let live = enabled && r.receive > 0.0;
    let seen = |s: &Source| s.id != r.rid && s.dim == r.dim && live;
    for s in sources {
        if !seen(s) {
            continue;
        }
        let dist = distance(s.pos, r.pos);
        let ignore = if r.spectator {
            false
        } else if !s.spectator && !r.rides.contains(&s.id) {
            dist >= s.range.min(r.receive)
        } else {
            true
        };
        let far = dist > REALLY_FAR;
        let visible = |c: [i32; 2]| r.bar.has_chunk(ChunkPos::new(c[0], c[1]));
        let cur_block = block_of(s.pos);
        let cur_chunk = chunk_of(s.pos);
        let make = || -> Option<Mode> {
            if ignore {
                None
            } else if far {
                Some(Mode::Azimuth(azimuth(s.pos, r.pos)))
            } else if !visible(cur_chunk) {
                Some(Mode::Chunk(cur_chunk))
            } else {
                Some(Mode::Block(cur_block))
            }
        };
        match row.get_mut(&s.id) {
            Some(conn) => {
                let broken = match conn.0 {
                    Mode::Azimuth(_) => ignore || visible(cur_chunk) || !far,
                    Mode::Block(last) => {
                        ignore || (0..3).map(|i| (last[i] - cur_block[i]).abs()).sum::<i32>() > 1
                    }
                    Mode::Chunk(last) => {
                        ignore
                            || (last[0] - cur_chunk[0])
                                .abs()
                                .max((last[1] - cur_chunk[1]).abs())
                                > 1
                            || visible(last)
                    }
                };
                if !broken {
                    let next = match conn.0 {
                        Mode::Azimuth(last) => {
                            let now = azimuth(s.pos, r.pos);
                            ((now - last).abs() > AZIMUTH_EPSILON).then_some(Mode::Azimuth(now))
                        }
                        Mode::Block(last) => (last != cur_block).then_some(Mode::Block(cur_block)),
                        Mode::Chunk(last) => (last != cur_chunk).then_some(Mode::Chunk(cur_chunk)),
                    };
                    if next.is_some() || conn.2 != *s.icon {
                        let m = next.unwrap_or(conn.0);
                        *conn = (m, conn.1, (*s.icon).clone());
                        r.bar.send(burst(s.encoded(2, Some(m))));
                    }
                } else if let Some(m) = make() {
                    *conn = (m, s.uuid, (*s.icon).clone());
                    r.bar.send(burst(s.encoded(0, Some(m))));
                } else {
                    r.bar.send(burst(s.untrack()));
                    row.remove(&s.id);
                }
            }
            None => {
                if let Some(m) = make() {
                    row.insert(s.id, (m, s.uuid, (*s.icon).clone()));
                    r.bar.send(burst(s.encoded(0, Some(m))));
                }
            }
        }
    }
    row.retain(|sid, c| {
        let keep = by_id.get(sid).is_some_and(|&i| seen(&sources[i]));
        if !keep {
            r.bar.send(burst(Arc::new(untrack(c.1).to_bytes())));
        }
        keep
    });
}

struct Mock {
    chunks: HashSet<ChunkPos>,
    version: u64,
    out: Mutex<Vec<Bytes>>,
}

impl Bar for Mock {
    fn has_chunk(&self, pos: ChunkPos) -> bool {
        self.chunks.contains(&pos)
    }

    fn chunks_version(&self) -> u64 {
        self.version
    }

    fn send(&self, packets: Burst) {
        self.out.lock().extend(packets.to_packets());
    }
}

fn burst(p: Bytes) -> Burst {
    let mut b = Burst::new();
    b.push_shared(&p);
    b
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn float(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (self.next() >> 11) as f64 / (1u64 << 53) as f64 * (hi - lo)
    }
}

struct Player {
    id: i32,
    pos: [f64; 3],
    dim: u8,
    spectator: bool,
    sneaking: bool,
    range: f64,
    receive: f64,
    icon: Arc<WaypointIcon>,
    rides: Vec<i32>,
    chunks: HashSet<ChunkPos>,
    version: u64,
    online: bool,
    entity: bool,
}

const RANGES: [f64; 4] = [6.0e7, 6.0e7, 40.0, 120.0];
const STYLES: [&str; 2] = [DEFAULT_STYLE, "minecraft:bowtie"];

fn icon(rng: &mut Rng) -> WaypointIcon {
    WaypointIcon {
        style: STYLES[rng.below(2) as usize].to_owned(),
        color: rng
            .chance(50)
            .then_some(WaypointColor { r: 200, g: 0, b: 0 }),
    }
}

impl Player {
    fn new(id: i32, rng: &mut Rng) -> Self {
        let mut p = Self {
            id,
            pos: [rng.float(-500.0, 500.0), 64.0, rng.float(-500.0, 500.0)],
            dim: 0,
            spectator: false,
            sneaking: false,
            range: 6.0e7,
            receive: 6.0e7,
            icon: Arc::new(icon(rng)),
            rides: Vec::new(),
            chunks: HashSet::new(),
            version: 0,
            online: true,
            entity: true,
        };
        p.load_chunks(rng, &[]);
        p
    }

    // The square of chunks around the player, now and then with a hole, and some far ones.
    fn load_chunks(&mut self, rng: &mut Rng, spots: &[[i32; 2]]) {
        let c = chunk_of(self.pos);
        let radius = 2 + rng.below(3) as i32;
        self.chunks.clear();
        for x in -radius..=radius {
            for z in -radius..=radius {
                if !rng.chance(5) {
                    self.chunks.insert(ChunkPos::new(c[0] + x, c[1] + z));
                }
            }
        }
        for s in spots {
            if rng.chance(20) {
                self.chunks.insert(ChunkPos::new(s[0], s[1]));
            }
        }
        self.version += 1;
    }

    fn step(&mut self, rng: &mut Rng, ids: &[i32], spots: &[[i32; 2]], activity: u64) {
        if !rng.chance(activity) {
            return;
        }
        let before = chunk_of(self.pos);
        match rng.below(10) {
            0..=3 => {}
            4..=7 => {
                self.pos[0] += rng.float(-1.5, 1.5);
                self.pos[2] += rng.float(-1.5, 1.5);
                if rng.chance(20) {
                    self.pos[1] += rng.float(-1.0, 1.0);
                }
            }
            8 => {
                self.pos[0] += rng.float(-40.0, 40.0);
                self.pos[2] += rng.float(-40.0, 40.0);
            }
            _ => self.pos = [rng.float(-500.0, 500.0), 64.0, rng.float(-500.0, 500.0)],
        }
        if chunk_of(self.pos) != before || rng.chance(3) {
            self.load_chunks(rng, spots);
        }
        if rng.chance(2) {
            self.dim = (rng.below(4) == 0) as u8;
        }
        if rng.chance(2) {
            self.spectator = !self.spectator;
        }
        if rng.chance(3) {
            self.sneaking = !self.sneaking;
        }
        if rng.chance(2) {
            self.range = RANGES[rng.below(4) as usize];
        }
        if rng.chance(2) {
            self.receive = [6.0e7, 50.0, 300.0, 0.0][rng.below(4) as usize];
        }
        if rng.chance(3) {
            // A fresh icon, the same value half of the time.
            let next = if rng.chance(50) {
                (*self.icon).clone()
            } else {
                icon(rng)
            };
            self.icon = Arc::new(next);
        }
        if rng.chance(2) {
            self.rides.clear();
            if rng.chance(50) && !ids.is_empty() {
                self.rides.push(ids[rng.below(ids.len() as u64) as usize]);
            }
            self.rides.sort_unstable();
            self.rides.dedup();
        }
        if rng.chance(1) {
            self.entity = !self.entity;
        }
    }

    fn mock(&self) -> Mock {
        Mock {
            chunks: self.chunks.clone(),
            version: self.version,
            out: Mutex::new(Vec::new()),
        }
    }

    fn source(&self) -> Option<Source> {
        (self.online && self.entity && !self.sneaking && self.range > 0.0).then(|| {
            Source::new(
                self.id,
                Uuid::from_u128(self.id as u128 + 1),
                self.pos,
                self.dim,
                self.spectator,
                self.range,
                self.icon.clone(),
            )
        })
    }
}

fn recv<'a>(p: &Player, bar: &'a Mock) -> Recv<'a> {
    Recv {
        rid: p.id,
        pos: p.pos,
        dim: p.dim,
        spectator: p.spectator,
        rides: p.rides.clone(),
        receive: p.receive,
        bar,
    }
}

// Runs both upkeeps over random movement and checks every player gets the same packets each tick.
fn compare(seed: u64, ticks: usize, activity: u64) -> usize {
    let mut rng = Rng(seed);
    let mut players: Vec<Player> = (0..16).map(|i| Player::new(i, &mut rng)).collect();
    let mut next_id = players.len() as i32;
    let (mut plain, mut fresh) = (Plain::default(), Waypoints::default());
    let mut tick = 1u64;
    let mut enabled = true;
    let mut sent = 0;
    for _ in 0..ticks {
        tick += match rng.below(20) {
            0 => 0,
            1 => 2 + rng.below(9),
            _ => 1,
        };
        if rng.chance(1) {
            enabled = !enabled;
        }
        let ids: Vec<i32> = players.iter().filter(|p| p.online).map(|p| p.id).collect();
        let spots: Vec<[i32; 2]> = players
            .iter()
            .filter(|p| p.online)
            .map(|p| chunk_of(p.pos))
            .collect();
        for p in players.iter_mut().filter(|p| p.online) {
            p.step(&mut rng, &ids, &spots, activity);
        }
        if rng.chance(4)
            && let Some(p) = players
                .iter_mut()
                .filter(|p| p.online)
                .nth(rng.below(8) as usize)
        {
            p.online = false;
        }
        if rng.chance(4) || players.iter().all(|p| !p.online) {
            players.push(Player::new(next_id, &mut rng));
            next_id += 1;
        }
        let online: Vec<&Player> = players.iter().filter(|p| p.online).collect();
        let ids: Vec<i32> = online.iter().map(|p| p.id).collect();
        let bars: Vec<(Mock, Mock)> = online.iter().map(|p| (p.mock(), p.mock())).collect();
        let due = |side: usize| -> Vec<Recv<'_>> {
            online
                .iter()
                .zip(&bars)
                .filter(|(p, _)| p.entity && (p.id as u64).wrapping_add(tick).is_multiple_of(STEP))
                .map(|(p, b)| recv(p, if side == 0 { &b.0 } else { &b.1 }))
                .collect()
        };
        let sources = || online.iter().filter_map(|p| p.source()).collect::<Vec<_>>();
        plain.run(tick, enabled, &ids, &sources(), &due(0));
        fresh.run(tick, enabled, &ids, sources(), due(1));
        for (p, (a, b)) in online.iter().zip(&bars) {
            let mut want: Vec<Vec<u8>> = a.out.lock().iter().map(|x| x.to_vec()).collect();
            let mut got: Vec<Vec<u8>> = b.out.lock().iter().map(|x| x.to_vec()).collect();
            want.sort();
            got.sort();
            assert_eq!(got, want, "seed {seed} tick {tick} player {}", p.id);
            sent += want.len();
        }
    }
    sent
}

#[test]
fn upkeep_sends_what_redoing_every_pair_sends() {
    let mut sent = 0;
    for seed in 1..=12u64 {
        let activity = [4, 10, 30, 100][seed as usize % 4];
        sent += compare(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15), 1500, activity);
    }
    assert!(sent > 10_000, "only {sent} packets");
}

// Locator bar tracking packets one player got, as operation and waypoint uuid.
fn tracked_waypoints(s: &mut TestServer, i: usize) -> Vec<(i32, uuid::Uuid)> {
    use magnetite_protocol::packets::play::{TrackedWaypoint, WaypointId};
    use magnetite_protocol::{Decode, Packet};
    s.packets(i)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == TrackedWaypoint::ID).then_some(())?;
            let w = TrackedWaypoint::decode(&mut r).ok()?;
            match w.waypoint.id {
                WaypointId::Uuid(u) => Some((w.operation, u)),
                WaypointId::Name(_) => None,
            }
        })
        .collect()
}

#[test]
fn locator_bar_tracks_and_drops_players() {
    let mut s = TestServer::new("waypoints");
    s.join(0, 3, false);
    s.ingest();
    let uuid = |i: usize| magnetite_net::offline_uuid(&format!("p{i}"));
    for i in 0..3 {
        tracked_waypoints(&mut s, i);
    }
    // Every receiver is due once in four ticks.
    for _ in 0..4 {
        s.game.tick += 1;
        s.game.waypoints_tick();
    }
    for i in 0..3 {
        let mut got = tracked_waypoints(&mut s, i);
        got.sort();
        let mut want: Vec<(i32, uuid::Uuid)> =
            (0..3).filter(|&j| j != i).map(|j| (0, uuid(j))).collect();
        want.sort();
        assert_eq!(got, want, "player {i} tracks the others");
    }
    let gone = s
        .game
        .views
        .iter()
        .find(|(_, v)| v.link.uuid() == uuid(2))
        .map(|(&id, _)| id)
        .expect("player 2");
    s.game.quit(gone);
    for _ in 0..4 {
        s.game.tick += 1;
        s.game.waypoints_tick();
    }
    for i in 0..2 {
        assert_eq!(
            tracked_waypoints(&mut s, i),
            vec![(1, uuid(2))],
            "player {i} drops the one who left"
        );
    }
}
