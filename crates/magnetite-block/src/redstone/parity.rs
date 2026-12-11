// Compares redstone contraptions tick by tick with vanilla, skipped without MAGNETITE_VANILLA_JAR.

use super::container::{container_size, read_items, write_items};
use super::testlevel::TestLevel;
use crate::level::{Level, Pos};
use crate::state;
use magnetite_data::registries::ITEM;
use magnetite_protocol::types::ItemStack;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

// A vanilla 26.3 server jar named by the MAGNETITE_VANILLA_JAR variable.
fn vanilla_jar() -> Option<String> {
    std::env::var("MAGNETITE_VANILLA_JAR")
        .ok()
        .filter(|p| std::path::Path::new(p).exists())
}
// Vanilla y of the floor block in a flat world, one below the contraption layer.
const FLOOR_Y: i32 = -61;
const BAND: i32 = 40;

struct Vanilla {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

impl Vanilla {
    fn start() -> Option<Self> {
        let jar = vanilla_jar()?;
        let dir = std::env::temp_dir().join(format!("magnetite-parity-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(dir.join("eula.txt"), "eula=true\n").ok()?;
        std::fs::write(
            dir.join("server.properties"),
            "level-type=minecraft\\:flat\nspawn-protection=0\nonline-mode=false\nlevel-seed=1\ngenerate-structures=false\nspawn-monsters=false\nview-distance=4\nsimulation-distance=4\npause-when-empty-seconds=0\n",
        )
        .ok()?;
        let mut child = Command::new("java")
            .args(["-jar", &jar, "--nogui"])
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdin = child.stdin.take()?;
        let out = child.stdout.take()?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut v = Vanilla {
            child,
            stdin,
            lines: rx,
        };
        v.wait_for("Done (", Duration::from_secs(300))?;
        std::thread::sleep(Duration::from_secs(15));
        Some(v)
    }

    fn send(&mut self, cmd: &str) {
        writeln!(self.stdin, "{cmd}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn wait_for(&mut self, needle: &str, limit: Duration) -> Option<String> {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if let Ok(l) = self.lines.recv_timeout(Duration::from_millis(200)) {
                if l.contains(needle) {
                    return Some(l);
                }
                eprintln!("vanilla: {l}");
            }
        }
        None
    }

    fn game_time(&mut self) -> i64 {
        self.send("time query gametime");
        let l = self
            .wait_for("The game time is", Duration::from_secs(30))
            .expect("time reply");
        l.rsplit("The game time is ")
            .next()
            .and_then(|t| t.split_whitespace().next()?.parse().ok())
            .expect("time number")
    }

    fn step(&mut self) {
        let before = self.game_time();
        self.send("tick step 1");
        loop {
            std::thread::sleep(Duration::from_millis(20));
            if self.game_time() > before {
                return;
            }
        }
    }

    // Runs test commands in one batch, true for each that printed Test passed.
    fn tests(&mut self, cmds: &[String]) -> Vec<bool> {
        for c in cmds {
            self.send(c);
        }
        let mut out = Vec::new();
        let end = Instant::now() + Duration::from_secs(120);
        while out.len() < cmds.len() && Instant::now() < end {
            if let Ok(l) = self.lines.recv_timeout(Duration::from_millis(200)) {
                if l.contains("Test passed") {
                    out.push(true);
                } else if l.contains("Test failed") {
                    out.push(false);
                }
            }
        }
        assert_eq!(out.len(), cmds.len(), "vanilla answered every query");
        out
    }
}

impl Drop for Vanilla {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "stop");
        let _ = self.stdin.flush();
        std::thread::sleep(Duration::from_secs(3));
        let _ = self.child.kill();
    }
}

