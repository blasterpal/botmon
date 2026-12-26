use crate::{
    labels, mac,
    model::{DETACHED, Sample, UNKNOWN},
};
use serde::Deserialize;
use std::{collections::BTreeMap, process::Command, thread::JoinHandle};

type Labels = BTreeMap<String, String>;

#[derive(Deserialize)]
struct Report {
    pid: i32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    updated: String,
    label: String,
    #[serde(default)]
    state: String,
}

fn rex_reports() -> Option<Vec<Report>> {
    let output = Command::new("rex")
        .args([
            "do",
            "--autostart=false",
            "--timeout",
            "2s",
            "--json",
            "-e",
            include_str!("rex.lua"),
        ])
        .env_remove("REX_SERVER")
        .env_remove("REX_BLOCK")
        .env_remove("REX_SESSION")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_graphic() && !matches!(c, '[' | ']') || *c == ' ')
        .take(64)
        .collect::<String>()
        .trim()
        .to_owned()
}

struct Root {
    id: String,
    family: String,
    pid: i32,
    born: u64,
}

impl Root {
    fn status(&self, reports: &[Report]) -> Option<String> {
        let mut matches = reports.iter().filter(|r| r.pid == self.pid);
        let report = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        let name = clean(&report.label);
        if report.state.is_empty() && report.name.is_empty() && report.updated.is_empty() {
            return (!name.is_empty()).then_some(name);
        }
        if labels::family(&report.name.to_ascii_lowercase()) != Some(self.family.as_str())
            || chrono::DateTime::parse_from_rfc3339(&report.updated)
                .ok()?
                .timestamp_micros()
                < self.born as i64
            || !matches!(
                report.state.as_str(),
                "idle" | "working" | "blocked" | "done" | "error"
            )
        {
            return None;
        }
        Some(if name.is_empty() {
            report.state.clone()
        } else {
            format!("{} · {name}", report.state)
        })
    }
}

fn collect(roots: Vec<Root>) -> Labels {
    let reports = roots
        .iter()
        .any(|r| mac::live_host(r.pid, r.born) == Some("Rex"))
        .then(rex_reports)
        .flatten()
        .unwrap_or_default();
    let mut out = Labels::new();
    for root in roots {
        let host = mac::live_host(root.pid, root.born);
        let status = if host == Some("Rex") {
            root.status(&reports)
        } else {
            None
        };
        let label = if let Some(task) = status {
            format!("Rex · {task}")
        } else if let Some(folder) = mac::folder(root.pid, root.born)
            .map(|s| clean(&s))
            .filter(|s| !s.is_empty())
        {
            match host {
                Some(h) => format!("{h} · folder {folder}"),
                None => format!("folder {folder}"),
            }
        } else {
            host.unwrap_or("context unavailable").to_owned()
        };
        out.insert(root.id, label);
    }
    out
}

// Only the viewer owns these labels. A slow Rex server must not block navigation.
pub struct Context {
    pub enabled: bool,
    pub labels: Labels,
    sampled: Option<f64>,
    job: Option<JoinHandle<Labels>>,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            enabled: true,
            labels: Labels::new(),
            sampled: None,
            job: None,
        }
    }
}

impl Context {
    pub fn update(&mut self, sample: Option<&Sample>) -> bool {
        let completed = if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            self.job.take().and_then(|j| j.join().ok())
        } else {
            None
        };
        let Some(s) = sample.filter(|_| self.enabled) else {
            self.sampled = None;
            return !std::mem::take(&mut self.labels).is_empty();
        };
        if let Some(result) = completed
            && self.sampled == Some(s.ts)
        {
            self.labels = result;
            return true;
        }
        if self.sampled != Some(s.ts) && self.job.is_none() {
            let roots = s
                .rows
                .iter()
                .filter(|r| r.id == r.root && r.family != UNKNOWN && r.family != DETACHED)
                .filter_map(|r| {
                    Some(Root {
                        id: r.id.clone(),
                        family: r.family.clone(),
                        pid: r.pid,
                        born: r.id.split_once(':')?.1.parse().ok()?,
                    })
                })
                .collect();
            self.sampled = Some(s.ts);
            self.job = std::thread::Builder::new()
                .spawn(move || collect(roots))
                .ok();
            // Keep the previous reading visible during refresh for unchanged process identities.
            self.labels
                .retain(|id, _| s.rows.iter().any(|r| r.id == *id && r.id == r.root));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_only_one_report_from_this_process_lifetime() {
        let root = Root {
            id: "42:2000000".into(),
            family: "Codex".into(),
            pid: 42,
            born: 2000000,
        };
        let report = || Report {
            pid: 42,
            name: "codex".into(),
            updated: "1970-01-01T00:00:03Z".into(),
            label: "fix\nretry\x1b[]".into(),
            state: "working".into(),
        };
        assert_eq!(
            root.status(&[report()]).as_deref(),
            Some("working · fixretry")
        );
        let tab: Report = serde_json::from_str(r#"{"pid":42,"label":"retry tests"}"#).unwrap();
        assert_eq!(root.status(&[tab]).as_deref(), Some("retry tests"));
        assert!(root.status(&[report(), report()]).is_none());
        for other in [
            Report {
                pid: 43,
                ..report()
            },
            Report {
                name: "claude".into(),
                ..report()
            },
            Report {
                updated: "1970-01-01T00:00:01Z".into(),
                ..report()
            },
            Report {
                state: "other".into(),
                ..report()
            },
        ] {
            assert!(root.status(&[other]).is_none())
        }
    }
}
