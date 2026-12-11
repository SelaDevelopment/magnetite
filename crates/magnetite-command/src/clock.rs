use magnetite_data::files;
use std::sync::OnceLock;

struct Timeline {
    id: String,
    period: Option<i64>,
    markers: Vec<(String, i64, bool)>,
}

fn all() -> &'static [Timeline] {
    static T: OnceLock<Vec<Timeline>> = OnceLock::new();
    T.get_or_init(|| {
        files::list("timeline/")
            .into_iter()
            .filter_map(|path| {
                let v = files::data_json(&path)?;
                let name = path.strip_prefix("timeline/")?.strip_suffix(".json")?;
                let markers = v["time_markers"]
                    .as_object()
                    .map(|m| {
                        m.iter()
                            .filter_map(|(k, e)| match e {
                                serde_json::Value::Number(n) => {
                                    Some((k.clone(), n.as_i64()?, false))
                                }
                                _ => Some((
                                    k.clone(),
                                    e["ticks"].as_i64()?,
                                    e["show_in_commands"].as_bool().unwrap_or(false),
                                )),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Some(Timeline {
                    id: format!("minecraft:{name}"),
                    period: v["period_ticks"].as_i64(),
                    markers,
                })
            })
            .collect()
    })
}

/// Time markers shown in commands, with ticks and period.
pub fn markers() -> Vec<(String, (i64, Option<i64>))> {
    all()
        .iter()
        .flat_map(|t| {
            t.markers
                .iter()
                .filter(|m| m.2)
                .map(move |m| (m.0.clone(), (m.1, t.period)))
        })
        .collect()
}

/// Timelines with their periods.
pub fn timelines() -> Vec<(String, Option<i64>)> {
    all().iter().map(|t| (t.id.clone(), t.period)).collect()
}
