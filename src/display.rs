use crate::{
    NAME,
    dashboard::{CHARTS, Dashboard, RANGES},
    model::*,
    store::{DAY, now},
};
use chrono::{Local, TimeZone};
use ratatui::prelude::Stylize;
use ratatui::{
    Frame,
    buffer::Buffer,
    style::{Color, Style},
};

pub const HELP: &[(&str, &[(&str, &str)])] = &[
    (
        "Quick keys",
        &[
            ("1", CHARTS[0].2),
            ("2", CHARTS[1].2),
            ("3", CHARTS[2].2),
            ("4", CHARTS[3].2),
            ("5", CHARTS[4].2),
            ("6", CHARTS[5].2),
            ("Tab", "Next chart, then back to 1"),
            ("← →", "Cycle charts in overview"),
            ("O", "Inspect potential orphans"),
            ("t", "Process tree and peaks"),
        ],
    ),
    (
        "Explore",
        &[
            ("↑ ↓", "All harnesses or one harness"),
            ("Shift+↑↓", "Select a process (also j/k)"),
            ("Enter", "Inspect the selected process"),
            ("← / Esc", "Back / overview"),
            ("Tab", "Memory, CPU, processes, GPU…"),
            ("Space", "Pause or resume"),
            ("[ ]", "Previous / next window"),
            ("+ −", "Longer / shorter interval"),
            ("L", "Return to live"),
            ("q", "Quit viewer, keep collecting"),
        ],
    ),
    (
        "Time",
        &[
            (", .", "Previous / next reading"),
            ("{ }", "Jump about 10%"),
            ("Home End", "First / last reading"),
            ("p", "Open 5m at paused peak"),
            ("Live", "Over 30m is a sampled preview"),
            ("Space", "Scan retained history in batches"),
            ("Tables", "Overview values at cursor"),
            ("Blank", "Missing reading. Dot means zero"),
            ("Bars", "Simultaneous peak in each bin"),
        ],
    ),
    (
        "Memory",
        &[
            ("Foot", "macOS physical footprint"),
            ("RSS", "Resident pages, shared pages repeat"),
            ("RAM", "Installed physical memory"),
            ("Pressure", "macOS level for the whole Mac"),
            ("Comp", "RAM used by the compressor"),
            ("Swap", "Space in use on disk"),
            ("In / Out", "Swap activity per second"),
            ("~", "Partial or preview"),
            ("n/a", "No reading"),
        ],
    ),
    (
        "Coverage",
        &[
            ("All", "Excludes unattributed helpers"),
            ("Root", "May serve multiple chats"),
            ("Children", "Visible descendants"),
            ("CPU", "Agent 100% = 1 core. Host = all"),
            ("GPU", "Host only, fixed 0–100% scale"),
            ("History", "10s readings for one day"),
            ("Days 2–7", "One-minute summaries"),
            ("Days 8–30", "Five-minute summaries"),
            ("Limit", "Short jobs may go unseen"),
        ],
    ),
    (
        "Orche-Plexers",
        &[
            ("Tools", "Rex, Herdr, T3 Code and Orca"),
            ("Current", "Separate from agent totals"),
            ("Average", "Complete readings while running"),
            ("Limits", "Generic Node can hide T3 Code"),
            ("History", "Current becomes cursor value"),
        ],
    ),
    (
        "Processes",
        &[
            ("Roots", "Recognized harness processes"),
            ("Procs", "Roots plus visible descendants"),
            ("Avg", "Mean per observed sample"),
            ("Absent", "Counts as zero"),
            ("~Avg", "Preview. Pause for a full scan"),
            ("Procs/Root", "Current procs divided by roots"),
            ("Tab ×2", "Stacked count from memory"),
            ("o", "Toggle trends on memory"),
            ("*", "Present at paused cursor"),
        ],
    ),
    (
        "Potential orphans",
        &[
            ("O", "Open or close the list"),
            ("↑ ↓", "Inspect a process"),
            ("5 minutes", "Grace after observed owner loss"),
            ("Detached", "Helpers counted once in totals"),
            ("Owner", "Last observed harness or launcher"),
            ("Age", "Since first observed detached"),
            ("Caution", "Background jobs may be intentional"),
            ("Esc", "Return without stopping anything"),
        ],
    ),
    (
        "Views",
        &[
            ("↑ ↓", "Select a row"),
            ("PgUp/Dn", "Five rows in detail lists"),
            ("x", "Hide or show live task labels"),
            ("p", "Zoom to peak while paused"),
            ("a", "Combined / selected in tree"),
            ("m / c", "Sort by RSS / CPU"),
            ("e", "Expand chart or restore"),
            ("r", "Footprint / RSS"),
            ("Credits", crate::CREDITS),
        ],
    ),
];
fn fg(n: u8) -> Style {
    Style::new().fg(Color::Indexed(n))
}
fn bg(s: Style, n: u8) -> Style {
    s.bg(Color::Indexed(n))
}
fn text() -> Style {
    fg(255)
}
fn head() -> Style {
    text().bold()
}
fn dim() -> Style {
    fg(152)
}
fn accent() -> Style {
    bg(head(), 24)
}
fn color(name: &str) -> u8 {
    match name {
        "Claude" => 215,
        "Codex" => 75,
        "OpenCode" => 79,
        "Rex" => 183,
        "Herdr" => 213,
        "T3 Code" => 204,
        "Orca" => 141,
        _ => 221,
    }
}
fn pressure(name: &str) -> Style {
    fg(match name {
        "Normal" => 84,
        "Warning" => 222,
        "Critical" => 210,
        _ => 152,
    })
    .bold()
}
fn mem(n: Option<f64>) -> String {
    let Some(mut v) = n else { return "n/a".into() };
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if v < 1024. || unit == "TiB" {
            return format!("{v:.1}{unit}");
        }
        v /= 1024.
    }
    unreachable!()
}
fn pct(n: Option<f64>) -> String {
    n.map_or("n/a".into(), |v| format!("{v:.1}%"))
}
fn fmt(k: &str, n: Option<f64>) -> String {
    match k {
        "cpu" | "gpu" => pct(n),
        "count" => n.map_or("n/a".into(), |v| format!("{v:.0}")),
        "pressure" => n.map_or("n/a".into(), |v| {
            PRESSURE[(v as usize).saturating_sub(1).min(2)].into()
        }),
        _ => mem(n),
    }
}
fn title(k: &str) -> &str {
    match k {
        "foot" => "Footprint",
        "rss" => "RSS",
        "count" => "Processes",
        "cpu" => "Agent CPU",
        "gpu" => "Host GPU",
        "compress" => "Compress/s",
        "decompress" => "Decompress/s",
        "out" => "Swap out/s",
        "pressure" => "Pressure",
        _ => k,
    }
}
fn date(t: f64, pattern: &str) -> String {
    Local
        .timestamp_opt(t as i64, 0)
        .single()
        .map(|v| v.format(pattern).to_string())
        .unwrap_or_default()
}
struct Canvas<'a> {
    b: &'a mut Buffer,
    w: usize,
    h: usize,
}
fn orphan_total(rows: &[(&Row, &Orphan)], metric: &str) -> String {
    mem(rows.iter().try_fold(0., |sum, (row, _)| {
        Some(
            sum + if metric == "rss" {
                row.rss
            } else {
                row.footprint?
            } as f64,
        )
    }))
}

