use magnetite_worldgen::feature::{biome_features, placed};

// Every placed feature of every biome must parse.
#[test]
fn all_biome_features_parse() {
    let mut names = std::collections::BTreeSet::new();
    for b in biome_features() {
        for step in &b.steps {
            for n in step {
                names.insert(n.clone());
            }
        }
    }
    for n in &names {
        placed(n);
    }
    assert!(!names.is_empty(), "biomes list placed features");
}
