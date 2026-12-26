use crate::{
    gpu, labels,
    model::{App, Host, Row, STEP, Sample, UNKNOWN},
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
            let mut b: libc::proc_bsdinfo = unsafe { zeroed() };
            let n = size_of::<libc::proc_bsdinfo>() as i32;
            if pid <= 0
                || unsafe {
                    libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, from_mut(&mut b).cast(), n)
                } != n
                || b.pbi_pid != pid as u32
                || b.pbi_start_tvsec == 0
            {
                continue;
            }
            let mut name = [0u8; 32];
            let src: &[libc::c_char] = if b.pbi_name[0] == 0 {
                &b.pbi_comm
            } else {
                &b.pbi_name
            };
            for (dst, c) in name.iter_mut().zip(src) {
                *dst = (*c as u8).to_ascii_lowercase()
            }
            let name = std::str::from_utf8(name.split(|&x| x == 0).next().unwrap()).unwrap_or("");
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
#[derive(Default)]
struct Tracker {
    previous: HashMap<Key, (Instant, u64)>,
}
impl Tracker {
    fn track(
        &mut self,
        ps: &HashMap<i32, Process>,
        scale: f64,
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
                    rows.push(Row {
                        id: p.id(),
                        pid: p.pid,
                        parent,
                        root: root.id(),
                        family: root.family.unwrap_or(UNKNOWN).into(),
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
        let (rows, workspaces) = self.tracker.track(&list()?, self.scale, metrics);
        Ok(Sample {
            ts,
            rows,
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
        let (rows, apps) = t.track(&ps, 1., read);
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
            t.track(&ps, 1., read)
                .0
                .iter()
                .any(|r| r.pid == 3 && r.family == UNKNOWN)
        );
        ps.get_mut(&3).unwrap().start = 99;
        assert!(!t.track(&ps, 1., read).0.iter().any(|r| r.pid == 3));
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
}
