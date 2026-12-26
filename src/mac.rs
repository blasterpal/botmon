use crate::{
    gpu, labels,
    model::{App, DETACHED, Host, Orphan, Row, STEP, Sample, UNKNOWN},
    store,
};
use anyhow::{Result, bail, ensure};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::CStr,
    mem::{size_of, zeroed},
    ptr::{from_mut, null_mut},
    time::Instant,
};

type Key = (i32, u64);
struct Process {
    pid: i32,
    parent: i32,
    start: u64,
    family: Option<&'static str>,
    label: &'static str,
    app: Option<&'static str>,
    terminal_agent: bool,
}
impl Process {
    fn key(&self) -> Key {
        (self.pid, self.start)
    }
    fn id(&self) -> String {
        format!("{}:{}", self.pid, self.start)
    }
}
fn start(b: &libc::proc_bsdinfo) -> u64 {
    b.pbi_start_tvsec * 1_000_000 + b.pbi_start_tvusec
}
fn path_ends(pid: i32, suffix: &[u8]) -> bool {
    let mut buf = [0u8; 4096];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as _) };
    n > 0 && buf.split(|b| *b == 0).next().unwrap().ends_with(suffix)
}
fn codex_service(pid: i32) -> bool {
    let mut buf = [0u8; 4096];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as _) };
    if n <= 0 {
        return false;
    }
    let path = buf.split(|&b| b == 0).next().unwrap_or_default();
    let daemon = b"/.codex/packages/app-server-daemon/";
    path.windows(daemon.len()).any(|part| part == daemon)
        || path.ends_with(
            b"/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
        )
}

fn bsd_info(pid: i32) -> Option<libc::proc_bsdinfo> {
    let mut b: libc::proc_bsdinfo = unsafe { zeroed() };
    let n = size_of::<libc::proc_bsdinfo>() as i32;
    (pid > 0
        && unsafe {
            libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, from_mut(&mut b).cast(), n)
        } == n
        && b.pbi_pid == pid as u32
        && b.pbi_start_tvsec != 0)
        .then_some(b)
}

fn process_name<'a>(b: &libc::proc_bsdinfo, buf: &'a mut [u8; 32]) -> &'a str {
    let src: &[libc::c_char] = if b.pbi_name[0] == 0 {
        &b.pbi_comm
    } else {
        &b.pbi_name
    };
    for (dst, c) in buf.iter_mut().zip(src) {
        *dst = (*c as u8).to_ascii_lowercase();
    }
    std::str::from_utf8(buf.split(|&x| x == 0).next().unwrap()).unwrap_or("")
}

pub fn live_host(pid: i32, born: u64) -> Option<&'static str> {
    let mut b = bsd_info(pid)?;
    if start(&b) != born {
        return None;
    }
    for _ in 0..32 {
        let parent = bsd_info(b.pbi_ppid as i32)?;
        if start(&parent) > start(&b) {
            return None;
        }
        match process_name(&parent, &mut [0; 32]) {
            "rex" | "rex server" => return Some("Rex"),
            "herdr-core" => return Some("Herdr"),
            _ => b = parent,
        }
    }
    None
}

pub fn folder(pid: i32, born: u64) -> Option<String> {
    let mut info: libc::proc_vnodepathinfo = unsafe { zeroed() };
    let size = size_of::<libc::proc_vnodepathinfo>() as i32;
    if unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            from_mut(&mut info).cast(),
            size,
        )
    } != size
        || start(&bsd_info(pid)?) != born
    {
        return None;
    }
    let path = info.pvi_cdir.vip_path.as_flattened();
    let end = path.iter().position(|&c| c == 0)?;
    let bytes: Vec<_> = path[..end].iter().map(|&c| c as u8).collect();
    let dir = std::path::Path::new(std::str::from_utf8(&bytes).ok()?);
    if std::env::home_dir().as_deref() == Some(dir) {
        return Some("~".into());
    }
    if dir == std::path::Path::new("/") {
        return Some("/".into());
    }
    dir.file_name()?.to_str().map(str::to_owned)
}