fn age(seconds: f64) -> String {
    let minutes = (seconds / 60.) as u64;
    match minutes {
        0..60 => format!("{minutes}m"),
        60..1440 => format!("{}h{:02}m", minutes / 60, minutes % 60),
        _ => format!("{}d{:02}h", minutes / 1440, minutes / 60 % 24),
    }
}

impl Canvas<'_> {
    fn put(&mut self, y: usize, x: usize, s: impl AsRef<str>, style: Style) {
        if x < self.w && y < self.h {
            self.b.set_stringn(x as u16, y as u16, s, self.w - x, style);
        }
    }
    fn right(&mut self, y: usize, s: &str, style: Style) {
        self.put(y, self.w.saturating_sub(s.chars().count()), s, style)
    }
    fn chart_keys(&mut self, d: &Dashboard) {
        let wide = self.w >= 76;
        let gap = if wide { 2 } else { 1 };
        let mut x = 0;
        for (i, &(_, short, full)) in CHARTS.iter().enumerate() {
            let name = if wide && (self.w < 96 || i == 0 || i >= 4) {
                full
            } else {
                short
            };
            let label = format!("{} {name}", i + 1);
            if d.view == 1 && i == d.panel {
                self.put(self.h - 2, x, &label, accent());
            } else {
                self.put(self.h - 2, x, (i + 1).to_string(), head());
                self.put(self.h - 2, x + 2, name, dim());
            }
            x += label.len() + gap;
        }
        if self.w >= 96 {
            self.right(self.h - 2, "│  o trends  t Tree  e expand", dim());
        }
    }
    fn footer(&mut self, s: &str) {
        let mut x = 0;
        for action in s.split("  ") {
            if let Some((key, detail)) = action.split_once(' ') {
                self.put(self.h - 1, x, key, head());
                x += key.chars().count() + 1;
                self.put(self.h - 1, x, detail, dim());
                x += detail.chars().count() + 2;
            }
        }
    }
    fn header(&mut self, d: &Dashboard, metric: &str) {
        let w = self.w;
        let mut title = match d.view {
            4 => " Processes".into(),
            _ => format!(" {NAME}"),
        };
        if let Some(s) = d.current() {
            let h = &s.host;
            let counts = s.groups(&[]);
            let g = counts.get(ALL);
            title += &format!("   {} procs", g.map_or(0, |v| v.count));
            if w >= 65 {
                title += &format!("   Host CPU {}", pct(h.cpu))
            }
            let alerts = s.orphans();
            if !alerts.is_empty() {
                let room = w.saturating_sub(title.len() + if w >= 57 { 21 } else { 13 });
                let full = format!(
                    "⚠ {} potential orphans · {}",
                    alerts.len(),
                    orphan_total(&alerts, metric)
                );
                let brief = format!("⚠ {} [O]", alerts.len());
                let badge = if full.chars().count() <= room {
                    full
                } else {
                    brief
                };
                if badge.chars().count() <= room {
                    self.put(0, title.len() + 2, badge, fg(221).bold());
                }
            }
            let p = h.pressure.as_deref().unwrap_or("n/a");
            self.right(
                0,
                &format!(
                    "{}● {}",
                    if w >= 57 { "Pressure " } else { "" },
                    p.to_uppercase()
                ),
                pressure(p),
            );
            let mut x = 0;
            for (key, value) in [
                ("RAM", h.ram.map(|v| v as f64)),
                ("Agents", g.and_then(|v| v.value(metric))),
                ("Comp", h.compressed.map(|v| v as f64)),
                ("Swap", h.swap.map(|v| v as f64)),
            ] {
                if key == "Comp" && w < 68 {
                    continue;
                }
                let val = mem(value);
                self.put(1, x, key, dim());
                x += key.len() + 1;
                self.put(1, x, &val, text());
                x += val.len() + if w < 68 { 2 } else { 3 }
            }
            let rates = format!(
                "Swap/s  In {}  Out {}",
                mem(h.incoming.map(|v| v as f64)),
                mem(h.out.map(|v| v as f64))
            );
            if d.view == 1 && x + rates.len() <= w {
                self.right(1, &rates, dim());
            }
        }
        self.put(0, 0, title, head());
        let mut x = 0;
        for (i, (name, _)) in RANGES.iter().enumerate() {
            if i == d.range {
                self.put(2, x, format!("[{name}]"), accent());
                x += 2
            } else {
                self.put(2, x, name, dim())
            }
            x += name.len() + if w >= 65 { 4 } else { 2 }
        }
        if d.end > 0. {
            let start = date(d.end - d.seconds(), "%b %d %H:%M");
            let end = date(d.end, "%b %d %H:%M");
            self.put(
                3,
                0,
                format!(
                    "{start} – {}",
                    if start.get(..6) == end.get(..6) {
                        &end[7..]
                    } else {
                        &end
                    }
                ),
                head(),
            );
            let (state, style) = if d.error {
                ("ERROR".into(), fg(210))
            } else if d.paused {
                let at = d
                    .current()
                    .filter(|_| w >= 63)
                    .map(|s| format!("At {}   ", date(s.ts, "%b %d %H:%M:%S")))
                    .unwrap_or_default();
                (format!("{at}PAUSED"), accent())
            } else if now() - d.end >= 15. {
                ("STALE".into(), fg(210))
            } else {
                ("LIVE".into(), fg(84))
            };
            self.right(3, &state, style.bold());
        }
    }
}

