use crate::server::{MemoryReport, TpsReport};
use magnetite_text::{Color, Component};

// An iron and rust palette after the mineral, color only marks health.
const TITLE: Color = Color::Rgb(0xD0764A);
const LABEL: Color = Color::Rgb(0x9AA4AF);
const VALUE: Color = Color::Rgb(0xE2E6EA);
const MUTED: Color = Color::Rgb(0x6E7680);
const TRACK: Color = Color::Rgb(0x3E444C);
const GOOD: Color = Color::Rgb(0x7FB5A2);
const WARN: Color = Color::Rgb(0xD9A441);
const BAD: Color = Color::Rgb(0xC4553F);

fn t(s: impl Into<String>, c: Color) -> Component {
    Component::text(s).color(c)
}

fn tps_color(v: f64) -> Color {
    if v >= 19.5 {
        GOOD
    } else if v >= 15.0 {
        WARN
    } else {
        BAD
    }
}

fn mspt_color(v: f64) -> Color {
    if v <= 40.0 {
        GOOD
    } else if v <= 50.0 {
        WARN
    } else {
        BAD
    }
}

fn ping_color(ms: i32) -> Color {
    if ms <= 150 {
        GOOD
    } else if ms <= 300 {
        WARN
    } else {
        BAD
    }
}

/// The ping command output.
pub fn ping(name: &str, own: bool, ms: i32) -> Component {
    let start = if own {
        t("Your ping is ", LABEL)
    } else {
        Component::text("")
            .append(t(name, VALUE))
            .append(t("'s ping is ", LABEL))
    };
    Component::text("")
        .append(start)
        .append(t(format!("{ms} ms"), ping_color(ms)))
}

fn label(s: &str) -> Component {
    t(format!("  {s:<9}"), LABEL)
}

fn sep() -> Component {
    t("  ·  ", MUTED)
}

fn num(v: impl ToString) -> Component {
    t(v.to_string(), VALUE)
}

/// The tps command output.
pub fn format(r: &TpsReport) -> Component {
    let mut out = Component::text("");
    let mut line = |c: Component| {
        out.extra.push(c);
        out.extra.push(Component::text("\n"));
    };

    let uptime = format!("up {}h {:02}m", r.uptime / 3600, r.uptime % 3600 / 60);
    // Children inherit style, so the bold name is a sibling of the rest.
    line(
        Component::text("")
            .append(t("Magnetite", TITLE).bold(true))
            .append(t("  ▪  ", TITLE))
            .append(t(uptime, MUTED)),
    );

    let mut tps = label("TPS");
    for (i, (v, span)) in r.tps.iter().zip(["5s", "1m", "5m"]).enumerate() {
        if i > 0 {
            tps = tps.append(sep());
        }
        tps = tps
            .append(t(format!("{:.1}", v.min(20.0)), tps_color(*v)))
            .append(t(format!(" {span}"), MUTED));
    }
    line(tps);

    let [avg, min, max] = r.mspt;
    line(
        label("MSPT")
            .append(t(format!("{avg:.2}"), mspt_color(avg)))
            .append(t(" avg", MUTED))
            .append(sep())
            .append(num(format!("{min:.2}")))
            .append(t(" min", MUTED))
            .append(sep())
            .append(num(format!("{max:.2}")))
            .append(t(" max", MUTED)),
    );

    let [p50, p95, p99] = r.percentiles;
    line(
        label("Ticks")
            .append(t("p50 ", MUTED))
            .append(num(format!("{p50:.1}")))
            .append(sep())
            .append(t("p95 ", MUTED))
            .append(num(format!("{p95:.1}")))
            .append(sep())
            .append(t("p99 ", MUTED))
            .append(t(format!("{p99:.1}"), mspt_color(p99))),
    );

    let load = (avg / 50.0).clamp(0.0, 1.0);
    let filled = (load * 24.0).round() as usize;
    line(
        label("Load")
            .append(t("|".repeat(filled), mspt_color(avg)))
            .append(t("|".repeat(24 - filled), TRACK))
            .append(t(format!("  {:.0}%", load * 100.0), LABEL)),
    );

    line(
        label("Threads")
            .append(num(r.workers))
            .append(t(" workers", MUTED))
            .append(sep())
            .append(num(r.workers_busy))
            .append(t(" busy", MUTED))
            .append(sep())
            .append(num(r.tiles))
            .append(t(" tiles", MUTED)),
    );

    let names = [
        "ingest", "global", "players", "world", "entities", "commit", "main", "publish",
    ];
    let mut phases = label("Phases");
    for (i, (ms, name)) in r.phases.iter().zip(names).enumerate() {
        if i > 0 {
            phases = phases.append(t("  ", MUTED));
        }
        phases = phases
            .append(t(format!("{name} "), MUTED))
            .append(num(format!("{ms:.1}")));
    }
    line(phases);

    if !r.hot_tiles.is_empty() {
        let mut hot = label("Hottest");
        for (i, (pos, ms)) in r.hot_tiles.iter().take(3).enumerate() {
            if i > 0 {
                hot = hot.append(sep());
            }
            hot = hot
                .append(t(format!("{},{} ", pos[0], pos[1]), MUTED))
                .append(num(format!("{ms:.2} ms")));
        }
        line(hot);
    }

    let mut world = label("World")
        .append(num(r.players))
        .append(t(" players", MUTED))
        .append(sep())
        .append(num(r.entities))
        .append(t(" entities", MUTED))
        .append(sep())
        .append(num(r.chunks))
        .append(t(" chunks", MUTED));
    if r.plugins {
        world = world
            .append(sep())
            .append(num(format!("{:.2}", r.plugin_ms)))
            .append(t(" ms plugins", MUTED));
    }
    out.extra.push(world);
    out
}