enum Act {
    Place(Pos, &'static str),
    Items(Pos, Vec<(usize, &'static str, i32)>),
    Tick(i32),
}

struct Contraption {
    name: &'static str,
    acts: Vec<Act>,
    area: (Pos, Pos),
    containers: Vec<Pos>,
}

fn parse(spec: &str) -> (String, Vec<(String, String)>) {
    match spec.split_once('[') {
        Some((n, rest)) => {
            let props = rest
                .trim_end_matches(']')
                .split(',')
                .filter_map(|kv| kv.split_once('='))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect();
            (n.to_owned(), props)
        }
        None => (spec.to_owned(), Vec::new()),
    }
}

fn full_spec(s: u32) -> String {
    let mut out = state::name(s).to_owned();
    let props: Vec<String> = state::info(s)
        .properties
        .iter()
        .filter_map(|(k, _)| state::prop(s, k).map(|v| format!("{k}={v}")))
        .collect();
    if !props.is_empty() {
        out.push_str(&format!("[{}]", props.join(",")));
    }
    out
}

fn vpos(p: Pos, band: i32) -> Pos {
    [p[0], p[1] + FLOOR_Y, p[2] + band]
}

fn run_vanilla_act(v: &mut Vanilla, act: &Act, band: i32) {
    match act {
        Act::Place(p, spec) => {
            let q = vpos(*p, band);
            v.send(&format!("setblock {} {} {} {spec}", q[0], q[1], q[2]));
        }
        Act::Items(p, items) => {
            let q = vpos(*p, band);
            let list: Vec<String> = items
                .iter()
                .map(|(s, n, c)| format!("{{Slot:{s}b,id:\"minecraft:{n}\",count:{c}}}"))
                .collect();
            v.send(&format!(
                "data merge block {} {} {} {{Items:[{}]}}",
                q[0],
                q[1],
                q[2],
                list.join(",")
            ));
        }
        Act::Tick(_) => {}
    }
}

fn run_magnetite_act(l: &mut TestLevel, act: &Act) {
    match act {
        Act::Place(p, spec) => {
            let (n, props) = parse(spec);
            let props: Vec<(&str, &str)> = props
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            l.put_raw(*p, &n, &props);
        }
        Act::Items(p, items) => {
            let kind = l
                .block_entity(*p)
                .map(|b| b.kind.clone())
                .unwrap_or_default();
            let mut v = vec![ItemStack::empty(); container_size(&kind).unwrap_or(27)];
            for (s, n, c) in items {
                let id = ITEM.id(&format!("minecraft:{n}")).expect("item") as i32;
                v[*s] = ItemStack::new(id, *c);
            }
            if let Some(be) = l.block_entity_mut(*p) {
                write_items(be, &v);
            }
        }
        Act::Tick(_) => {}
    }
}

fn compare(
    v: &mut Vanilla,
    l: &TestLevel,
    c: &Contraption,
    band: i32,
    tick: i32,
    bad: &mut Vec<String>,
) {
    let (lo, hi) = c.area;
    let mut cmds = Vec::new();
    let mut names = Vec::new();
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                let p = [x, y, z];
                let spec = full_spec(l.block(p));
                let q = vpos(p, band);
                cmds.push(format!(
                    "execute if block {} {} {} {spec}",
                    q[0], q[1], q[2]
                ));
                names.push(format!("{p:?} {spec}"));
            }
        }
    }
    for &p in &c.containers {
        let q = vpos(p, band);
        let Some(be) = l.block_entity(p) else {
            continue;
        };
        let size = container_size(&be.kind).unwrap_or(27);
        for (slot, it) in read_items(be, size).iter().enumerate() {
            if it.count > 0 {
                cmds.push(format!(
                    "execute if data block {} {} {} Items[{{Slot:{slot}b,count:{}}}]",
                    q[0], q[1], q[2], it.count
                ));
            } else {
                cmds.push(format!(
                    "execute unless data block {} {} {} Items[{{Slot:{slot}b}}]",
                    q[0], q[1], q[2]
                ));
            }
            names.push(format!("{p:?} slot {slot} count {}", it.count));
        }
    }
    for (ok, n) in v.tests(&cmds).into_iter().zip(names) {
        if !ok {
            bad.push(format!(
                "{} tick {tick}: vanilla differs from magnetite at {n}",
                c.name
            ));
        }
    }
}