#[derive(Default, Clone)]
struct Bar {
    total: f64,
    parts: Vec<(u8, f64)>,
}
impl Bar {
    fn one(c: u8, v: f64) -> Self {
        Self {
            total: v,
            parts: vec![(c, v)],
        }
    }
    fn stack(values: &Parts) -> Self {
        let mut weights = [0.; 4];
        for (k, &v) in values {
            weights[match k.as_str() {
                "Claude" => 0,
                "Codex" => 1,
                "OpenCode" => 2,
                _ => 3,
            }] += v
        }
        Self {
            total: weights.iter().sum(),
            parts: [215, 75, 79, 221]
                .into_iter()
                .zip(weights)
                .filter(|(_, v)| *v > 0.)
                .collect(),
        }
    }
}
fn chart_key<'a>(d: &'a Dashboard, k: &str) -> &'a str {
    if d.view == 1 && d.path.is_empty() && matches!(k, "foot" | "rss" | "cpu" | "count") {
        d.selected_key().map_or(ALL, String::as_str)
    } else {
        ALL
    }
}
fn harness_name(key: &str) -> &str {
    match key {
        ALL => "All harnesses",
        "Claude" => "Claude Code",
        _ => key,
    }
}
fn bars(d: &Dashboard, k: &str, width: usize) -> Vec<Option<Bar>> {
    let mut bins: Vec<Option<Bar>> = vec![None; width];
    let start = d.end - d.seconds();
    let index = |t: f64| (((t - start) * width as f64 / d.seconds()) as usize).min(width - 1);
    let mut add = |t: f64, step: u32, b: Bar| {
        let x = index(t);
        let stop = if d.seconds() <= 1800. {
            (((t + step as f64 - start) * width as f64 / d.seconds()) as usize)
                .min(width)
                .max(x + 1)
        } else {
            x + 1
        };
        for slot in &mut bins[x..stop] {
            if slot.as_ref().is_none_or(|v| v.total < b.total) {
                *slot = Some(b.clone())
            }
        }
    };
    let scoped = (d.view == 1 && !d.path.is_empty()) || (d.view == 4 && !d.aggregate);
    if k == "gpu" || k == "pressure" {
        let host = |t, step, v: f64, add: &mut dyn FnMut(f64, u32, Bar)| {
            let c = if k == "gpu" {
                183
            } else {
                [84, 222, 210][(v as usize).min(2)]
            };
            add(t, step, Bar::one(c, if k == "gpu" { v } else { v + 1. }))
        };
        for s in &d.samples {
            let val = if k == "gpu" {
                s.gpu
            } else {
                PRESSURE
                    .iter()
                    .position(|&p| s.host.pressure.as_deref() == Some(p))
                    .map(|v| v as f64)
            };
            if let Some(v) = val {
                host(s.ts, s.step, v, &mut add)
            }
        }
        let m = &d.window.peaks.data;
        let (v, t) = if k == "gpu" {
            m.gpu
        } else {
            (m.pressure.0.map(|n| n as f64), m.pressure.1)
        };
        if let (Some(v), Some(t)) = (v, t) {
            host(t, 0, v, &mut add)
        }
    } else if scoped && matches!(k, "cpu" | "rss" | "count" | "foot") {
        if let Some(key) = d.selected_key() {
            let c = color(d.path.first().unwrap_or(key));
            for s in &d.samples {
                if let Some(g) = s.groups(&d.path).get(key)
                    && let Some(v) = g.value(k)
                {
                    add(s.ts, s.step, Bar::one(c, v))
                }
            }
            if d.paused
                && let Some(p) = d.peak()
            {
                if k == "rss"
                    && let Some(t) = p.5
                {
                    add(t, 0, Bar::one(c, p.4 as f64))
                }
                if k == "cpu"
                    && let (Some(t), Some(v)) = (p.2, p.1)
                {
                    add(t, 0, Bar::one(c, v))
                }
            }
        }
    } else {
        let key = chart_key(d, k);
        for (t, b) in d.window.bins.values() {
            let step = if d.seconds() <= 1800. {
                d.samples
                    .binary_search_by(|s| s.ts.total_cmp(t))
                    .ok()
                    .map_or(0, |i| d.samples[i].step)
            } else {
                0
            };
            if key != ALL {
                if let Some(stat) = b.metrics.get(k).and_then(|m| m.get(key)) {
                    add(*t, step, Bar::one(color(key), stat.2));
                } else if k == "count"
                    && b.metrics.get(k).is_some_and(|m| m.contains_key(ALL))
                    && key != UNKNOWN
                {
                    add(*t, step, Bar::one(color(key), 0.));
                }
            } else if let Some((ts, values)) = b.stacks.get(k) {
                add(*ts, step, Bar::stack(values))
            } else if let Some(stat) = b.metrics.get(k).and_then(|m| m.get(ALL)) {
                add(*t, step, Bar::one(183, stat.2))
            }
        }
    }
    bins
}
const GOLD: u8 = 221;

// Each Braille cell has two columns of four dots. Join each reading to
// its neighbors halfway across the gap, leaving unsampled columns empty.
fn trend(values: &[Option<Bar>], rows: usize, scale: f64, value: impl Fn(&Bar) -> f64) -> Vec<u8> {
    let mut dots = vec![0; values.len() * rows];
    let mut previous = None;
    for (x, bar) in values.iter().enumerate() {
        let Some(b) = bar else {
            previous = None;
            continue;
        };
        let y = ((1. - value(b) / scale) * (rows * 4 - 1) as f64).round() as usize;
        let mut mark = |column: usize, side: usize, row: usize| {
            dots[column * rows + row / 4] |= [[1, 2, 4, 64], [8, 16, 32, 128]][side][row % 4];
        };
        mark(x, 0, y);
        mark(x, 1, y);
        if let Some(last) = previous {
            let mid = (last + y) / 2;
            for r in usize::min(last, mid)..=last.max(mid) {
                mark(x - 1, 1, r);
            }
            for r in y.min(mid)..=y.max(mid) {
                mark(x, 0, r);
            }
        }
        previous = Some(y);
    }
    dots
}

