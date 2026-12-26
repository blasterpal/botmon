use crate::{
    display,
    model::*,
    store::{DAY, Store, now},
};
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode as K, KeyEventKind, KeyModifiers};
use std::{
    collections::BTreeMap as Map,
    time::{Duration, Instant},
};
// Direct shortcuts and Tab follow the same chart order.
pub const CHARTS: [(&str, &str, &str); 6] = [
    ("foot", "Mem", "Memory"),
    ("cpu", "CPU", "Agent CPU"),
    ("count", "Procs", "Processes"),
    ("gpu", "GPU", "Host GPU"),
    ("compress", "Comp/s", "Compress/s"),
    ("decompress", "Decomp/s", "Decompress/s"),
];

pub const RANGES: [(&str, f64); 8] = [
    ("5m", 300.),
    ("30m", 1800.),
    ("1h", 3600.),
    ("6h", 21600.),
    ("12h", 43200.),
    ("1d", DAY),
    ("7d", 7. * DAY),
    ("30d", 30. * DAY),
];
#[derive(Default)]
pub struct Window {
    pub bins: Map<usize, (f64, Summary)>,
    pub stats: Summary,
    pub peaks: Peaks,
    pub incomplete: bool,
}
impl Window {
    fn add(&mut self, s: &Sample, end: f64, seconds: f64, record_peaks: bool) {
        let idx = (((s.ts - end + seconds) * 360. / seconds) as usize).min(360);
        let b = self.bins.entry(idx).or_default();
        let reading = s.reading();
        self.stats.merge(&reading);
        b.0 = s.ts;
        b.1.merge(&reading);
        if record_peaks && !self.incomplete && self.peaks.add(s).is_err() {
            self.incomplete = true
        }
    }
}
struct Scan {
    after: f64,
    window: Window,
}
#[derive(Default)]
pub struct Dashboard {
    pub samples: Vec<Sample>,
    pub window: Window,
    pub end: f64,
    pub cursor: usize,
    pub range: usize,
    pub paused: bool,
    pub view: u8,
    pub panel: usize,
    pub expanded: bool,
    pub rss: bool,
    pub hide_counts: bool,
    pub cpu: bool,
    pub aggregate: bool,
    from_all: bool,
    pub help: Option<usize>,
    pub orphan_selection: Option<String>,
    pub path: PathKey,
    pub labels: Vec<String>,
    pub keys: Vec<String>,
    pub selected: usize,
    pub apps: Vec<String>,
    pub overflow: bool,
    pub tree_offset: usize,
    pub tree_rows: usize,
    pub tree_index: usize,
    pub tree_id: Option<String>,
    pub context: crate::context::Context,
    pub error: bool,
    scan: Option<Scan>,
}
impl Dashboard {
    pub fn seconds(&self) -> f64 {
        RANGES[self.range].1
    }
    pub fn current(&self) -> Option<&Sample> {
        self.samples.get(self.cursor)
    }
    pub fn selected_key(&self) -> Option<&String> {
        self.keys.get(self.selected)
    }
    pub fn level(&self) -> Option<&Map<String, Peak>> {
        self.window.peaks.levels.get(&self.path)
    }
    pub fn peak(&self) -> Option<&Peak> {
        if (self.aggregate && self.view == 4) || self.selected_key().is_some_and(|k| k == ALL) {
            Some(&self.window.peaks.data.total)
        } else {
            self.level()?.get(self.selected_key()?)
        }
    }
    pub fn preview(&self) -> &'static str {
        if self.window.incomplete {
            "incomplete"
        } else if self.scan.is_some() {
            "scanning"
        } else if !self.paused && self.seconds() > 1800. {
            "preview"
        } else {
            ""
        }
    }
    fn refresh(&mut self, db: &Store) -> Result<()> {
        let latest = if self.paused {
            self.end
        } else {
            db.latest()?.unwrap_or(0.)
        };
        if !self.paused && latest == self.end && !self.error && !self.samples.is_empty() {
            return Ok(());
        }
        let seconds = self.seconds();
        // Keep the rolling live window in memory and decode only fresh samples.
        let data = if !self.paused
            && seconds <= 1800.
            && self.end > 0.
            && latest > self.end
            && latest - self.end < seconds
            && !self.samples.is_empty()
        {
            let mut fresh = db.load(latest, latest - self.end)?;
            fresh.retain(|s| s.ts > self.end);
            let mut existing = std::mem::take(&mut self.samples);
            existing.retain(|s| s.ts >= latest - seconds);
            existing.extend(fresh);
            existing
        } else {
            db.load(latest, seconds)?
        };
        let mut window = Window::default();
        for s in &data {
            window.add(
                s,
                latest,
                seconds,
                self.paused || s.ts == latest || s.maxima.is_some(),
            )
        }
        self.end = latest;
        self.samples = data;
        self.cursor = self.samples.len().saturating_sub(1);
        self.window = window;
        self.error = false;
        self.scan = (self.paused && seconds > 1800.).then(|| Scan {
            after: (latest - seconds).max(now() - 30. * DAY).next_down(),
            window: Window::default(),
        });
        self.reorder();
        Ok(())
    }
    fn reload(&mut self, db: &Store) {
        self.scan = None;
        if !self.paused {
            self.end = 0.
        }
        if self.refresh(db).is_err() {
            self.error = true;
            self.samples.clear();
            self.window = Window::default();
            self.reorder()
        }
    }
    fn batch(&mut self, db: &Store) -> Result<()> {
        let seconds = self.seconds();
        if let Some(scan) = &mut self.scan {
            let items = db.batch(scan.after, self.end)?;
            for s in &items {
                scan.after = s.ts;
                scan.window.add(s, self.end, seconds, true)
            }
            if items.len() < 16 || scan.window.incomplete {
                self.window = self.scan.take().unwrap().window;
                self.reorder();
            }
        }
        Ok(())
    }
    fn reorder(&mut self) {
        let app = self
            .selected
            .checked_sub(self.keys.len())
            .and_then(|i| self.apps.get(i))
            .cloned();
        let current = self.selected_key().cloned();
        let groups = self
            .current()
            .map(|s| s.groups(&self.path))
            .unwrap_or_default();
        let mut keys = vec![];
        if let Some(level) = self.level() {
            for (k, p) in level {
                if !self.paused && !groups.contains_key(k) {
                    continue;
                }
                let v = if self.paused {
                    if self.cpu { p.1 } else { Some(p.4 as f64) }
                } else {
                    groups
                        .get(k)
                        .and_then(|g| if self.cpu { g.cpu } else { Some(g.rss as f64) })
                };
                keys.push((k.clone(), v.unwrap_or(-1.)))
            }
        }
        keys.sort_by(|a, b| b.1.total_cmp(&a.1));
        self.keys = keys.into_iter().map(|a| a.0).collect();
        if self.view == 1 && self.path.is_empty() && !self.keys.is_empty() {
            self.keys.insert(0, ALL.into());
        }
        self.selected = self
            .keys
            .iter()
            .position(|k| Some(k) == current.as_ref())
            .unwrap_or(0);
        self.apps = self
            .window
            .stats
            .metrics
            .get("work")
            .into_iter()
            .flat_map(|v| v.keys())
            .filter(|&k| k != ALL)
            .cloned()
            .collect();
        if let Some(s) = self.samples.get(self.cursor) {
            for k in s.workspaces.keys() {
                if !self.apps.contains(k) {
                    self.apps.push(k.clone())
                }
            }
        }
        if self.overflow
            && let Some(i) = self.apps.iter().position(|k| Some(k) == app.as_ref())
        {
            self.selected = self.keys.len() + i;
        }
    }
    fn reset_tree(&mut self) {
        self.tree_offset = 0;
        self.tree_index = 0;
        self.tree_id = None;
    }
    fn home(&mut self) {
        if self.view != 1 {
            self.panel = 0;
        }
        self.view = 1;
        self.expanded = false;
        self.aggregate = true;
        self.labels.clear();
        let key = self.path.first().cloned();
        self.path.clear();
        self.reorder();
        if let Some(k) = key {
            let k = if self.from_all { ALL.to_owned() } else { k };
            self.selected = self.keys.iter().position(|x| x == &k).unwrap_or(0)
        }
    }
    fn enter_level(&mut self) {
        if let Some(key) = self.selected_key().cloned() {
            let label = self
                .level()
                .and_then(|l| l.get(&key))
                .map(|p| p.0.clone())
                .unwrap_or_else(|| key.clone());
            self.labels.push(label);
            self.path.push(key);
            self.expanded = false;
            self.aggregate = false;
            self.reorder();
            self.selected = 0;
        }
    }
    fn handle(&mut self, k: K, db: &Store) -> bool {
        use K::*;
        if k == Char('q') {
            return false;
        }
        if let Some(i) = self.help {
            let n = display::HELP.len();
            self.help = match k {
                Esc | Char('?') => None,
                Right | Down | PageDown => Some((i + 1) % n),
                Left | Up | PageUp => Some((i + n - 1) % n),
                _ => Some(i),
            };
            return true;
        }
        if k == Char('O') || self.orphan_selection.is_some() {
            if self.orphan_selection.is_some() && matches!(k, Char('O') | Esc | Left | Backspace) {
                self.orphan_selection = None;
            } else if k == Char('?') {
                self.help = Some(0);
            } else {
                let rows = self.current().map(Sample::orphans).unwrap_or_default();
                let i = rows
                    .iter()
                    .position(|(r, _)| Some(&r.id) == self.orphan_selection.as_ref())
                    .unwrap_or(0);
                let last = rows.len().saturating_sub(1);
                let index = match k {
                    Down | Char('j') => i + 1,
                    Up | Char('k') => i.saturating_sub(1),
                    PageDown => i + 5,
                    PageUp => i.saturating_sub(5),
                    Home => 0,
                    End => last,
                    _ => i,
                }
                .min(last);
                self.orphan_selection = Some(
                    rows.get(index)
                        .map(|(r, _)| r.id.clone())
                        .unwrap_or_default(),
                );
            }
            return true;
        }
        match k {
            Char('x') if matches!(self.view, 1 | 4) => self.context.enabled = !self.context.enabled,
            Char('?') => self.help = Some(0),
            Esc => self.home(),
            Tab | Char('1'..='6') => {
                let chart = match k {
                    Char(c) => (c as u8 - b'1') as usize,
                    _ if self.view == 1 => (self.panel + 1) % CHARTS.len(),
                    _ => 0,
                };
                if self.view != 1 {
                    self.home();
                }
                self.panel = chart;
            }
            Char('t') => {
                self.home();
                self.panel = 0;
                self.view = 4;
                self.reorder();
            }
            Left | Right if self.view == 1 && self.path.is_empty() => {
                let n = CHARTS.len();
                self.panel = (self.panel + if k == Right { 1 } else { n - 1 }) % n;
            }
            Left | Backspace => {
                if self.expanded {
                    self.expanded = false
                } else if let Some(key) = self.path.pop() {
                    self.labels.pop();
                    self.reorder();
                    self.selected = if self.from_all && self.path.is_empty() {
                        0
                    } else {
                        self.keys.iter().position(|x| x == &key).unwrap_or(0)
                    }
                } else {
                    self.home()
                }
            }
            Right | Enter if self.path.len() < 2 => {
                let target = if self.view == 1
                    && self.path.is_empty()
                    && !self.expanded
                    && self.tree_rows > 0
                {
                    self.current()
                        .and_then(|s| {
                            s.rows.iter().find(|r| {
                                Some(&r.id) == self.tree_id.as_ref()
                                    && self.selected_key().is_some_and(|k| {
                                        k == &r.family || (k == ALL && r.family != UNKNOWN)
                                    })
                            })
                        })
                        .map(|r| (r.family.clone(), r.root.clone(), r.id.clone()))
                } else {
                    None
                };
                if self.path.is_empty() {
                    self.from_all = self.selected_key().is_some_and(|k| k == ALL);
                    if self.from_all {
                        let Some(index) = self.keys.iter().position(|k| {
                            target
                                .as_ref()
                                .map_or(k != ALL && k != UNKNOWN, |(family, _, _)| k == family)
                        }) else {
                            return true;
                        };
                        self.selected = index;
                    }
                }
                self.enter_level();
                if let Some((_, root, id)) = target
                    && let Some(index) = self.keys.iter().position(|k| *k == root)
                {
                    self.selected = index;
                    if root != id {
                        self.enter_level();
                        self.selected = self.keys.iter().position(|k| *k == id).unwrap_or(0);
                    }
                }
            }
            Char('j' | 'k') | PageDown | PageUp
                if self.view == 1
                    && self.path.is_empty()
                    && !self.expanded
                    && self.tree_rows > 0
                    && self.tree_id.is_some() =>
            {
                let step = if matches!(k, PageDown | PageUp) {
                    self.tree_rows
                } else {
                    1
                };
                let down = matches!(k, Char('j') | PageDown);
                self.tree_index = if down {
                    self.tree_index.saturating_add(step)
                } else {
                    self.tree_index.saturating_sub(step)
                };
                if step > 1 {
                    self.tree_offset = if down {
                        self.tree_offset.saturating_add(step)
                    } else {
                        self.tree_offset.saturating_sub(step)
                    };
                }
                self.tree_id = None;
            }
            Down | Up | PageDown | PageUp => {
                if self.path.is_empty() {
                    self.reset_tree();
                }
                let delta = match k {
                    Down => 1,
                    Up => -1,
                    PageDown => 5,
                    _ => -5,
                };
                let n = self.keys.len()
                    + if self.view == 1 && self.overflow && self.path.is_empty() {
                        self.apps.len()
                    } else {
                        0
                    };
                self.selected = self
                    .selected
                    .saturating_add_signed(delta)
                    .min(n.saturating_sub(1))
            }
            Char('m' | 'c') => {
                self.cpu = k == Char('c');
                self.aggregate = false;
                self.reorder()
            }
            Char('a') => self.aggregate = !self.aggregate,
            Char('r') => self.rss = !self.rss,
            Char('o') if self.view == 1 => self.hide_counts = !self.hide_counts,
            Char('e') if self.view != 4 => self.expanded = !self.expanded,
            Char(' ' | 'h' | 'L' | 'l') => {
                self.paused = matches!(k, Char(' ' | 'h')) && !self.paused;
                self.reload(db)
            }
            Char('+' | '=' | '-') => {
                self.range = self
                    .range
                    .saturating_add_signed(if k == Char('-') { -1 } else { 1 })
                    .min(RANGES.len() - 1);
                self.reload(db)
            }
            Char('[' | ']') => {
                if k == Char('[') {
                    self.end = (self.end - self.seconds()).max(now() - 30. * DAY + self.seconds());
                    self.paused = true
                } else {
                    self.end += self.seconds();
                    self.paused = db.latest().ok().flatten().is_some_and(|v| self.end < v)
                }
                self.reload(db)
            }
            Home | End | Char(',' | '.' | '{' | '}') => {
                if !self.paused {
                    self.paused = true;
                    self.reload(db)
                }
                let last = self.samples.len().saturating_sub(1);
                let jump = (last / 10).max(1) as isize;
                self.cursor = match k {
                    Home => 0,
                    End => last,
                    _ => self
                        .cursor
                        .saturating_add_signed(match k {
                            Char(',') => -1,
                            Char('.') => 1,
                            Char('{') => -jump,
                            _ => jump,
                        })
                        .min(last),
                };
            }
            Char('p') if self.paused && self.scan.is_none() => {
                if let Some(ts) = self.peak().and_then(|p| p.at(self.cpu)) {
                    self.range = 0;
                    self.end = (ts + 150.).min(db.latest().ok().flatten().unwrap_or(ts));
                    self.reload(db);
                    self.cursor = self
                        .samples
                        .partition_point(|s| s.ts < ts)
                        .min(self.samples.len().saturating_sub(1))
                }
            }
            _ => {}
        }
        true
    }
}
pub fn run(db: &Store, hide_context: bool) -> Result<()> {
    let mut d = Dashboard {
        range: 1,
        view: 1,
        aggregate: true,
        ..Default::default()
    };
    d.context.enabled = !hide_context;
    d.refresh(db)?;
    let mut term = ratatui::init();
    let result = (|| -> Result<()> {
        let mut dirty = true;
        let mut last = Instant::now();
        let mut next_scan = last;
        loop {
            if !d.paused && last.elapsed() >= Duration::from_secs(2) {
                let prev = d.end;
                let stale = now() - prev >= 15.;
                d.error = d.refresh(db).is_err();
                dirty |= d.error || d.end != prev || stale;
                last = Instant::now();
            }
            if d.scan.is_some() && d.help.is_none() && Instant::now() >= next_scan {
                let before = Instant::now();
                if d.batch(db).is_err() {
                    d.scan = None;
                    d.window.incomplete = true
                }
                // Match the Python viewer's ~4% single-core budget for background scans.
                next_scan = Instant::now() + before.elapsed() * 24;
                dirty |= d.scan.is_none()
            }
            let live = !d.paused
                && !d.error
                && !d.expanded
                && (!d.path.is_empty() || d.view == 1)
                && matches!(d.view, 1 | 4)
                && (0.0..15.0).contains(&(now() - d.end));
            dirty |= d
                .context
                .update(if live { d.samples.get(d.cursor) } else { None });
            if dirty {
                term.draw(|f| display::render(f, &mut d))?;
                dirty = false;
            }
            let mut timeout = Duration::from_millis(250);
            if d.scan.is_some() && d.help.is_none() {
                timeout = timeout.min(next_scan.saturating_duration_since(Instant::now()));
            }
            if event::poll(timeout)? {
                match event::read()? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => {
                        let code = match (key.code, key.modifiers.contains(KeyModifiers::SHIFT)) {
                            (K::Up, true) if d.help.is_none() => K::Char('k'),
                            (K::Down, true) if d.help.is_none() => K::Char('j'),
                            _ => key.code,
                        };
                        if (key.modifiers.contains(KeyModifiers::CONTROL)
                            && key.code == K::Char('c'))
                            || !d.handle(code, db)
                        {
                            break;
                        }
                        dirty = true
                    }
                    Event::Resize(..) => dirty = true,
                    _ => {}
                }
            }
        }
        Ok(())
    })();
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;
    use ratatui::{Terminal, backend::TestBackend};
    struct Db {
        store: Store,
        path: std::path::PathBuf,
    }
    impl Db {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "monitor-{}-{}",
                std::process::id(),
                std::thread::current().name().unwrap()
            ));
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(&path)
                .unwrap();
            let store = Store::open(&path).unwrap();
            store.tiers().unwrap();
            Self { store, path }
        }
    }
    impl Drop for Db {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.path).unwrap()
        }
    }
    fn sample(ts: f64, values: &[(&str, u64)]) -> Sample {
        let rows = values
            .iter()
            .enumerate()
            .map(|(i, &(f, v))| Row {
                id: format!("{i}:1"),
                pid: i as i32,
                root: format!("{i}:1"),
                family: f.into(),
                name: f.into(),
                cpu: Some(v as f64),
                rss: v,
                footprint: Some(v),
                ..Default::default()
            })
            .collect();
        Sample {
            ts,
            step: 10,
            rows,
            gpu: Some(7.),
            ..Default::default()
        }
    }
    fn screen(d: &mut Dashboard, w: u16, h: u16) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| display::render(f, d)).unwrap();
        term.backend()
            .buffer()
            .content
            .chunks(w as usize)
            .map(|r| r.iter().map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn load(db: &Store) -> Dashboard {
        let mut d = Dashboard {
            range: 1,
            view: 1,
            aggregate: true,
            ..Default::default()
        };
        d.refresh(db).unwrap();
        d
    }
    #[test]
    fn layout_and_navigation() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        db.append(&sample(now(), &[("Codex", 4), ("Claude", 2)]))
            .unwrap();
        for (w, h) in [(48, 14), (80, 24), (128, 35)] {
            let mut d = load(db);
            let home = screen(&mut d, w, h);
            for word in ["[30m]", "Footprint", "HARNESSES", "ORCHE-PLEXERS", "LIVE"] {
                assert!(home.contains(word))
            }
            let marker = if h < 25 { "⠶ Procs" } else { "Agent CPU " };
            assert!(home.lines().skip(4).any(|l| l.contains(marker)) && home.contains("peak 2"));
            d.handle(K::Char('o'), db);
            assert!(
                !screen(&mut d, w, h)
                    .lines()
                    .skip(4)
                    .any(|l| l.contains(marker))
            );
            d.handle(K::Char('r'), db);
            d.handle(K::Char('o'), db);
            assert!(
                screen(&mut d, w, h)
                    .lines()
                    .skip(4)
                    .any(|l| l.contains(marker))
            );
            for text in ["Codex 0", "(root)"] {
                d.handle(K::Enter, db);
                assert!(screen(&mut d, w, h).contains(text))
            }
            d.handle(K::Left, db);
            d.handle(K::Left, db);
            assert!(d.path.is_empty());
            for title in [
                "Agent CPU",
                "Processes",
                "Host GPU",
                "Compress/s",
                "Decompress/s",
            ] {
                d.handle(K::Tab, db);
                let view = screen(&mut d, w, h);
                assert!(view.contains(title));
                if title == "Host GPU" {
                    assert!(view.contains("max 7.0%"))
                }
            }
            for key in ['t', '1', '?'] {
                d.handle(K::Char(key), db);
                screen(&mut d, w, h);
            }
            assert!(screen(&mut d, w, h).contains("Quick keys"));
        }
    }
    #[test]
    fn missing_gpu_zero_and_observed_max() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let mut s = sample(now(), &[]);
        s.gpu = None;
        db.append(&s).unwrap();
        let mut d = load(db);
        d.panel = 3;
        let missing = screen(&mut d, 90, 24);
        assert!(missing.contains("max n/a") && missing.contains("100.0%"));
        s.ts += 10.;
        s.gpu = Some(0.);
        db.append(&s).unwrap();
        d.refresh(db).unwrap();
        let zero = screen(&mut d, 90, 24);
        assert!(zero.contains("max 0.0%") && zero.contains("·"));
    }
    #[test]
    fn short_lived_memory_peak_survives_full_scan() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let t = now() - 100.;
        db.append(&sample(t, &[("Codex", 99)])).unwrap();
        let mut brief = sample(t + 1., &[("Claude", 2000)]);
        brief.rows[0].cpu = None;
        db.append(&brief).unwrap();
        db.append(&sample(t + 90., &[("Codex", 10)])).unwrap();
        let mut d = load(db);
        d.range = 5;
        d.reload(db);
        assert_eq!(d.preview(), "preview");
        d.handle(K::Char(' '), db);
        while d.scan.is_some() {
            d.batch(db).unwrap()
        }
        assert_eq!(d.preview(), "");
        assert_eq!(d.level().unwrap()["Claude"].4, 2000);
        assert_eq!(d.window.stats.mean("count", "Claude"), Some(1. / 3.));
        assert_eq!(d.window.stats.stacks["foot"].1["Claude"], 2000.);
        d.selected = d.keys.iter().position(|k| k == "Claude").unwrap();
        d.handle(K::Char('p'), db);
        assert_eq!(d.current().unwrap().ts, t + 1.);
    }
    #[test]
    fn mixed_cadence_and_legacy_rollups() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let end = (now() / 300.).floor() * 300.;
        for (n, age) in [(0, 31.), (1, 9.), (2, 2.)] {
            for i in [0, 5, 15] {
                let mut s = sample(
                    end - age * DAY + i as f64,
                    &[("Codex", n + 1), ("Claude", 3)],
                );
                if i == 0 {
                    s.step = 5
                }
                db.append(&s).unwrap()
            }
        }
        db.append(&sample(end, &[])).unwrap();
        let items = db.batch(end - 31. * DAY, end).unwrap();
        assert_eq!(
            items.iter().map(|v| v.step).collect::<Vec<_>>(),
            [300, 60, 10]
        );
        assert_eq!(items[0].reading().metrics["count"][ALL], (6., 3, 2.));
        assert_eq!(items[0].maxima.as_ref().unwrap().total.4, 5);
    }
    #[test]
    fn aggregate_peak_is_concurrent() {
        let a = sample(10., &[("Claude", 2), ("Codex", 10), (UNKNOWN, 100)]);
        let b = sample(20., &[("Claude", 9), ("Codex", 1)]);
        let merged = compact(vec![a, b], 60).unwrap();
        assert_eq!(merged.reading().metrics["foot"][ALL], (22., 2, 12.));
        assert_eq!(merged.reading().stacks["foot"].1["Claude"], 2.);
        assert_eq!(merged.maxima.unwrap().total.4, 12);
    }
    #[test]
    fn exclusive_collector_and_rollback() {
        let mut tmp = Db::new();
        let _lock = store::lock(&tmp.path).unwrap();
        assert!(store::lock(&tmp.path).is_err());
        let db = &mut tmp.store;
        let t = now();
        db.append(&sample(t - 2. * DAY, &[("Codex", 5)])).unwrap();
        db.0.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON samples WHEN NEW.step>10 BEGIN SELECT RAISE(ABORT,'test'); END").unwrap();
        assert!(db.append(&sample(t, &[])).is_err());
        assert_eq!(db.latest().unwrap(), Some(t - 2. * DAY));
    }
    #[test]
    fn rolling_window_and_day_navigation() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let t = now() - 1850.;
        for offset in [0., 10., 1800.] {
            db.append(&sample(t + offset, &[("Claude", 1)])).unwrap()
        }
        let mut d = load(db);
        assert_eq!(d.samples.len(), 3);
        db.append(&sample(t + 1810., &[("Codex", 2)])).unwrap();
        d.refresh(db).unwrap();
        assert_eq!(d.samples.len(), 3);
        assert_eq!(d.keys, [ALL, "Codex"]);
        assert_eq!(d.window.stats.mean("count", "Claude"), Some(2. / 3.));
        for _ in 0..4 {
            d.handle(K::Char('+'), db);
        }
        assert_eq!(d.seconds(), DAY);
        d.handle(K::Char('['), db);
        assert!(d.paused && d.samples.is_empty());
        d.handle(K::Char(']'), db);
        assert!(!d.paused);
        d.handle(K::Home, db);
        assert_eq!(d.cursor, 0);
        d.handle(K::End, db);
        assert_eq!(d.current().unwrap().ts, t + 1810.);
    }
    #[test]
    fn legacy_and_current_observations() {
        let old:Sample=serde_json::from_str(r#"{"ts":1,"gpu":null,"rows":[{"id":"2:1","root":"2:1","pid":2,"family":"Claude","name":"Claude","rss":99,"cpu":null}]}"#).unwrap();
        assert_eq!(old.step, 5);
        assert!(old.reading().metrics["foot"].is_empty());
        assert_eq!(old.reading().metrics["rss"][ALL].2, 99.);
        let mut s = sample(11., &[("Codex", 9)]);
        s.workspaces.insert(
            "Rex".into(),
            App {
                bytes: 3,
                count: 1,
                missing: 0,
            },
        );
        let archived = compact(vec![old, s], 60).unwrap();
        let roundtrip: Sample =
            serde_json::from_slice(&serde_json::to_vec(&archived).unwrap()).unwrap();
        assert_eq!(roundtrip.reading().mean("work", "Rex"), Some(3.));
        assert_eq!(roundtrip.reading().mean("count", "Codex"), Some(0.5));
        assert_eq!(roundtrip.maxima.unwrap().total.4, 99);
    }
    #[test]
    fn stacked_charts_share_axis_and_skip_missing_agent_cpu() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let t = now() - 40.;
        for (i, cpu) in [Some(278.), None, Some(0.)].into_iter().enumerate() {
            let mut s = sample(t + i as f64 * 15., &[("Codex", 4)]);
            s.rows[0].cpu = cpu;
            s.host.cpu = Some(11.);
            db.append(&s).unwrap();
        }
        let mut d = load(db);
        let view = screen(&mut d, 114, 68);
        let lines: Vec<_> = view.lines().collect();
        assert!(lines[4].starts_with("Footprint"));
        let p = lines
            .iter()
            .position(|l| l.starts_with("Processes"))
            .unwrap();
        let c = lines
            .iter()
            .position(|l| l.starts_with("Agent CPU"))
            .unwrap();
        assert!(p > 4 && c > p);
        for start in [p, c] {
            assert_eq!(
                lines[start + 1..]
                    .iter()
                    .take_while(|l| l.contains('│'))
                    .count(),
                6
            );
        }
        let memory = lines[5..p].join("");
        assert!(!memory.contains(['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█']));
        assert!(memory.contains(|ch: char| ('\u{2801}'..='\u{28ff}').contains(&ch)));
        assert!(
            lines[c].contains("now 0.0%   avg 139.0%   peak 278.0%"),
            "{}",
            lines[c]
        );
        assert!(lines[c + 1].contains("300%"));
        for i in [5, p + 1, c + 1] {
            assert_eq!(lines[i].chars().nth(11), Some('│'));
        }
        assert_eq!(view.matches('└').count(), 1);
    }
    #[test]
    fn overview_selection_scopes_every_chart_and_restores_all_after_inspection() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let t = now() - 20.;
        db.append(&sample(t, &[("Codex", 10), ("Claude", 90)]))
            .unwrap();
        db.append(&sample(t + 10., &[("Codex", 60), ("Claude", 20)]))
            .unwrap();
        let mut d = load(db);
        let all = screen(&mut d, 114, 68);
        assert!(
            all.contains("Footprint · All harnesses")
                && all.contains("peak 100.0B")
                && all.contains("peak 100.0%")
        );
        d.handle(K::Char('j'), db);
        screen(&mut d, 114, 68);
        d.handle(K::Enter, db);
        assert_eq!(d.path, ["Claude"]);
        d.handle(K::Esc, db);
        assert_eq!(d.selected_key().unwrap(), ALL);
        d.handle(K::Down, db);
        let codex = screen(&mut d, 114, 68);
        for (chart, stats) in [
            ("Footprint", "now 60.0B   avg 35.0B   peak 60.0B"),
            ("Processes", "now 1   avg 1.0   peak 1"),
            ("Agent CPU", "now 60.0%   avg 35.0%   peak 60.0%"),
        ] {
            assert!(
                codex
                    .lines()
                    .any(|l| l.starts_with(&format!("{chart} · Codex")) && l.contains(stats)),
                "{chart}"
            );
        }
        d.handle(K::Up, db);
        assert_eq!(screen(&mut d, 114, 68), all);
    }
    #[test]
    fn trends_use_independent_peaks_and_exclude_unattributed() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let t = now() - 20.;
        db.append(&sample(t, &[("Codex", 1024 * 1024 * 1024), (UNKNOWN, 9)]))
            .unwrap();
        db.append(&sample(
            t + 10.,
            &[("Codex", 10), ("Codex", 11), ("Claude", 12), (UNKNOWN, 1)],
        ))
        .unwrap();
        let mut d = load(db);
        let view = screen(&mut d, 100, 35);
        assert!(view.contains("peak 1.0GiB"));
        assert!(view.contains("avg 2.0   peak 3"));
        d.handle(K::Char(' '), db);
        d.handle(K::Home, db);
        assert!(screen(&mut d, 100, 35).contains("▲"));
        d.handle(K::Enter, db);
        assert!(
            !screen(&mut d, 100, 35)
                .lines()
                .skip(4)
                .any(|l| l.starts_with("Agent CPU"))
        );
    }

    #[test]
    fn numbered_charts_match_tab_and_appear_in_help_and_footer() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        db.append(&sample(now(), &[("Codex", 4)])).unwrap();
        for (w, h) in [(48, 14), (80, 24), (104, 25), (128, 35)] {
            let mut d = load(db);
            d.handle(K::Char(' '), db);
            d.handle(K::Char('e'), db);
            let cursor = d.cursor;
            for (idx, (_, short, full)) in CHARTS.into_iter().enumerate() {
                let tab = screen(&mut d, w, h);
                assert_eq!(d.panel, idx);
                let title = if idx == 0 { "Footprint" } else { full };
                assert!(tab.lines().nth(4).unwrap().starts_with(title));
                let footer = tab.lines().nth(h as usize - 2).unwrap();
                assert!(
                    [short, full]
                        .iter()
                        .any(|name| footer.contains(&format!("{} {name}", idx + 1))),
                    "{footer}"
                );
                d.handle(K::Tab, db);
                d.handle(K::Char((b'1' + idx as u8) as char), db);
                assert_eq!(screen(&mut d, w, h), tab);
                d.handle(K::Tab, db);
            }
            assert_eq!(d.panel, 0);
            assert!(d.paused && d.expanded);
            assert_eq!(d.cursor, cursor);
            d.handle(K::Char('?'), db);
            let help = screen(&mut d, w, h);
            for (_, _, full) in CHARTS {
                assert!(help.contains(full), "{help}")
            }
        }
    }
    #[test]
    fn process_lists_grow_with_terminal_and_scroll() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let mut s = sample(now(), &[("Codex", 1); 65]);
        for row in &mut s.rows[12..] {
            row.root = "0:1".into();
            row.parent = "0:1".into();
            row.name = "Helper".into();
        }
        db.append(&s).unwrap();
        for mode in ['1', 't'] {
            let mut d = load(db);
            d.handle(K::Char(mode), db);
            d.handle(K::Enter, db);
            assert_eq!(d.keys.len(), 12);
            let roots = screen(&mut d, 80, 24);
            let rows = |screen: &str, name: &str| {
                screen
                    .lines()
                    .filter(|line| {
                        line.starts_with([' ', '▸'])
                            && line.trim_start_matches([' ', '▸']).starts_with(name)
                    })
                    .count()
            };
            assert_eq!(rows(&roots, "Codex "), 10, "{roots}");
            d.handle(K::Enter, db);
            let children = screen(&mut d, 80, 24);
            assert_eq!(rows(&children, "Helper "), 9, "{children}");
            for h in [35, 50] {
                let tall = screen(&mut d, 100, h);
                assert_eq!(rows(&tall, "Helper "), h as usize - 15);
                assert!(tall.lines().last().unwrap().contains("Tab chart"));
            }
            for _ in 0..11 {
                d.handle(K::PageDown, db);
            }
            assert_eq!(d.selected, d.keys.len() - 1);
            assert!(
                screen(&mut d, 80, 24)
                    .lines()
                    .any(|line| line.starts_with('▸') && line.contains("Helper"))
            );
        }
    }

    #[test]
    fn live_context_defaults_on_and_hides_on_toggle_or_pause() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        db.append(&sample(now(), &[("Codex", 4)])).unwrap();
        for mode in ['1', 't'] {
            let mut d = load(db);
            d.handle(K::Char(mode), db);
            d.handle(K::Enter, db);
            d.context
                .labels
                .insert("0:1".into(), "Herdr · payments".into());
            assert!(screen(&mut d, 80, 24).contains("Herdr · payments"));
            d.handle(K::Char('x'), db);
            assert!(!screen(&mut d, 80, 24).contains("payments"));
            d.handle(K::Char('x'), db);
            assert!(screen(&mut d, 80, 24).contains("Codex 0 [Herdr · payments]"));
            assert!(screen(&mut d, 48, 14).contains("[Herdr ·"));
            d.handle(K::Char(' '), db);
            assert!(!screen(&mut d, 80, 24).contains("payments"));
            d.context.update(None);
            assert!(d.context.labels.is_empty());
        }
    }

    #[test]
    fn overview_tree_follows_selection_and_pages_without_leaving_chart() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let mut s = sample(now(), &[("Codex", 4); 42]);
        for r in &mut s.rows[1..41] {
            r.root = "0:1".into();
            r.parent = "0:1".into();
            r.name = "Node".into();
        }
        s.rows[2].parent = "1:1".into();
        s.rows[2].name = "Ruby".into();
        s.rows[41].family = "Claude".into();
        s.rows[41].name = "Claude".into();
        db.append(&s).unwrap();
        let mut d = load(db);
        for (w, h) in [(80, 24), (114, 27), (120, 50), (114, 68)] {
            let home = screen(&mut d, w, h);
            assert!(home.contains("▸ All harnesses") && home.contains("PROCESSES / All harnesses"));
            assert!(home.contains(&format!("1–{} of 42", d.tree_rows)));
            d.handle(K::Down, db);
            let home = screen(&mut d, w, h);
            let (_, tree) = home.split_once("ORCHE-PLEXERS").unwrap();
            assert!(
                tree.contains("PROCESSES / Codex") && tree.contains("│  └─ Ruby"),
                "{tree}"
            );
            assert!(tree.contains(&format!("1–{} of 41", d.tree_rows)));
            if h > 30 {
                assert!(d.tree_rows > 10)
            }
            d.handle(K::Char('j'), db);
            screen(&mut d, w, h);
            d.handle(K::Char('j'), db);
            let nested = screen(&mut d, w, h);
            assert!(nested.contains("▸ │  └─ Ruby"));
            d.handle(K::Enter, db);
            assert_eq!(d.selected_key().unwrap(), "2:1");
            d.handle(K::Esc, db);
            assert_eq!(screen(&mut d, w, h), nested);
            for _ in 0..2 {
                d.handle(K::Char('k'), db);
                screen(&mut d, w, h);
            }
            d.handle(K::PageDown, db);
            let next = screen(&mut d, w, h);
            assert!(!next.contains("Ruby") && next.contains("PROCESSES / Codex"));
            d.handle(K::Down, db);
            let claude = screen(&mut d, w, h);
            for section in ["HARNESSES", "ORCHE-PLEXERS", "PROCESSES /"] {
                let pos = |text: &str| {
                    text.lines()
                        .position(|line| line.contains(section))
                        .unwrap()
                };
                assert_eq!(pos(&home), pos(&claude));
            }
            assert!(claude.contains("PROCESSES / Claude") && !claude.contains("Node"));
            d.handle(K::Up, db);
            assert_eq!(screen(&mut d, w, h), home);
            d.handle(K::Up, db);
            let home = screen(&mut d, w, h);
            for _ in 0..CHARTS.len() {
                let old = d.panel;
                d.handle(K::Right, db);
                assert_eq!(d.panel, (old + 1) % CHARTS.len());
                assert!(d.path.is_empty());
            }
            d.handle(K::Left, db);
            assert_eq!(d.panel, CHARTS.len() - 1);
            d.handle(K::Tab, db);
            assert_eq!(screen(&mut d, w, h), home);
        }
    }

    #[test]
    fn orphan_overlay_tracks_cursor_and_preserves_overview() {
        let mut tmp = Db::new();
        let db = &mut tmp.store;
        let t = now();
        db.append(&sample(t - 20., &[("Codex", 8)])).unwrap();
        let mut s = sample(t - 10., &[("Codex", 8)]);
        s.orphan_tracking = true;
        db.append(&s).unwrap();
        let mut s = sample(t, &[(DETACHED, 1048576); 9]);
        s.orphan_tracking = true;
        for r in &mut s.rows {
            r.name = "Playwright MCP".into();
            r.orphan = Some(Orphan {
                owner: "Claude".into(),
                owner_pid: 999,
                since: t - 360.,
            });
        }
        db.append(&s).unwrap();
        for (w, h) in [(48, 14), (80, 24), (114, 68)] {
            let mut d = load(db);
            let home = screen(&mut d, w, h);
            assert!(home.contains("⚠"), "{home}");
            if h >= 24 {
                assert!(
                    home.contains("[O] inspect") && home.contains("9.0MiB"),
                    "{home}"
                )
            }
            d.handle(K::Char('O'), db);
            let detail = screen(&mut d, w, h);
            for word in [
                "POTENTIAL ORPHANS",
                "6m",
                "Claude · PID 999",
                "9.0MiB",
                "Playwright MCP · PID 0",
            ] {
                assert!(detail.contains(word), "{detail}")
            }
            d.handle(K::End, db);
            assert!(screen(&mut d, w, h).contains("Playwright MCP · PID 8"));
            d.handle(K::Esc, db);
            assert_eq!(screen(&mut d, w, h), home);
            d.handle(K::Char(','), db);
            assert!(!screen(&mut d, w, h).contains("⚠"));
            d.handle(K::Char('O'), db);
            assert!(screen(&mut d, w, h).contains("No potential orphans"));
            d.handle(K::Char('O'), db);
            d.handle(K::Home, db);
            d.handle(K::Char('O'), db);
            assert!(screen(&mut d, w, h).contains("No ownership data"));
        }
    }
}