// A byte count the way panels show it, in MiB below one GiB.
fn size(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    let mib = bytes as f64 / MIB;
    if mib < 1024.0 {
        format!("{mib:.0} MiB")
    } else {
        format!("{:.2} GiB", mib / 1024.0)
    }
}

fn heap_color(used: u64, max: u64) -> Color {
    let share = used as f64 / max.max(1) as f64;
    if share <= 0.7 {
        GOOD
    } else if share <= 0.9 {
        WARN
    } else {
        BAD
    }
}

/// The memory command output, the Rust line being what the process holds beyond the JVM.
pub fn memory(r: &MemoryReport) -> Component {
    let mut out = Component::text("");
    let mut line = |c: Component| {
        out.extra.push(c);
        out.extra.push(Component::text("\n"));
    };
    line(
        Component::text("")
            .append(t("Magnetite", TITLE).bold(true))
            .append(t("  ▪  ", TITLE))
            .append(t("memory", MUTED)),
    );
    let process = match (r.resident, r.peak) {
        (Some(now), Some(peak)) => label("Process")
            .append(num(size(now)))
            .append(sep())
            .append(num(size(peak)))
            .append(t(" peak", MUTED)),
        (Some(now), None) => label("Process").append(num(size(now))),
        _ => label("Process").append(t("not reported on this system", MUTED)),
    };
    line(process);
    if let Some(j) = r.java {
        line(
            label("Heap")
                .append(t(size(j.heap_used), heap_color(j.heap_used, j.heap_max)))
                .append(t(" used", MUTED))
                .append(sep())
                .append(num(size(j.heap_committed)))
                .append(t(" held", MUTED))
                .append(sep())
                .append(num(size(j.heap_max)))
                .append(t(" max", MUTED)),
        );
        line(
            label("Java")
                .append(num(size(j.non_heap)))
                .append(t(" classes and code", MUTED))
                .append(sep())
                .append(num(size(j.buffers)))
                .append(t(" buffers", MUTED)),
        );
    }
    if let Some(now) = r.resident {
        let java = r.java.map_or(0, |j| j.held());
        let mut rust = label("Rust").append(num(size(now.saturating_sub(java))));
        if r.java.is_some() {
            rust = rust.append(t(" with JVM threads and collector", MUTED));
        }
        line(rust);
    }
    out.extra.push(
        label("World")
            .append(num(r.players))
            .append(t(" players", MUTED))
            .append(sep())
            .append(num(r.entities))
            .append(t(" entities", MUTED))
            .append(sep())
            .append(num(r.chunks))
            .append(t(" chunks", MUTED)),
    );
    out
}

#[cfg(test)]
mod memory_tests {
    use super::*;
    use crate::server::JavaMemory;

    #[test]
    fn memory_splits_the_process_into_java_and_rust() {
        const MIB: u64 = 1 << 20;
        let r = MemoryReport {
            resident: Some(2048 * MIB),
            peak: Some(2100 * MIB),
            java: Some(JavaMemory {
                heap_used: 500 * MIB,
                heap_committed: 700 * MIB,
                heap_max: 2048 * MIB,
                non_heap: 130 * MIB,
                buffers: 18 * MIB,
            }),
            players: 3,
            entities: 40,
            chunks: 900,
        };
        let text = memory(&r).plain_text();
        assert!(
            text.contains("2.00 GiB") && text.contains("2.05 GiB peak"),
            "{text}"
        );
        assert!(
            text.contains("500 MiB used") && text.contains("700 MiB held"),
            "{text}"
        );
        assert!(text.contains("130 MiB classes and code") && text.contains("18 MiB buffers"));
        // 2048 less 700, 130 and 18.
        assert!(text.contains("Rust     1.17 GiB"), "{text}");
        assert!(text.contains("900 chunks"), "{text}");
        let bare = memory(&MemoryReport::default()).plain_text();
        assert!(bare.contains("not reported on this system") && !bare.contains("Heap"));
    }
}