fn list() -> Result<HashMap<i32, Process>> {
    let size = unsafe { libc::proc_listallpids(null_mut(), 0) };
    ensure!(size > 0, "macOS process list unavailable");
    let mut pids = vec![0i32; size as usize + 128];
    for _ in 0..4 {
        let count =
            unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) };
        ensure!(count > 0, "empty process list");
        if count as usize >= pids.len() {
            pids.resize(pids.len() * 2, 0);
            continue;
        }
        let mut procs = HashMap::with_capacity(count as usize);
        for &pid in &pids[..count as usize] {
            let Some(b) = bsd_info(pid) else { continue };
            let mut buf = [0; 32];
            let name = process_name(&b, &mut buf);
            let mut family = labels::family(name);
            if name.split('.').count() == 3
                && name
                    .split('.')
                    .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                && path_ends(pid, format!("/claude/versions/{name}").as_bytes())
            {
                family = Some("Claude")
            }
            let app = if name == "orca" && path_ends(pid, b"/Orca.app/Contents/MacOS/Orca") {
                Some("Orca")
            } else {
                labels::workspace(name)
            };
            let label = family
                .or_else(|| labels::helper(name))
                .unwrap_or("Other process");
            procs.insert(
                pid,
                Process {
                    pid,
                    parent: b.pbi_ppid as i32,
                    start: start(&b),
                    family,
                    label,
                    app,
                    terminal_agent: b.e_tdev != u32::MAX
                        && !(family == Some("Codex")
                            && (name == "codex-app-server" || codex_service(pid))),
                },
            );
        }
        return Ok(procs);
    }
    bail!("process list changed too quickly")
}
struct Metrics {
    ticks: u64,
    rss: u64,
    foot: Option<u64>,
}
fn metrics(p: &Process) -> Option<Metrics> {
    // Darwin writes rusage_info_v2 for flavor 2. Revalidate identity after both reads.
    unsafe {
        let mut u: libc::rusage_info_v2 = zeroed();
        let foot = (libc::proc_pid_rusage(p.pid, libc::RUSAGE_INFO_V2, from_mut(&mut u).cast())
            == 0)
            .then_some(u.ri_phys_footprint);
        let mut a: libc::proc_taskallinfo = zeroed();
        let n = size_of::<libc::proc_taskallinfo>() as i32;
        if libc::proc_pidinfo(
            p.pid,
            libc::PROC_PIDTASKALLINFO,
            0,
            from_mut(&mut a).cast(),
            n,
        ) != n
            || a.pbsd.pbi_pid != p.pid as u32
            || a.pbsd.pbi_ppid != p.parent as u32
            || start(&a.pbsd) != p.start
        {
            return None;
        }
        Some(Metrics {
            ticks: a.ptinfo.pti_total_user + a.ptinfo.pti_total_system,
            rss: a.ptinfo.pti_resident_size,
            foot,
        })
    }
}
fn sysctl<T>(key: &CStr, mut out: T) -> Option<T> {
    let mut size = size_of::<T>();
    let ok = unsafe {
        libc::sysctlbyname(
            key.as_ptr(),
            from_mut(&mut out).cast(),
            &mut size,
            null_mut(),
            0,
        )
    };
    (ok == 0 && size == size_of::<T>()).then_some(out)
}
#[derive(Default)]
struct Memory {
    cpu: Option<[u32; 4]>,
    vm: Option<(Instant, [u64; 4])>,
}
impl Memory {
    fn sample(&mut self, port: u32) -> Host {
        let mut h = Host {
            ram: sysctl(c"hw.memsize", 0u64),
            swap: sysctl(c"vm.swapusage", unsafe { zeroed::<libc::xsw_usage>() })
                .map(|v| v.xsu_used),
            pressure: match sysctl(c"kern.memorystatus_vm_pressure_level", 0i32) {
                Some(1) => Some("Normal"),
                Some(2) => Some("Warning"),
                Some(4) => Some("Critical"),
                _ => None,
            }
            .map(str::to_owned),
            ..Host::default()
        };
        let mut ticks = [0u32; 4];
        let mut n = 4;
        if unsafe {
            libc::host_statistics(
                port,
                libc::HOST_CPU_LOAD_INFO,
                ticks.as_mut_ptr().cast(),
                &mut n,
            )
        } == 0
            && let Some(old) = self.cpu.replace(ticks)
        {
            let changes: [u64; 4] = std::array::from_fn(|i| ticks[i].wrapping_sub(old[i]) as u64);
            let total: u64 = changes.iter().sum();
            if total > 0 {
                h.cpu = Some(100. * (total - changes[2]) as f64 / total as f64)
            }
        }
        let mut vm: libc::vm_statistics64 = unsafe { zeroed() };
        let mut n = libc::HOST_VM_INFO64_COUNT;
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if page > 0
            && unsafe {
                libc::host_statistics64(
                    port,
                    libc::HOST_VM_INFO64,
                    from_mut(&mut vm).cast(),
                    &mut n,
                )
            } == 0
            && n as usize * 4
                >= std::mem::offset_of!(libc::vm_statistics64, compressor_page_count) + 4
        {
            h.compressed = Some(vm.compressor_page_count as u64 * page as u64);
            let vals = [vm.swapins, vm.swapouts, vm.compressions, vm.decompressions];
            let now = Instant::now();
            if let Some((at, prev)) = self.vm.replace((now, vals)) {
                let seconds = now.duration_since(at).as_secs_f64();
                let rate = |i: usize| {
                    vals[i]
                        .checked_sub(prev[i])
                        .map(|v| (v as f64 * page as f64 / seconds) as u64)
                };
                h.incoming = rate(0);
                h.out = rate(1);
                h.compress = rate(2);
                h.decompress = rate(3)
            }
        }
        h
    }
}
const GRACE: f64 = 300.;