impl Canvas<'_> {
    fn process_line(&mut self, y: usize, rows: usize, counts: &[Option<Bar>], peak: usize) {
        let unit = if peak > 100 {
            25
        } else if peak > 20 {
            10
        } else if peak > 5 {
            5
        } else {
            1
        };
        let scale = peak.max(1).div_ceil(unit) * unit;
        self.right(y, &scale.to_string(), fg(GOLD));
        if rows >= 2 {
            self.right(y + rows - 1, "0", fg(GOLD))
        }
        if rows >= 5 && scale.is_multiple_of(2) {
            self.right(y + rows / 2, &(scale / 2).to_string(), fg(GOLD))
        }
        self.trace(
            y,
            rows,
            GOLD,
            trend(counts, rows, scale as f64, |b| b.total),
        );
    }
    fn trace(&mut self, y: usize, rows: usize, color: u8, dots: Vec<u8>) {
        for (i, bits) in dots.into_iter().enumerate() {
            if bits != 0 {
                let cell = &mut self.b[((12 + i / rows) as u16, (y + i % rows) as u16)];
                // A terminal cell has one foreground color. Keep both traces' dots at crossings.
                let prior = match cell.symbol().chars().next() {
                    Some(c @ '\u{2800}'..='\u{28ff}') => c as u32,
                    _ => 0x2800,
                };
                cell.set_char(char::from_u32(prior | bits as u32).unwrap())
                    .set_style(fg(color).bold());
            }
        }
    }
    fn trend_heading(&mut self, d: &Dashboard, y: usize, k: &str, peak: Option<f64>, style: Style) {
        let key = chart_key(d, k);
        let current = d
            .current()
            .and_then(|s| s.groups(&[]).remove(key).unwrap_or_default().value(k));
        let avg = d.window.stats.mean(k, key);
        let mean = match (k, avg) {
            ("count", Some(n)) => format!("{n:.1}"),
            _ => fmt(k, avg),
        };
        let when = if d.paused { "at" } else { "now" };
        let mut label = title(k).to_owned();
        if self.w >= 60 {
            label += &format!(" · {}", harness_name(key));
        }
        if matches!(k, "foot" | "rss") && !d.preview().is_empty() {
            label += &format!(" · {}", d.preview());
        }
        let space = self.w.saturating_sub(label.chars().count() + 1);
        let now = format!("{when} {}", fmt(k, current));
        let high = format!("peak {}", fmt(k, peak));
        self.put(y, 0, label, style);
        for summary in [
            format!("{now}   avg {mean}   {high}"),
            format!("{now}  {high}"),
            high,
        ] {
            if summary.len() <= space {
                self.right(y, &summary, style);
                break;
            }
        }
    }
    fn trend_chart(&mut self, d: &Dashboard, y: usize, rows: usize, k: &str) {
        let values = bars(d, k, self.w - 12);
        let peak = values.iter().flatten().map(|b| b.total).reduce(f64::max);
        let top = peak.unwrap_or(0.).ceil() as usize;
        let (unit, color, suffix) = if k == "cpu" {
            (if top > 100 { 50 } else { 10 }, 84, "%")
        } else {
            (10, GOLD, "")
        };
        let scale = top.div_ceil(unit).max(1) * unit;
        self.trend_heading(d, y, k, peak, fg(color).bold());
        for j in 0..rows {
            self.put(y + 1 + j, 11, "│", dim());
        }
        self.put(
            y + 1,
            0,
            format!("{:>10}", format!("{scale}{suffix}")),
            dim(),
        );
        if rows >= 2 {
            self.put(y + rows, 0, format!("{:>10}", format!("0{suffix}")), dim());
        }
        if rows >= 4 {
            self.put(
                y + 1 + rows / 2,
                0,
                format!("{:>10}", format!("{}{suffix}", scale / 2)),
                dim(),
            );
            self.put(y + 1 + rows / 2, 12, "╌".repeat(self.w - 12), fg(240));
        }
        self.trace(
            y + 1,
            rows,
            color,
            trend(&values, rows, scale as f64, |b| b.total),
        );
    }
    fn graph(&mut self, d: &Dashboard, y: usize, height: usize, k: &str, ticks: bool) {
        let memory = d.view == 1 && d.path.is_empty() && matches!(k, "foot" | "rss");
        let overview = memory && !d.hide_counts;
        let stacked = overview && height >= 9;
        let overlay = overview && !stacked;
        let compact = height == 1 && d.view == 4;
        let n = self.w
            - 12
            - if overlay {
                6
            } else if compact {
                15
            } else {
                0
            };
        let bins = bars(d, k, n);
        let max = bins.iter().flatten().map(|b| b.total).reduce(f64::max);
        let limit = match k {
            "gpu" => 100.,
            "pressure" => 3.,
            _ => max.filter(|&v| v > 0.).unwrap_or(1.),
        };
        if compact {
            self.put(y, 0, title(k), head());
            self.right(y, &format!("max {}", fmt(k, max)), dim());
            for (i, b) in bins.iter().enumerate() {
                let Some(b) = b else { continue };
                let size = (b.total / limit * 8.).ceil().min(8.) as usize;
                let tint = if k == "pressure" { b.parts[0].0 } else { 75 };
                self.put(
                    y,
                    12 + i,
                    ["·", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"][size],
                    fg(tint),
                );
            }
            return;
        }
        let mut label = title(k).to_owned();
        if d.view == 1
            && d.path.is_empty()
            && matches!(k, "foot" | "rss" | "cpu" | "count")
            && self.w >= 60
            && !stacked
        {
            label += &format!(" · {}", harness_name(chart_key(d, k)));
        }
        if d.view == 1 && !d.path.is_empty() && matches!(k, "foot" | "rss" | "cpu" | "count") {
            if let Some(p) = d.peak() {
                label += &format!(" · {}", p.0)
            }
        } else if k == "count"
            && self.w >= 64
            && let Some(avg) = d.window.stats.mean(k, chart_key(d, k))
        {
            label += &format!(" · avg {avg:.1}")
        }
        if !d.preview().is_empty() {
            let available = (self.w - 17).saturating_sub(d.preview().len() + 3);
            label = format!(
                "{} · {}",
                label.chars().take(available).collect::<String>(),
                d.preview()
            )
        }
        self.put(
            y,
            0,
            label.chars().take(self.w - 17).collect::<String>(),
            head(),
        );
        let counts = overlay.then(|| bars(d, "count", n));
        let peak = counts
            .as_ref()
            .and_then(|v| v.iter().flatten().map(|b| b.total as usize).max());
        let memory_max = format!("max {}", fmt(k, max));
        if stacked {
            self.trend_heading(d, y, k, max, head());
        } else if overlay {
            let p = peak.map_or("n/a".into(), |n| n.to_string());
            let legend = if self.w >= 72
                && let Some(mean) = d.window.stats.mean("count", chart_key(d, "count"))
            {
                format!("⠶ Procs  avg {mean:.1}  peak {p}")
            } else {
                format!("⠶ Procs peak {p}")
            };
            let pos = self.w - legend.chars().count();
            self.right(y, &legend, fg(GOLD).bold());
            let space = pos.saturating_sub(label.chars().count() + 1);
            if space > memory_max.len() {
                self.put(y, label.chars().count() + 1, &memory_max, dim());
            } else if space > fmt(k, max).len() {
                self.put(y, label.chars().count() + 1, fmt(k, max), dim());
            }
        } else {
            self.right(y, &memory_max, dim());
        }
        let gap = usize::from(height >= 16);
        let line_rows = ((height.saturating_sub(4 + 2 * gap)) / 3).clamp(1, 6);
        let extra = if stacked {
            2 * (1 + line_rows + gap)
        } else {
            0
        };
        let rows = height.saturating_sub(1 + ticks as usize + extra);
        if rows == 0 {
            return;
        }
        let div = if rows >= 8 {
            4
        } else if rows >= 4 {
            2
        } else {
            1
        };
        for j in 0..rows {
            self.put(y + 1 + j, 11, "│", dim())
        }
        for i in 0..div {
            let row = y + 1 + (rows * i + div / 2) / div;
            let v = limit * (div - i) as f64 / div as f64;
            if k != "pressure" || i == 0 {
                let val = fmt(
                    k,
                    if k == "pressure" {
                        max
                    } else if max.is_some() || k == "gpu" {
                        Some(v)
                    } else {
                        None
                    },
                );
                self.put(row, 0, format!("{val:>10}"), dim());
            }
            if i > 0 {
                self.put(row, 12, "╌".repeat(n), fg(240))
            }
        }
        if memory {
            let key = chart_key(d, k);
            self.trace(
                y + 1,
                rows,
                if key == ALL { 255 } else { color(key) },
                trend(&bins, rows, limit, |b| b.total),
            );
        } else {
            for (i, bar) in bins.iter().enumerate() {
                let Some(b) = bar else { continue };
                let x = 12 + i;
                if b.total == 0. {
                    self.put(y + rows, x, "·", dim());
                    continue;
                }
                let mut next = 0;
                let mut filled = 0.;
                for (j, &(c, amt)) in b.parts.iter().enumerate() {
                    filled += amt * rows as f64 / limit;
                    let above = b.parts.get(j + 1);
                    let boundary = above
                        .filter(|(_, v)| filled + v * rows as f64 / limit >= filled.floor() + 1.);
                    let top = if above.is_some() && boundary.is_none() {
                        filled.round()
                    } else {
                        filled
                    };
                    while next < rows {
                        let size = ((top - next as f64) * 8.).round().clamp(0., 8.) as usize;
                        if size == 0 {
                            break;
                        }
                        let mut style = fg(c);
                        if size < 8
                            && let Some(&(upper, _)) = boundary
                        {
                            style = bg(style, upper)
                        }
                        self.put(
                            y + rows - next,
                            x,
                            ["", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"][size],
                            style,
                        );
                        next += 1
                    }
                }
            }
        }
        if let (Some(counts), Some(peak)) = (counts, peak) {
            self.process_line(y + 1, rows, &counts, peak);
        }
        if stacked {
            let procs = y + 1 + rows + gap;
            self.trend_chart(d, procs, line_rows, "count");
            self.trend_chart(d, procs + 1 + line_rows + gap, line_rows, "cpu");
        }
        if ticks {
            let m = if n >= 73 && d.seconds() <= 3600. {
                7
            } else {
                (n / 14 + 1).clamp(3, 5)
            };
            for i in 0..m {
                let x = 12 + (n - 1) * i / (m - 1);
                let ts = d.end - d.seconds() * (m - i - 1) as f64 / (m - 1) as f64;
                let s = date(ts, if d.seconds() > DAY { "%m/%d" } else { "%H:%M" });
                let (x, s) = if i + 1 == m {
                    (12 + n - 6, format!("{s}┘"))
                } else {
                    (x, format!("{}{s}", if i == 0 { "└" } else { "┬" }))
                };
                self.put(y + height - 1, x, s, dim());
            }
            if d.paused
                && let Some(s) = d.current()
            {
                let x =
                    (((s.ts - d.end + d.seconds()) * n as f64 / d.seconds()) as usize).min(n - 1);
                self.put(y + height - 1, 12 + x, "▲", head())
            }
        }
    }
}
// Keep ten rows on a 24-line screen and give extra height to long lists.
fn list_rows(height: usize) -> usize {
    height.saturating_sub(13).max(10)
}

fn offset(selected: usize, n: usize, cap: usize) -> usize {
    (selected + 1)
        .saturating_sub(cap)
        .min(n.saturating_sub(cap))
}
fn label(d: &Dashboard, key: &str) -> String {
    d.level()
        .and_then(|l| l.get(key))
        .map(|p| p.0.clone())
        .unwrap_or_else(|| key.into())
}
// Group siblings before walking the tree so refreshes keep a stable PID order.
fn tree<'a>(s: &'a Sample, family: &str) -> Vec<(&'a Row, String)> {
    use std::collections::BTreeMap;
    let mut children = BTreeMap::<&str, Vec<&Row>>::new();
    let mut rows: Vec<_> = s
        .rows
        .iter()
        .filter(|r| r.family == family || (family == ALL && r.family != UNKNOWN))
        .collect();
    rows.sort_unstable_by_key(|r| r.pid);
    for &row in &rows {
        if row.id != row.root {
            let parent = if row.parent.is_empty() {
                &row.root
            } else {
                &row.parent
            };
            children.entry(parent).or_default().push(row);
        }
    }
    let mut stack: Vec<_> = rows
        .iter()
        .rev()
        .filter(|r| r.id == r.root)
        .map(|&r| (r, String::new(), true))
        .collect();
    let mut result = Vec::with_capacity(rows.len());
    let mut seen = std::collections::BTreeSet::new();
    while let Some((row, prefix, last)) = stack.pop() {
        if !seen.insert(&row.id) {
            continue;
        }
        let root = row.id == row.root;
        let branch = if root {
            String::new()
        } else {
            format!("{prefix}{}", if last { "└─ " } else { "├─ " })
        };
        result.push((row, branch));
        if let Some(group) = children.remove(row.id.as_str()) {
            let indent = if root {
                String::new()
            } else if prefix.chars().count() >= 12 {
                "… ".into()
            } else {
                prefix + if last { "   " } else { "│  " }
            };
            for (i, child) in group.into_iter().rev().enumerate() {
                stack.push((child, indent.clone(), i == 0))
            }
        }
    }
    // Old or incomplete samples can lack the parent row.
    result.extend(
        rows.into_iter()
            .filter(|r| !seen.contains(&r.id))
            .map(|r| (r, "· ".into())),
    );
    result
}
fn process_label(d: &Dashboard, key: &str, name: &str, width: usize) -> String {
    if d.context.enabled
        && !d.paused
        && let Some(detail) = d.context.labels.get(key)
    {
        let space = width.saturating_sub(name.chars().count() + 3);
        if space >= 4 {
            if detail.chars().count() > space {
                return format!("{name} [{:.limit$}…]", detail, limit = space - 1);
            }
            return format!("{name} [{detail}]");
        }
    }
    name.to_owned()
}

