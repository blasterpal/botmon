use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap as Map;

pub const ALL: &str = "All";
pub const DETACHED: &str = "Detached";
pub const UNKNOWN: &str = "Unattributed";
pub const STEP: u32 = 10;
pub const PRESSURE: [&str; 3] = ["Normal", "Warning", "Critical"];
pub type Parts = Map<String, f64>;
pub type Stats = Map<String, (f64, u64, f64)>;
pub type PathKey = Vec<String>;

#[derive(Serialize, Deserialize)]
pub struct Orphan {
    pub owner: String,
    pub owner_pid: i32,
    pub since: f64,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub pid: i32,
    #[serde(default)]
    pub parent: String,
    pub root: String,
    pub family: String,
    pub name: String,
    pub cpu: Option<f64>,
    pub rss: u64,
    pub footprint: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orphan: Option<Orphan>,
}
#[derive(Default, Serialize, Deserialize)]
pub struct App {
    pub bytes: u64,
    pub count: u32,
    pub missing: u32,
}
impl App {
    pub fn value(&self) -> Option<f64> {
        (self.count > 0 && self.missing == 0).then_some(self.bytes as f64)
    }
}
#[derive(Default, Serialize, Deserialize)]
pub struct Host {
    pub cpu: Option<f64>,
    pub ram: Option<u64>,
    pub swap: Option<u64>,
    pub pressure: Option<String>,
    pub compressed: Option<u64>,
    pub compress: Option<u64>,
    pub decompress: Option<u64>,
    #[serde(rename = "in")]
    pub incoming: Option<u64>,
    pub out: Option<u64>,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Sample {
    pub ts: f64,
    pub gpu: Option<f64>,
    pub rows: Vec<Row>,
    #[serde(default)]
    pub orphan_tracking: bool,
    #[serde(default)]
    pub host: Host,
    #[serde(default)]
    pub workspaces: Map<String, App>,
    #[serde(default = "legacy")]
    pub step: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Summary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maxima: Option<Maxima>,
}
fn legacy() -> u32 {
    5
}

#[derive(Default, Clone)]
pub struct Group {
    pub roots: u32,
    pub count: u32,
    pub rss: u64,
    pub foot: u64,
    pub missing: bool,
    pub cpu: Option<f64>,
    pub partial: bool,
}
impl Group {
    fn add(&mut self, r: &Row) {
        self.roots += u32::from(r.id == r.root);
        self.count += 1;
        self.rss += r.rss;
        self.foot += r.footprint.unwrap_or_default();
        self.missing |= r.footprint.is_none();
        if let Some(c) = r.cpu {
            *self.cpu.get_or_insert(0.) += c
        } else {
            self.partial = true
        }
    }
    pub fn value(&self, k: &str) -> Option<f64> {
        match k {
            "rss" => Some(self.rss as f64),
            "foot" => (!self.missing).then_some(self.foot as f64),
            "count" => Some(self.count as f64),
            "cpu" if !self.partial => self.cpu,
            _ => None,
        }
    }
}
impl Sample {
    pub fn orphans(&self) -> Vec<(&Row, &Orphan)> {
        let mut rows: Vec<_> = self
            .rows
            .iter()
            .filter_map(|r| Some((r, r.orphan.as_ref()?)))
            .collect();
        rows.sort_by(|(a, x), (b, y)| x.since.total_cmp(&y.since).then(a.pid.cmp(&b.pid)));
        rows
    }
    pub fn groups(&self, path: &[String]) -> Map<String, Group> {
        let mut out = Map::<String, Group>::new();
        for r in &self.rows {
            if path.first().is_some_and(|f| f != &r.family)
                || path.get(1).is_some_and(|id| id != &r.root)
            {
                continue;
            }
            let key = match path.len() {
                0 => &r.family,
                1 => &r.root,
                _ => &r.id,
            };
            out.entry(key.clone()).or_default().add(r);
            if r.family != UNKNOWN || !path.is_empty() {
                out.entry(ALL.into()).or_default().add(r)
            }
        }
        out
    }
    pub fn reading(&self) -> Summary {
        if let Some(s) = &self.summary {
            return s.clone();
        }
        let mut groups = self.groups(&[]);
        groups.remove(UNKNOWN);
        groups.entry(ALL.into()).or_default();
        let mut s = Summary::default();
        for key in ["foot", "rss", "count", "cpu"] {
            let mut parts = Parts::new();
            for (name, g) in &groups {
                if let Some(v) = g.value(key).or_else(|| (g.count == 0).then_some(0.)) {
                    parts.insert(name.clone(), v);
                }
            }
            s.stack(key, self.ts, parts);
        }
        let mut work: Parts = self
            .workspaces
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.value()?)))
            .collect();
        if !work.is_empty() && work.len() == self.workspaces.len() {
            work.insert(ALL.into(), work.values().sum());
        }
        s.stack("work", self.ts, work);
        let h = &self.host;
        for (k, value) in [
            ("compress", h.compress),
            ("decompress", h.decompress),
            ("in", h.incoming),
            ("out", h.out),
            ("swap", h.swap),
            ("compressed", h.compressed),
        ] {
            let stats = s.metrics.entry(k.into()).or_default();
            if let Some(v) = value {
                stats.insert(ALL.into(), (v as f64, 1, v as f64));
            }
        }
        s
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Summary {
    pub metrics: Map<String, Stats>,
    pub stacks: Map<String, (f64, Parts)>,
}
impl Summary {
    fn stack(&mut self, k: &str, t: f64, mut parts: Parts) {
        self.metrics.insert(
            k.into(),
            parts
                .iter()
                .map(|(name, &v)| (name.clone(), (v, 1, v)))
                .collect(),
        );
        if parts.remove(ALL).is_some() {
            self.stacks.insert(k.into(), (t, parts));
        }
    }
    pub fn mean(&self, k: &str, name: &str) -> Option<f64> {
        let map = self.metrics.get(k)?;
        let n = map.get(if k == "count" { ALL } else { name })?.1;
        (n > 0).then(|| map.get(name).map_or(0., |v| v.0) / n as f64)
    }
    pub fn merge(&mut self, src: &Self) {
        for (k, stats) in &src.metrics {
            let target = self.metrics.entry(k.clone()).or_default();
            for (name, &(sum, count, max)) in stats {
                let v = target.entry(name.clone()).or_default();
                v.0 += sum;
                v.1 += count;
                v.2 = v.2.max(max)
            }
        }
        for (k, stack) in &src.stacks {
            if self
                .stacks
                .get(k)
                .is_none_or(|p| p.1.values().sum::<f64>() < stack.1.values().sum())
            {
                self.stacks.insert(k.clone(), stack.clone());
            }
        }
    }
}