#[derive(Clone, Copy)]
struct Ownership {
    owner: Key,
    label: &'static str,
    since: Option<f64>,
}

// Daemons and desktop app servers have no controlling terminal. A shell
// between the harness and multiplexer can exit while the server stays up.
fn terminal_owner(p: &Process, ps: &HashMap<i32, Process>) -> Option<Ownership> {
    if !p.terminal_agent || p.parent <= 1 {
        return None;
    }
    let direct = ps.get(&p.parent)?;
    let mut child = p;
    for _ in 0..32 {
        let parent = ps.get(&child.parent)?;
        if parent.start > child.start || parent.pid <= 1 {
            return None;
        }
        if parent.app.is_some() || parent.family.is_some() {
            return Some(Ownership {
                owner: direct.key(),
                label: direct.app.or(direct.family).unwrap_or(direct.label),
                since: None,
            });
        }
        child = parent;
    }
    None
}

impl Ownership {
    fn detached(mut self, ps: &HashMap<i32, Process>, ts: f64) -> Option<Self> {
        if ps.get(&self.owner.0).is_some_and(|p| p.key() == self.owner) {
            return None;
        }
        self.since.get_or_insert(ts);
        Some(self)
    }
    fn alert(self, ts: f64) -> Option<Orphan> {
        let since = self.since?;
        (ts - since >= GRACE).then(|| Orphan {
            owner: self.label.into(),
            owner_pid: self.owner.0,
            since,
        })
    }
}