fn contraptions() -> Vec<Contraption> {
    let mut out = Vec::new();
    let mut a: Vec<Act> = (1..=17)
        .map(|x| Act::Place([x, 1, 0], "redstone_wire"))
        .collect();
    a.push(Act::Place([0, 1, 0], "redstone_block"));
    a.push(Act::Tick(18));
    out.push(Contraption {
        name: "wire",
        acts: a,
        area: ([0, 1, -1], [18, 1, 1]),
        containers: vec![],
    });
    out.push(Contraption {
        name: "repeaters",
        acts: vec![
            Act::Place([4, 1, 0], "redstone_wire"),
            Act::Place([1, 1, 0], "repeater[facing=west,delay=1]"),
            Act::Place([2, 1, 0], "repeater[facing=west,delay=2]"),
            Act::Place([3, 1, 0], "repeater[facing=west,delay=4]"),
            Act::Place([0, 1, 0], "redstone_block"),
            Act::Tick(14),
            Act::Place([0, 1, 0], "air"),
            Act::Tick(14),
        ],
        area: ([0, 1, -1], [5, 1, 1]),
        containers: vec![],
    });
    out.push(Contraption {
        name: "torch tower",
        acts: vec![
            Act::Place([1, 1, 0], "stone"),
            Act::Place([1, 2, 0], "redstone_torch"),
            Act::Place([1, 3, 0], "stone"),
            Act::Place([1, 4, 0], "redstone_torch"),
            Act::Place([1, 5, 0], "stone"),
            Act::Place([1, 6, 0], "redstone_torch"),
            Act::Place([0, 1, 0], "repeater[facing=west,delay=1]"),
            Act::Place([-1, 1, 0], "redstone_block"),
            Act::Tick(14),
            Act::Place([-1, 1, 0], "air"),
            Act::Tick(14),
        ],
        area: ([-1, 1, 0], [2, 6, 0]),
        containers: vec![],
    });
    out.push(Contraption {
        name: "burnout",
        acts: vec![
            Act::Place([5, 1, 0], "stone"),
            Act::Place([5, 2, 0], "redstone_torch"),
            Act::Place([4, 1, 0], "observer[facing=west]"),
            Act::Place([3, 1, 0], "observer[facing=east]"),
            Act::Tick(90),
        ],
        area: ([2, 1, 0], [6, 2, 0]),
        containers: vec![],
    });
    out.push(Contraption {
        name: "observer clock",
        acts: vec![
            Act::Place([0, 1, 0], "observer[facing=east]"),
            Act::Place([1, 1, 0], "observer[facing=west]"),
            Act::Tick(30),
        ],
        area: ([-1, 1, 0], [2, 1, 0]),
        containers: vec![],
    });
    for n in [12, 13] {
        let mut a: Vec<Act> = (1..=n).map(|x| Act::Place([x, 1, 0], "stone")).collect();
        a.push(Act::Place([0, 1, 0], "piston[facing=east]"));
        a.push(Act::Place([0, 1, 1], "redstone_block"));
        a.push(Act::Tick(8));
        a.push(Act::Place([0, 1, 1], "air"));
        a.push(Act::Tick(8));
        out.push(Contraption {
            name: if n == 12 { "piston 12" } else { "piston 13" },
            acts: a,
            area: ([0, 1, 0], [15, 1, 1]),
            containers: vec![],
        });
    }
    out.push(Contraption {
        name: "quasi piston",
        acts: vec![
            Act::Place([1, 10, 0], "stone"),
            Act::Place([0, 10, 0], "sticky_piston[facing=east]"),
            Act::Place([0, 12, 0], "redstone_block"),
            Act::Tick(3),
            Act::Place([0, 11, 0], "stone"),
            Act::Tick(8),
            Act::Place([0, 12, 0], "air"),
            Act::Place([0, 11, 0], "air"),
            Act::Tick(8),
        ],
        area: ([0, 10, 0], [3, 12, 0]),
        containers: vec![],
    });
    out.push(Contraption {
        name: "hoppers",
        acts: vec![
            Act::Place([0, 1, 0], "hopper[facing=east]"),
            Act::Place([1, 1, 0], "hopper[facing=east]"),
            Act::Place([2, 1, 0], "hopper[facing=east]"),
            Act::Place([3, 1, 0], "chest"),
            Act::Items([0, 1, 0], vec![(0, "cobblestone", 4), (2, "stick", 2)]),
            Act::Tick(50),
        ],
        area: ([0, 1, 0], [3, 1, 0]),
        containers: vec![[0, 1, 0], [1, 1, 0], [2, 1, 0], [3, 1, 0]],
    });
    let items: Vec<(usize, &str, i32)> = (0..14).map(|i| (i, "cobblestone", 64)).collect();
    let mut a = vec![Act::Place([1, 1, 0], "chest"), Act::Items([1, 1, 0], items)];
    for z in 1..=12 {
        a.push(Act::Place([0, 1, z], "redstone_wire"));
    }
    a.push(Act::Place(
        [0, 1, 0],
        "comparator[facing=east,mode=subtract]",
    ));
    a.push(Act::Place([-1, 1, 0], "redstone_wire"));
    a.push(Act::Place([0, 1, 13], "redstone_block"));
    a.push(Act::Tick(10));
    a.push(Act::Place([0, 1, 13], "air"));
    a.push(Act::Tick(10));
    out.push(Contraption {
        name: "comparator subtract",
        acts: a,
        area: ([-1, 1, 0], [1, 1, 13]),
        containers: vec![[1, 1, 0]],
    });
    out
}