// Tuple fields match existing compressed Python archives.
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Peak(
    pub String,
    pub Option<f64>,
    pub Option<f64>,
    pub bool,
    pub u64,
    pub Option<f64>,
);
impl Peak {
    fn merge(&mut self, p: &Peak) {
        if self.0.is_empty() {
            self.0.clone_from(&p.0)
        }
        if p.1 > self.1 || (p.1 == self.1 && self.3 && !p.3) {
            self.1 = p.1;
            self.2 = p.2;
            self.3 = p.3
        }
        if p.5.is_some() && (self.5.is_none() || p.4 > self.4) {
            self.4 = p.4;
            self.5 = p.5
        }
    }
    pub fn at(&self, cpu: bool) -> Option<f64> {
        if cpu { self.2 } else { self.5 }
    }
}
#[derive(Default, Serialize, Deserialize)]
pub struct Maxima {
    pub total: Peak,
    pub gpu: (Option<f64>, Option<f64>),
    pub pressure: (Option<usize>, Option<f64>),
    pub entries: Vec<(PathKey, String, Peak)>,
}
#[derive(Default)]
pub struct Peaks {
    pub data: Maxima,
    pub levels: Map<PathKey, Map<String, Peak>>,
    size: usize,
}
impl Peaks {
    fn record(&mut self, path: PathKey, key: String, p: &Peak) -> Result<()> {
        let level = self.levels.entry(path).or_default();
        if !level.contains_key(&key) {
            self.size += 1;
            ensure!(self.size <= 50000, "process preview limit")
        }
        level.entry(key).or_default().merge(p);
        Ok(())
    }
    pub fn add(&mut self, s: &Sample) -> Result<()> {
        if let Some(m) = &s.maxima {
            self.data.total.merge(&m.total);
            if m.gpu.0 > self.data.gpu.0 {
                self.data.gpu = m.gpu
            }
            if m.pressure.0 > self.data.pressure.0 {
                self.data.pressure = m.pressure
            }
            for (path, key, p) in &m.entries {
                self.record(path.clone(), key.clone(), p)?
            }
            return Ok(());
        }
        let t = s.ts;
        if s.gpu > self.data.gpu.0 {
            self.data.gpu = (s.gpu, Some(t))
        }
        let pressure = PRESSURE
            .iter()
            .position(|&v| Some(v) == s.host.pressure.as_deref());
        if pressure > self.data.pressure.0 {
            self.data.pressure = (pressure, Some(t))
        }
        let mut totals = Map::<PathKey, Group>::new();
        let mut labels = Map::new();
        for r in &s.rows {
            let path = vec![r.family.clone(), r.root.clone()];
            let mut label = format!("{} {}", r.name, r.pid);
            if r.id == r.root {
                labels.insert(r.root.clone(), label.clone());
                label.push_str(" (root)")
            }
            self.record(
                path.clone(),
                r.id.clone(),
                &Peak(label, r.cpu, r.cpu.map(|_| t), false, r.rss, Some(t)),
            )?;
            totals.entry(path).or_default().add(r);
            totals.entry(vec![r.family.clone()]).or_default().add(r);
            if r.family != UNKNOWN {
                totals.entry(vec![]).or_default().add(r)
            }
        }
        for (mut path, g) in totals {
            let key = path.pop();
            let label = match &key {
                None => "All harnesses".into(),
                Some(k) => labels.remove(k).unwrap_or_else(|| k.clone()),
            };
            let peak = Peak(label, g.cpu, g.cpu.map(|_| t), g.partial, g.rss, Some(t));
            if let Some(k) = key {
                self.record(path, k, &peak)?
            } else {
                self.data.total.merge(&peak)
            }
        }
        Ok(())
    }
    fn export(mut self) -> Maxima {
        for (path, level) in self.levels {
            for (key, p) in level {
                self.data.entries.push((path.clone(), key, p))
            }
        }
        self.data
    }
}
pub fn compact(samples: Vec<Sample>, step: u32) -> Result<Sample> {
    let mut peaks = Peaks::default();
    let mut summary = Summary::default();
    for s in &samples {
        peaks.add(s)?;
        summary.merge(&s.reading())
    }
    let mut last = samples.into_iter().next_back().unwrap();
    last.step = step;
    last.summary = Some(summary);
    last.maxima = Some(peaks.export());
    Ok(last)
}