#[derive(Default)]
struct Tracker {
    previous: HashMap<Key, (Instant, u64)>,
    owners: HashMap<Key, Ownership>,
}
impl Tracker {
    fn track(
        &mut self,
        ps: &HashMap<i32, Process>,
        scale: f64,
        ts: f64,
        read: impl Fn(&Process) -> Option<Metrics>,
    ) -> (Vec<Row>, BTreeMap<String, App>) {
        let mut apps = BTreeMap::<String, App>::new();
        let mut children = HashMap::<i32, Vec<&Process>>::new();
        let (mut roots, mut detached) = (vec![], vec![]);
        for p in ps.values() {
            if let Some(name) = p.app {
                let v = apps.entry(name.into()).or_default();
                if let Some(bytes) = read(p).and_then(|m| m.foot) {
                    v.bytes += bytes;
                    v.count += 1
                } else {
                    v.missing += 1
                }
            } else if p.family.is_some() {
                roots.push(p)
            } else {
                if ps
                    .get(&p.parent)
                    .is_some_and(|a| a.pid != p.pid && a.start <= p.start)
                {
                    children.entry(p.parent).or_default().push(p)
                }
                if self.previous.contains_key(&p.key()) || p.label.contains("MCP") {
                    detached.push(p)
                }
            }
        }
        detached.sort_by_key(|p| p.start);
        let mut rows = vec![];
        let mut seen = HashSet::new();
        let mut current = HashMap::new();
        let mut owners = HashMap::new();
        for root in roots.into_iter().chain(detached) {
            let mut pending = vec![(root, String::new())];
            while let Some((p, mut parent)) = pending.pop() {
                if !seen.insert(p.pid) {
                    continue;
                }
                if let Some(m) = read(p) {
                    let at = Instant::now();
                    let cpu = self.previous.get(&p.key()).and_then(|(t, ticks)| {
                        let dt = at.duration_since(*t).as_secs_f64();
                        Some(100. * m.ticks.checked_sub(*ticks)? as f64 * scale / dt)
                    });
                    current.insert(p.key(), (at, m.ticks));
                    let ownership = if let Some(label) = root.family.filter(|_| p.pid != root.pid) {
                        Some(Ownership {
                            owner: root.key(),
                            label,
                            since: None,
                        })
                    } else if root.parent == 1 {
                        self.owners
                            .get(&p.key())
                            .and_then(|link| link.detached(ps, ts))
                    } else if p.family.is_some() {
                        terminal_owner(p, ps)
                    } else {
                        None
                    };
                    if let Some(link) = ownership {
                        owners.insert(p.key(), link);
                    }
                    // Keep known detached helpers in totals even during the grace period.
                    let family = root.family.unwrap_or(if ownership.is_some() {
                        DETACHED
                    } else {
                        UNKNOWN
                    });
                    rows.push(Row {
                        id: p.id(),
                        pid: p.pid,
                        parent,
                        root: root.id(),
                        family: family.into(),
                        orphan: ownership.and_then(|link| link.alert(ts)),
                        name: p.label.into(),
                        cpu,
                        rss: m.rss,
                        footprint: m.foot,
                    });
                    parent = p.id();
                } else if p.pid == root.pid {
                    continue;
                }
                if let Some(next) = children.get(&p.pid) {
                    pending.extend(next.iter().map(|&c| (c, parent.clone())))
                }
            }
        }
        self.owners = owners;
        self.previous = current;
        (rows, apps)
    }
}
pub struct Sampler {
    tracker: Tracker,
    mem: Memory,
    port: u32,
    scale: f64,
}
impl Sampler {
    pub fn new() -> Result<Self> {
        let mut base = unsafe { zeroed::<mach2::mach_time::mach_timebase_info>() };
        ensure!(
            unsafe { mach2::mach_time::mach_timebase_info(&mut base) } == 0 && base.denom != 0,
            "Mach timebase unavailable"
        );
        Ok(Self {
            tracker: Tracker::default(),
            mem: Memory::default(),
            port: unsafe { mach2::mach_init::mach_host_self() },
            scale: base.numer as f64 / base.denom as f64 / 1e9,
        })
    }
    pub fn sample(&mut self) -> Result<Sample> {
        let ts = store::now();
        let (rows, workspaces) = self.tracker.track(&list()?, self.scale, ts, metrics);
        Ok(Sample {
            ts,
            rows,
            orphan_tracking: true,
            workspaces,
            step: STEP,
            host: self.mem.sample(self.port),
            gpu: gpu::percent(),
            ..Sample::default()
        })
    }
}
impl Drop for Sampler {
    fn drop(&mut self) {
        unsafe {
            mach2::mach_port::mach_port_deallocate(mach2::traps::mach_task_self(), self.port);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn process(pid: i32, parent: i32, name: &str) -> Process {
        let family = labels::family(name);
        Process {
            pid,
            parent,
            start: pid as u64,
            family,
            label: family
                .or_else(|| labels::helper(name))
                .unwrap_or("Other process"),
            app: labels::workspace(name),
            terminal_agent: true,
        }
    }
    fn snapshot(t: &mut Tracker, ps: &HashMap<i32, Process>, ts: f64) -> Sample {
        let (rows, workspaces) = t.track(ps, 1., ts, |_| {
            Some(Metrics {
                ticks: 1,
                rss: 4,
                foot: Some(3),
            })
        });
        Sample {
            ts,
            rows,
            workspaces,
            orphan_tracking: true,
            ..Default::default()
        }
    }
    #[test]
    fn orphan_grace_identity_and_accounting() {
        let mut t = Tracker::default();
        let mut ps = HashMap::from([
            (10, process(10, 1, "rex")),
            (11, process(11, 10, "codex")),
            (12, process(12, 11, "playwright-mcp")),
            (13, process(13, 12, "node")),
            (14, process(14, 1, "playwright-mcp")),
            (15, process(15, 1, "node")),
            (16, process(16, 10, "claude")),
            (17, process(17, 10, "codex")),
        ]);
        ps.get_mut(&17).unwrap().terminal_agent = false;
        assert!(snapshot(&mut t, &ps, 0.).orphans().is_empty());
        ps.remove(&10);
        ps.remove(&11);
        for pid in [12, 16, 17] {
            ps.get_mut(&pid).unwrap().parent = 1;
        }
        let grace = snapshot(&mut t, &ps, 10.);
        assert_eq!(grace.groups(&[])[crate::model::ALL].count, 4);
        assert!(snapshot(&mut t, &ps, 309.).orphans().is_empty());
        let flagged = snapshot(&mut t, &ps, 310.);
        let alerts = flagged.orphans();
        assert_eq!(
            alerts
                .iter()
                .map(|(r, a)| (r.pid, a.owner.as_str(), a.owner_pid))
                .collect::<Vec<_>>(),
            [(12, "Codex", 11), (13, "Codex", 11), (16, "Rex", 10)]
        );
        assert!(alerts.iter().all(|(_, a)| a.since == 10.));
        let groups = flagged.groups(&[]);
        assert_eq!(groups[DETACHED].count, 2);
        assert_eq!(groups[crate::model::ALL].foot, 12);
        assert_eq!(flagged.reading().metrics["foot"][crate::model::ALL].2, 12.);
        assert!(!flagged.rows.iter().any(|r| r.pid == 15));
        ps.get_mut(&12).unwrap().start = 88;
        ps.remove(&13);
        ps.remove(&16);
        assert!(snapshot(&mut t, &ps, 320.).orphans().is_empty());
        assert!(t.owners.is_empty());
    }
    #[test]
    fn reattachment_resets_grace_and_reused_owner_pid_does_not_mask_loss() {
        let mut t = Tracker::default();
        let mut ps = HashMap::from([
            (20, process(20, 1, "codex")),
            (21, process(21, 20, "node_repl")),
        ]);
        snapshot(&mut t, &ps, 0.);
        ps.get_mut(&21).unwrap().parent = 1;
        assert!(snapshot(&mut t, &ps, 5.).orphans().is_empty());
        ps.get_mut(&21).unwrap().parent = 20;
        snapshot(&mut t, &ps, 10.);
        ps.get_mut(&20).unwrap().start = 99;
        ps.get_mut(&21).unwrap().parent = 1;
        snapshot(&mut t, &ps, 20.);
        assert_eq!(snapshot(&mut t, &ps, 320.).orphans().len(), 1);
        ps.insert(19, process(19, 1, "claude"));
        ps.get_mut(&21).unwrap().parent = 19;
        assert!(snapshot(&mut t, &ps, 330.).orphans().is_empty());
        ps.remove(&19);
        ps.get_mut(&21).unwrap().parent = 1;
        assert!(snapshot(&mut t, &ps, 340.).orphans().is_empty());
        let s = snapshot(&mut t, &ps, 640.);
        assert_eq!(s.orphans()[0].1.owner, "Claude");
        assert!(
            snapshot(&mut Tracker::default(), &ps, 650.)
                .orphans()
                .is_empty()
        );
    }
    #[test]
    fn nested_and_detached() {
        let mut t = Tracker::default();
        let mut ps = HashMap::new();
        for (pid, parent, name) in [
            (1, 0, "rex"),
            (2, 1, "codex"),
            (3, 2, "node_repl"),
            (4, 2, "claude"),
            (5, 4, "ruby"),
            (6, 1, "node"),
            (7, 1, "playwright-mcp"),
            (8, 2, "codex-code-mode-host"),
            (9, 1, "opencode"),
        ] {
            ps.insert(
                pid,
                Process {
                    pid,
                    parent,
                    start: pid as _,
                    family: labels::family(name),
                    label: labels::helper(name).unwrap_or("Other process"),
                    app: labels::workspace(name),
                    terminal_agent: true,
                },
            );
        }
        let read = |_: &Process| {
            Some(Metrics {
                ticks: 1,
                rss: 2,
                foot: Some(3),
            })
        };
        let (rows, apps) = t.track(&ps, 1., 10., read);
        assert_eq!(rows.len(), 7);
        assert_eq!(apps["Rex"].bytes, 3);
        for (name, f) in [
            ("Node REPL", "Codex"),
            ("Ruby", "Claude"),
            ("Codex code mode", "Codex"),
            ("Playwright MCP", UNKNOWN),
        ] {
            assert!(rows.iter().any(|r| r.name == name && r.family == f))
        }
        ps.remove(&2);
        assert!(
            t.track(&ps, 1., 10., read)
                .0
                .iter()
                .any(|r| r.pid == 3 && r.family == UNKNOWN)
        );
        ps.get_mut(&3).unwrap().start = 99;
        assert!(!t.track(&ps, 1., 10., read).0.iter().any(|r| r.pid == 3));
    }
    #[test]
    #[ignore = "requires live macOS counters"]
    fn native() {
        let mut s = Sampler::new().unwrap();
        let a = s.sample().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(250));
        let b = s.sample().unwrap();
        assert!(b.host.cpu.is_some() && b.host.compressed.is_some() && b.host.compress.is_some());
        assert!(b.host.ram.is_some() && b.host.swap.is_some() && b.host.pressure.is_some());
        println!(
            "GPU available {}. Rows {}. Footprint available {}. CPU deltas {}.",
            a.gpu.is_some(),
            a.rows.len(),
            a.rows.iter().filter(|r| r.footprint.is_some()).count(),
            b.rows.iter().filter(|r| r.cpu.is_some()).count()
        );
    }
    #[test]
    #[ignore = "creates a short-lived shell and observes its child reparented on macOS"]
    fn native_reparenting() {
        use std::{
            io::{BufRead, BufReader},
            process::{Command, Stdio},
        };
        let mut parent = Command::new("/bin/sh")
            .args(["-c", "/bin/sleep 4 & echo $!; read line"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let owner = parent.id() as i32;
        let mut line = String::new();
        BufReader::new(parent.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let child = line.trim().parse::<i32>().unwrap();
        let fixture = || {
            let mut ps = list().unwrap();
            ps.retain(|pid, _| *pid == child || *pid == owner);
            // Assign fixed labels only inside this test. The kernel provides both identities.
            if let Some(p) = ps.get_mut(&owner) {
                p.family = Some("Codex");
                p.label = "Codex";
            }
            ps.get_mut(&child).unwrap().label = "Playwright MCP";
            ps
        };
        let mut tracker = Tracker::default();
        let before = fixture();
        assert_eq!(before[&child].parent, owner);
        tracker.track(&before, 1., 0., metrics);
        drop(parent.stdin.take());
        parent.wait().unwrap();
        let after = fixture();
        assert_eq!(after[&child].parent, 1);
        let (grace, _) = tracker.track(&after, 1., 10., metrics);
        assert!(grace[0].orphan.is_none());
        let (flagged, _) = tracker.track(&after, 1., 310., metrics);
        assert_eq!(flagged[0].orphan.as_ref().unwrap().owner_pid, owner);
    }
}
