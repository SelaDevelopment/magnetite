// The gameplay random against values the vanilla RandomSource classes printed, from the RandomDump oracle tool.

use magnetite_entity::Rng;

fn draw(r: &mut Rng, kind: &str) -> String {
    match kind {
        "long" => r.next_long().to_string(),
        "int" => r.next_int_any().to_string(),
        "double" => (r.next_double().to_bits() as i64).to_string(),
        "float" => (r.next_float().to_bits() as i32).to_string(),
        "gaussian" => (r.next_gaussian().to_bits() as i64).to_string(),
        "boolean" => i32::from(r.next_bool()).to_string(),
        k => r.next_int(k[5..].parse().unwrap()).to_string(),
    }
}

#[test]
fn rng_matches_vanilla_random_sources() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../generated/oracle/worldgen/random.txt"
    );
    let Ok(text) = std::fs::read_to_string(path) else {
        magnetite_data::skip_test("random.txt is missing, run cargo xtask fixtures");
        return;
    };
    let mut checked = 0;
    for line in text.lines() {
        let t: Vec<&str> = line.split(' ').collect();
        let legacy = match t[0] {
            "legacy_seq" => true,
            "xoro_seq" => false,
            _ => continue,
        };
        let (seed, kind): (i64, &str) = (t[1].parse().unwrap(), t[2]);
        if kind == "skip17292long" {
            continue;
        }
        let mut r = if legacy {
            Rng::new(seed as u64)
        } else {
            Rng::xoroshiro(seed)
        };
        let got: Vec<String> = (0..t[3].parse::<usize>().unwrap())
            .map(|_| draw(&mut r, kind))
            .collect();
        assert_eq!(got, t[4..].to_vec(), "{line}");
        checked += 1;
    }
    assert!(checked > 10, "checked {checked} lines");
    let mut a = Rng::new(7);
    let mut b = Rng::new(7);
    let t = a.triangle(2.0, 0.5);
    assert_eq!(t, 2.0 + 0.5 * (b.next_double() - b.next_double()));
}
