mod common;
use common::*;
use magnetite_worldgen::random::*;

fn run_seq(r: &mut dyn RandomSource, kind: &str, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..n {
        let s = match kind {
            "long" => r.next_long().to_string(),
            "skip17292long" => r.next_long().to_string(),
            "int" => r.next_int().to_string(),
            "double" => (r.next_double().to_bits() as i64).to_string(),
            "float" => (r.next_float().to_bits() as i32).to_string(),
            "gaussian" => (r.next_gaussian().to_bits() as i64).to_string(),
            "boolean" => (r.next_bool() as i32).to_string(),
            k if k.starts_with("bound") => r.next_int_bound(k[5..].parse().unwrap()).to_string(),
            k => panic!("unknown kind {k}"),
        };
        out.push(s);
    }
    out
}

fn three(r: &mut Random) -> Vec<i64> {
    vec![r.next_long(), r.next_long(), r.next_long()]
}

#[test]
fn random_matches_vanilla() {
    let Some(text) = read_oracle("random.txt") else {
        return;
    };
    let mut checked = 0;
    for line in text.lines() {
        let t: Vec<&str> = line.split(' ').collect();
        let kind = t[0];
        match kind {
            "xoro_seq" | "legacy_seq" => {
                let seed: i64 = t[1].parse().unwrap();
                let k = t[2];
                let n: usize = t[3].parse().unwrap();
                let mut r = Random::new(kind == "legacy_seq", seed);
                if k == "skip17292long" {
                    r.consume_count(17292);
                }
                let got = run_seq(&mut r, k, n);
                assert_eq!(got, t[4..].to_vec(), "{line}");
            }
            "xoro_at" | "legacy_at" => {
                let seed: i64 = t[1].parse().unwrap();
                let mut f = Random::new(kind == "legacy_at", seed).fork_positional();
                let (x, y, z): (i32, i32, i32) = (
                    t[2].parse().unwrap(),
                    t[3].parse().unwrap(),
                    t[4].parse().unwrap(),
                );
                let mut r = f.at(x, y, z);
                assert_eq!(r.next_long().to_string(), t[5], "{line}");
                assert_eq!(r.next_long().to_string(), t[6], "{line}");
                let _ = &mut f;
            }
            "xoro_hash" | "legacy_hash" => {
                let seed: i64 = t[1].parse().unwrap();
                let f = Random::new(kind == "legacy_hash", seed).fork_positional();
                let mut r = f.from_hash_of(t[2]);
                assert_eq!(r.next_long().to_string(), t[3], "{line}");
                assert_eq!(r.next_long().to_string(), t[4], "{line}");
            }
            "xoro_fromseed" | "legacy_fromseed" => {
                let seed: i64 = t[1].parse().unwrap();
                let f = Random::new(kind == "legacy_fromseed", seed).fork_positional();
                let mut r = f.from_seed(t[2].parse().unwrap());
                assert_eq!(r.next_long().to_string(), t[3], "{line}");
            }
            "xoro_fork" | "legacy_fork" => {
                let seed: i64 = t[1].parse().unwrap();
                let mut r = Random::new(kind == "legacy_fork", seed).fork();
                let got: Vec<String> = three(&mut r).iter().map(|v| v.to_string()).collect();
                assert_eq!(got, t[2..5].to_vec(), "{line}");
            }
            "mix" => {
                let v: i64 = t[1].parse().unwrap();
                assert_eq!(mix_stafford13(v).to_string(), t[2], "{line}");
            }
            "upgrade" | "upgrade_unmixed" => {
                let v: i64 = t[1].parse().unwrap();
                let s = if kind == "upgrade" {
                    upgrade_seed_to_128(v)
                } else {
                    upgrade_seed_to_128_unmixed(v)
                };
                assert_eq!(
                    (s.lo.to_string(), s.hi.to_string()),
                    (t[2].to_owned(), t[3].to_owned()),
                    "{line}"
                );
            }
            "seed_hash" => {
                let s = seed_from_hash_of(t[1]);
                assert_eq!(
                    (s.lo.to_string(), s.hi.to_string()),
                    (t[2].to_owned(), t[3].to_owned()),
                    "{line}"
                );
            }
            "mth_seed" => {
                let v = mth_get_seed(
                    t[1].parse().unwrap(),
                    t[2].parse().unwrap(),
                    t[3].parse().unwrap(),
                );
                assert_eq!(v.to_string(), t[4], "{line}");
            }
            k if k.starts_with("wgr_") => {
                let legacy = k == "wgr_legacy";
                let mut w = WorldgenRandom::new(Random::new(legacy, 0));
                let s: i64 = t[2].parse().unwrap();
                let a: i32 = t[3].parse().unwrap();
                let b: i32 = t[4].parse().unwrap();
                let x: i64 = t[5].parse().unwrap();
                match t[1] {
                    "decoration" => {
                        assert_eq!(w.set_decoration_seed(s, a, b), x, "{line}");
                    }
                    "large" => w.set_large_feature_seed(s, a, b),
                    "feature" => w.set_feature_seed(s, a, b),
                    "salt" => w.set_large_feature_with_salt(s, a, b, x as i32),
                    other => panic!("unknown wgr kind {other}"),
                }
                assert_eq!(w.next_long().to_string(), t[6], "{line}");
                assert_eq!(w.next_int_bound(13).to_string(), t[7], "{line}");
                assert_eq!(w.next_int_bound(16).to_string(), t[8], "{line}");
                assert_eq!(
                    (w.next_double().to_bits() as i64).to_string(),
                    t[9],
                    "{line}"
                );
            }
            other => panic!("unknown line kind {other}"),
        }
        checked += 1;
    }
    eprintln!("random oracle lines checked {checked}");
    assert!(checked > 100);
}