#[test]
#[ignore = "drives the vanilla server, run with --ignored"]
fn matches_vanilla_tick_by_tick() {
    let Some(mut v) = Vanilla::start() else {
        eprintln!("vanilla jar missing, parity test skipped");
        return;
    };
    v.send("tick freeze");
    v.send("gamerule random_tick_speed 0");
    let list = contraptions();
    // Every band must be loaded before it is built and queried.
    let far = list.len() as i32 * BAND + 16;
    v.send(&format!("forceload add -16 -16 63 {far}"));
    std::thread::sleep(Duration::from_secs(20));
    let mut bad = Vec::new();
    for (i, c) in list.iter().enumerate() {
        let band = i as i32 * BAND;
        v.send(&format!(
            "fill -5 {FLOOR_Y} {} 45 {FLOOR_Y} {} stone",
            band - 5,
            band + BAND - 6
        ));
        v.send(&format!(
            "fill -5 {} {} 45 {} {} air",
            FLOOR_Y + 1,
            band - 5,
            FLOOR_Y + 8,
            band + BAND - 6
        ));
        v.step();
        let mut l = TestLevel::new();
        l.floor(-5..=45, -5..=BAND - 6);
        let mut t = 0;
        compare(&mut v, &l, c, band, t, &mut bad);
        for act in &c.acts {
            match act {
                Act::Tick(n) => {
                    for _ in 0..*n {
                        v.step();
                        l.tick();
                        t += 1;
                        compare(&mut v, &l, c, band, t, &mut bad);
                    }
                }
                other => {
                    run_vanilla_act(&mut v, other, band);
                    run_magnetite_act(&mut l, other);
                    compare(&mut v, &l, c, band, t, &mut bad);
                }
            }
        }
    }
    for b in bad.iter().take(60) {
        eprintln!("{b}");
    }
    assert!(bad.is_empty(), "{} mismatches with vanilla", bad.len());
}