impl Canvas<'_> {
    fn home(&mut self, d: &Dashboard, s: &Sample, metric: &str, rows: &[(&Row, String)]) {
        let (w, h) = (self.w, self.h);
        let chart = if d.panel == 0 {
            metric
        } else {
            CHARTS[d.panel].0
        };
        if d.expanded {
            self.graph(d, 4, h - 5, chart, true);
            return;
        }
        let top = d.path.is_empty();
        let room = h - 11;
        let apps = if top {
            d.apps.len().clamp(1, 4).min(room / 2)
        } else {
            0
        };
        let room = if top { room - apps } else { h - 9 };
        let cap = if top {
            d.keys.len().clamp(1, list_rows(h))
        } else {
            list_rows(h)
        }
        .min(room);
        let alerts = s.orphans();
        let spacer = usize::from(h >= 32 || !alerts.is_empty());
        let tree_height = if d.tree_rows > 0 {
            d.tree_rows + 1 + spacer
        } else {
            0
        };
        let wy = if top {
            h - 2 - apps - tree_height
        } else {
            h - 1
        };
        let mut hy = wy - 1 - cap;
        let gap =
            usize::from(h >= 20 && hy >= 12 && !(top && d.panel == 0 && !d.hide_counts && hy < 17));
        if top {
            hy -= gap
        }
        self.graph(d, 4, hy - 4 - gap, chart, true);
        let groups = s.groups(&d.path);
        let start = offset(d.selected, d.keys.len(), cap);
        if !top {
            self.put(
                hy,
                0,
                format!(
                    "{:<a$.a$}{:>12}{:>10}",
                    d.labels.join(" / "),
                    title(metric),
                    "CPU",
                    a = w - 22
                ),
                head(),
            );
            for (i, k) in d.keys.iter().enumerate().skip(start).take(cap) {
                let active = i == d.selected;
                let g = groups.get(k);
                let name = format!(
                    "{} {}",
                    if active { "▸" } else { " " },
                    process_label(d, k, &label(d, k), w - 24)
                );
                let val = mem(g.and_then(|g| g.value(metric)));
                let cpu = pct(g.and_then(|v| v.value("cpu")));
                self.put(
                    hy + 1 + i - start,
                    0,
                    format!("{name:<a$.a$}{val:>12}{cpu:>10}", a = w - 22),
                    if active { bg(head(), 238) } else { text() },
                );
            }
            if d.keys.is_empty() {
                self.put(hy + 1, 0, "No processes here. ← back", dim())
            }
            return;
        }
        let counts = w >= 68 || chart == "count";
        let usage = w >= 68 || chart != "count";
        let a = w - 14 - 19 * counts as usize - 22 * usage as usize;
        let name = if d.keys.len() > cap {
            format!("HARNESSES {}", d.keys.len().saturating_sub(1))
        } else {
            "HARNESSES".into()
        };
        let preview = !d.preview().is_empty();
        let mut header = format!("{name:<a$.a$}{:>7}{:>7}", "Roots", "Procs");
        if counts {
            header += &format!(
                "{:>8}{:>11}",
                if preview { "~Avg" } else { "Avg" },
                "Procs/Root"
            )
        }
        if usage {
            header += &format!("{:>12}{:>10}", title(metric), "CPU")
        }
        self.put(hy, 0, header, head());
        if d.keys.is_empty() {
            self.put(hy + 1, 0, "No harnesses at this time", dim())
        }
        for (i, key) in d
            .keys
            .iter()
            .skip(start)
            .take(cap)
            .map(String::as_str)
            .enumerate()
        {
            let is_total = key == ALL;
            let y = hy + 1 + i;
            let active = d.selected == i + start;
            let g = groups.get(key);
            let count = g.map_or(0, |v| v.count);
            let roots = g.map_or(0, |v| v.roots);
            let mut values = if key == UNKNOWN {
                format!("{:>7}{:>7}", "—", "—")
            } else {
                format!("{roots:>7}{count:>7}")
            };
            if counts && key != UNKNOWN {
                let avg = d
                    .window
                    .stats
                    .mean("count", key)
                    .map_or("—".into(), |v| format!("{v:.1}"));
                let ratio = if roots > 0 {
                    format!("{:.1}", count as f64 / roots as f64)
                } else {
                    "—".into()
                };
                values += &format!("{avg:>8}{ratio:>11}")
            }
            if usage && key != UNKNOWN {
                values += &format!(
                    "{:>12}{:>10}",
                    mem(g.and_then(|v| v.value(metric))),
                    pct(g.and_then(|v| v.value("cpu")))
                )
            }
            let style = if active {
                bg(text(), 238)
            } else if is_total {
                head()
            } else {
                text()
            };
            self.put(y, 0, format!("{:a$}{values}", ""), style);
            let name = match key {
                ALL if a >= 15 => "All harnesses",
                "Claude" if a >= 13 => "Claude Code",
                k => k,
            };
            if active {
                self.put(y, 0, "▸", bg(head(), 238))
            }
            let tint = if is_total {
                head()
            } else {
                fg(color(key)).bold()
            };
            self.put(
                y,
                2,
                name.chars().take(a - 2).collect::<String>(),
                if active { bg(tint, 238) } else { tint },
            );
        }
        let prefix = if d.overflow {
            format!(" ORCHE-PLEXERS {}", d.apps.len())
        } else {
            " ORCHE-PLEXERS".into()
        };
        self.put(
            wy,
            0,
            format!(
                "{prefix:<b$}{:>11}{:>11}",
                if d.paused { "Cursor" } else { "Current" },
                if preview { "~Average" } else { "Average" },
                b = w - 22
            ),
            bg(fg(189).bold(), 53),
        );
        if d.apps.is_empty() {
            self.put(wy + 1, 1, "No workspace readings in this window", dim())
        }
        let begin = offset(d.selected.saturating_sub(d.keys.len()), d.apps.len(), apps);
        for (i, key) in d.apps.iter().enumerate().skip(begin).take(apps) {
            let y = wy + 1 + i - begin;
            let prefix = if d.selected == d.keys.len() + i {
                "› "
            } else {
                "  "
            };
            self.put(y, 0, format!("{prefix}{key}"), fg(color(key)));
            self.right(
                y,
                &format!(
                    "{:>11}{:>11}",
                    mem(s.workspaces.get(key).and_then(App::value)),
                    mem(d.window.stats.mean("work", key))
                ),
                text(),
            )
        }
        if !alerts.is_empty() && d.tree_rows > 0 {
            let info = format!(
                "{}   {}   [O] inspect",
                alerts.len(),
                orphan_total(&alerts, metric)
            );
            let left = w - info.len();
            let text = if left >= 21 {
                " ⚠ POTENTIAL ORPHANS"
            } else {
                " ⚠ Orphans?"
            };
            self.put(
                wy + 1 + apps,
                0,
                format!("{text:<left$}{info}"),
                bg(fg(221).bold(), 58),
            );
        }
        if d.tree_rows > 0
            && let Some(family) = d.selected_key()
        {
            self.inline_tree(
                d,
                rows,
                metric,
                harness_name(family),
                wy + 1 + apps + spacer,
            );
        }
    }
    fn inline_tree(
        &mut self,
        d: &Dashboard,
        rows: &[(&Row, String)],
        metric: &str,
        family: &str,
        y: usize,
    ) {
        let first = d.tree_offset;
        let end = (first + d.tree_rows).min(rows.len());
        let width = self.w - 30;
        let range = if rows.is_empty() {
            "0 processes".into()
        } else {
            format!("{}–{} of {}", first + 1, end, rows.len())
        };
        let heading = if self.w >= 68 {
            format!(" PROCESSES / {family}")
        } else {
            " PROCS".into()
        };
        let left = width.saturating_sub(range.chars().count());
        self.put(
            y,
            0,
            format!(
                "{heading:<left$.left$}{range}{:>8}{:>12}{:>10}",
                "PID",
                title(metric),
                "CPU"
            ),
            bg(head(), 24),
        );
        for (i, (row, branch)) in rows[first..end].iter().enumerate() {
            let root = row.root == row.id;
            let active = i + first == d.tree_index;
            let name = format!("{} {branch}{}", if active { "▸" } else { " " }, row.name);
            let name = process_label(d, &row.id, &name, width);
            let value = if metric == "rss" {
                Some(row.rss)
            } else {
                row.footprint
            };
            let style = if active { bg(head(), 238) } else { text() };
            self.put(
                y + i + 1,
                0,
                format!(
                    "{name:<width$.width$}{:>8}{:>12}{:>10}",
                    row.pid,
                    mem(value.map(|n| n as f64)),
                    pct(row.cpu)
                ),
                style,
            );
            if root && !active {
                self.put(
                    y + i + 1,
                    0,
                    format!("{name:.width$}"),
                    fg(color(&row.family)).bold(),
                );
            }
        }
    }
    fn orphans(&mut self, d: &Dashboard, selected: &str, metric: &str) {
        let amber = fg(221).bold();
        self.put(0, 0, " ⚠ POTENTIAL ORPHANS", amber);
        self.footer("↑↓ select  PgUp/Dn move  Esc return  ? help");
        let Some(s) = d.current() else {
            self.put(3, 1, "No reading available", dim());
            return;
        };
        let status = if d.paused {
            "PAUSED"
        } else if now() - s.ts >= 15. {
            "STALE"
        } else {
            "LIVE"
        };
        self.right(0, status, dim());
        self.put(
            1,
            1,
            format!("{} · 5 min grace", date(s.ts, "%b %d %H:%M:%S")),
            dim(),
        );
        let alerts = s.orphans();
        if !s.orphan_tracking {
            self.put(3, 1, "No ownership data for this reading.", head());
            self.put(5, 1, "Tracking requires the updated collector.", dim());
            return;
        }
        if alerts.is_empty() {
            self.put(3, 1, "No potential orphans at this reading.", head());
            self.put(5, 1, "Only previously observed owners qualify.", dim());
            return;
        }
        let w = self.w;
        let wide = w >= 76;
        let left = if wide { w - 57 } else { w - 31 };
        let total = orphan_total(&alerts, metric);
        self.put(
            2,
            1,
            format!(
                "{} flagged · {total} {} included",
                alerts.len(),
                title(metric)
            ),
            amber,
        );
        let owner = if wide {
            format!("{:<18}{:>8}", "Former owner", "PID")
        } else {
            String::new()
        };
        self.put(
            4,
            0,
            format!(
                "{:<left$}{owner}{:>9}{:>12}{:>10}",
                "  Process",
                "Age",
                title(metric),
                "CPU"
            ),
            head(),
        );
        let index = alerts
            .iter()
            .position(|(r, _)| r.id == selected)
            .unwrap_or(0);
        let cap = self.h - 10;
        let start = offset(index, alerts.len(), cap);
        for (i, (row, alert)) in alerts.iter().enumerate().skip(start).take(cap) {
            let active = index == i;
            let name = format!("{} {}", if active { "▸" } else { " " }, row.name);
            let owner = if wide {
                format!("{:<18.17}{:>8}", alert.owner, row.pid)
            } else {
                String::new()
            };
            let value = if metric == "rss" {
                Some(row.rss)
            } else {
                row.footprint
            };
            self.put(
                5 + i - start,
                0,
                format!(
                    "{name:<left$.left$}{owner}{:>9}{:>12}{:>10}",
                    age(s.ts - alert.since),
                    mem(value.map(|b| b as f64)),
                    pct(row.cpu)
                ),
                if active { bg(head(), 238) } else { text() },
            );
        }
        let (row, alert) = alerts[index];
        let y = (6 + alerts.len()).min(self.h - 5);
        self.put(y, 1, format!("{} · PID {}", row.name, row.pid), amber);
        self.put(
            y + 1,
            1,
            format!("Former owner  {} · PID {}", alert.owner, alert.owner_pid),
            text(),
        );
        self.put(
            y + 2,
            1,
            format!(
                "First seen detached  {}",
                date(alert.since, "%b %d %H:%M:%S")
            ),
            text(),
        );
        self.put(y + 3, 1, "May be an intentional background job.", dim());
    }
    fn processes(&mut self, d: &Dashboard, s: &Sample) {
        let groups = s.groups(&d.path);
        let w = self.w;
        let h = self.h;
        let name = if d.aggregate {
            "All harnesses".into()
        } else {
            d.selected_key()
                .map_or("No selection".into(), |k| label(d, k))
        };
        let total = s.groups(&[]);
        let g = total.get(ALL);
        let status = if s.summary.is_some() {
            format!("{}s summary", s.step)
        } else if d.paused {
            date(s.ts, "%H:%M:%S")
        } else {
            format!("{:.0}s ago", (now() - s.ts).max(0.))
        };
        self.put(
            4,
            0,
            format!(
                "Total {}  {}   {status}",
                mem(g.map(|g| g.rss as f64)),
                pct(g.and_then(|g| g.value("cpu")))
            ),
            text(),
        );
        self.put(5, 0, format!("{name}   {}", d.preview()), head());
        if w >= 73 {
            self.right(
                5,
                &format!(
                    "Swap/s   In {}   Out {}",
                    mem(s.host.incoming.map(|v| v as f64)),
                    mem(s.host.out.map(|v| v as f64))
                ),
                dim(),
            );
        }
        let mut y = 6;
        let n = if h >= 17 { 4 } else { 3 };
        let available = (h - 8).saturating_sub(list_rows(h)).clamp(n, 16);
        for (i, k) in ["cpu", "rss", "gpu", "pressure"].iter().take(n).enumerate() {
            let size = available / n + usize::from(i < available % n);
            self.graph(d, y, size, k, false);
            y += size
        }
        let scope = if d.path.is_empty() {
            "Harnesses".into()
        } else {
            d.labels.join(" / ")
        };
        let a = w - 23;
        self.put(
            y,
            0,
            format!(
                "{scope:<a$.a$}{:>12}{:>11}",
                if d.paused { "Peak RSS" } else { "RSS" },
                if d.paused { "Peak CPU" } else { "CPU" }
            ),
            head(),
        );
        let cap = h - y - 2;
        let start = offset(d.selected, d.keys.len(), cap);
        for (i, key) in d.keys.iter().enumerate().skip(start).take(cap) {
            let Some(p) = d.level().and_then(|v| v.get(key)) else {
                continue;
            };
            let g = groups.get(key);
            let (rss, cpu, partial) = if d.paused {
                (Some(p.4 as f64), p.1, p.3)
            } else {
                (
                    g.map(|g| g.rss as f64),
                    g.and_then(|g| g.cpu),
                    g.is_some_and(|g| g.partial),
                )
            };
            let v = format!(
                "{}{}",
                if partial && cpu.is_some() { "~" } else { "" },
                pct(cpu)
            );
            let active = i == d.selected;
            let name = format!(
                "{}{} {}",
                if active { "▸" } else { " " },
                if d.paused && g.is_some() { "*" } else { " " },
                process_label(d, key, &p.0, a - 3)
            );
            self.put(
                y + 1 + i - start,
                0,
                format!("{name:<a$.a$}{:>12}{v:>11}", mem(rss)),
                if active { bg(head(), 238) } else { text() },
            );
        }
    }
}
pub fn render(f: &mut Frame, d: &mut Dashboard) {
    let area = f.area();
    let (mut w, h) = (area.width as usize, area.height as usize);
    if d.view == 1 && !d.expanded {
        w = w.min(112);
    }
    let mut c = Canvas {
        w,
        h,
        b: f.buffer_mut(),
    };
    if w < 48 || h < 14 {
        c.put(0, 0, "Resize to 48x14. q quits.", head());
        return;
    }
    if let Some(page) = d.help {
        let (title, items) = HELP[page];
        c.put(
            0,
            0,
            format!(" {NAME}   Help   {}/{}   {title} ", page + 1, HELP.len()),
            accent(),
        );
        for (i, (key, description)) in items.iter().enumerate() {
            let y = 2 + i * if h >= 22 { 2 } else { 1 };
            c.put(y, 1, key, head());
            c.put(y, 12, description, text())
        }
        c.footer("←→ pages  Esc close  q quit");
        return;
    }
    let metric = if d.rss
        || !d
            .window
            .stats
            .metrics
            .get("foot")
            .is_some_and(|v| v.contains_key(ALL))
    {
        "rss"
    } else {
        "foot"
    };
    if let Some(id) = &d.orphan_selection {
        c.orphans(d, id, metric);
        return;
    }
    c.header(d, metric);
    c.chart_keys(d);
    c.h -= 1;
    d.overflow = d.view == 1 && d.path.is_empty() && d.apps.len() > ((c.h - 11) / 2).min(4);
    if !d.overflow && d.selected >= d.keys.len() {
        d.selected = d.keys.len().saturating_sub(1)
    }
    d.tree_rows = 0;
    let mut rows = Vec::new();
    if d.view == 1 && d.path.is_empty() && !d.expanded {
        let apps = d.apps.len().clamp(1, 4).min((c.h - 11) / 2);
        let harnesses = d.keys.len().clamp(1, list_rows(c.h)).min(c.h - 11 - apps);
        let free = c.h - 7 - apps - harnesses;
        // Reserve chart and spacing from terminal height alone. Short trees leave blank rows.
        let chart = match free {
            13.. if d.panel == 0 && !d.hide_counts => (free * 2 / 3).clamp(9, 28),
            0..=4 => free,
            5..=10 => free - 1 - (free - 3) / 2,
            11..=17 => 7,
            _ => (c.h / 5 + 5).min(16),
        };
        let alert = d
            .current()
            .is_some_and(|s| s.rows.iter().any(|r| r.orphan.is_some()));
        d.tree_rows = free.saturating_sub(chart + 1 + usize::from(c.h >= 32 || alert));
        if d.tree_rows > 0
            && let (Some(s), Some(family)) = (d.samples.get(d.cursor), d.keys.get(d.selected))
        {
            rows = tree(s, family);
            let n = rows.len();
            if let Some(id) = &d.tree_id
                && let Some(index) = rows.iter().position(|(r, _)| &r.id == id)
            {
                d.tree_index = index;
            }
            d.tree_index = d.tree_index.min(n.saturating_sub(1));
            d.tree_id = rows.get(d.tree_index).map(|(r, _)| r.id.clone());
            d.tree_offset = d
                .tree_offset
                .min(n.saturating_sub(d.tree_rows))
                .min(d.tree_index)
                .max((d.tree_index + 1).saturating_sub(d.tree_rows));
        }
    }
    let Some(s) = d.current() else {
        let msg = if d.error {
            "Read error. Retrying…".into()
        } else if d.paused {
            "Empty window. ] next   L live".into()
        } else {
            format!("Waiting. Run {NAME} collect")
        };
        c.put(5, 0, msg, head());
        c.h += 1;
        c.footer("Tab chart  ? help  q quit");
        return;
    };
    match d.view {
        4 => c.processes(d, s),
        _ => c.home(d, s, metric, &rows),
    }
    c.h += 1;
    c.footer(if d.expanded {
        "Tab next chart  e restore  ? help  q quit"
    } else if !d.path.is_empty() && !d.paused {
        if w >= 80 {
            if d.context.enabled {
                "↑↓ select  → inspect  ← back  x hide context  Tab chart  PgUp/Dn scroll  ? help"
            } else {
                "↑↓ select  → inspect  ← back  x show context  Tab chart  PgUp/Dn scroll  ? help"
            }
        } else if d.context.enabled {
            "↑↓ select  ← back  x hide  Tab chart  ? help"
        } else {
            "↑↓ select  ← back  x context  Tab chart  ? help"
        }
    } else if d.view == 4 {
        if w >= 74 {
            "↑↓ select  → inspect  ← back  m/c sort  a scope  p peak  Tab chart  ? help"
        } else {
            "↑↓ select  → inspect  ← back  Tab chart  ? help"
        }
    } else if d.path.is_empty() {
        if d.tree_rows==0 {
            "↑↓ harness  ←→/Tab chart  Enter inspect  ? help"
        } else if w>=102 {
            if d.paused {
                "↑↓ harness  Shift+↑↓ process  ←→/Tab chart  Enter inspect  PgUp/Dn page  L live  +/- range  ? help"
            } else if d.context.enabled {
                "↑↓ harness  Shift+↑↓ process  ←→/Tab chart  Enter inspect  PgUp/Dn page  x hide labels  ? help"
            } else {
                "↑↓ harness  Shift+↑↓ process  ←→/Tab chart  Enter inspect  PgUp/Dn page  x context  +/- range  ? help"
            }
        } else if w>=76 {
            if d.context.enabled {
                "↑↓ harness  Shift+↑↓ process  ←→/Tab chart  Enter inspect  x hide  ? help"
            } else {
                "↑↓ harness  Shift+↑↓ process  ←→/Tab chart  Enter inspect  x show  ? help"
            }
        } else {
            "↑↓ tool  j/k row  Tab chart  Enter view  ? help"
        }
    } else if w >= 73 {
        "↑↓ select  → inspect  ← back  Tab chart  +/- range  [] move  ? help"
    } else {
        "↑↓ select  → inspect  ← back  Tab chart  ? help"
    })
}

#[cfg(test)]
mod overlay_tests {
    use super::*;
    #[test]
    fn gaps_break_the_line_and_zero_reaches_the_baseline() {
        let bars = [Some(Bar::one(75, 10.)), None, Some(Bar::one(75, 0.))];
        assert_eq!(trend(&bars, 2, 10., |b| b.total), [9, 0, 0, 0, 0, 192]);
    }
    #[test]
    fn sharp_changes_join_in_both_directions() {
        let bars = [
            Some(Bar::one(75, 0.)),
            Some(Bar::one(75, 100.)),
            Some(Bar::one(75, 0.)),
        ];
        let dots = trend(&bars, 5, 100., |b| b.total);
        for row in 0..5 {
            assert_ne!(dots[row] | dots[5 + row], 0);
            assert_ne!(dots[5 + row] | dots[10 + row], 0);
        }
    }
}
