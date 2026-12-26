use crate::model::{ALL, Sample, compact};
use anyhow::{Result, ensure};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const DAY: f64 = 86400.;
pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}
fn private(path: &Path, dir: bool) -> Result<()> {
    let m = path.symlink_metadata()?;
    ensure!(
        (if dir {
            m.is_dir()
        } else {
            m.is_file() && m.nlink() == 1
        }) && m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o077 == 0,
        "unsafe history permissions"
    );
    Ok(())
}
pub fn prepare(home: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(home)?;
    private(home, true)
}
fn file(path: &Path) -> Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(path)?;
    private(path, false)?;
    Ok(f)
}
pub fn lock(home: &Path) -> Result<File> {
    let f = file(&home.join("collector.lock"))?;
    ensure!(f.try_lock().is_ok(), "Collector already running.");
    Ok(f)
}
fn decode(data: &[u8]) -> Result<Sample> {
    let mut out = Vec::new();
    ZlibDecoder::new(data)
        .take(64 * 1024 * 1024)
        .read_to_end(&mut out)?;
    Ok(serde_json::from_slice(&out)?)
}
pub struct Store(pub Connection);
impl Store {
    pub fn open(home: &Path) -> Result<Self> {
        let path = home.join("history.sqlite3");
        file(&path)?;
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA max_page_count=262144;
CREATE TABLE IF NOT EXISTS samples(t REAL PRIMARY KEY,data BLOB,cpu REAL) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS preview ON samples(t,cpu)",
        )?;
        Ok(Self(db))
    }
    pub fn tiers(&self) -> Result<()> {
        if !self.0.column_exists(None, "samples", "step")? {
            self.0
                .execute_batch("ALTER TABLE samples ADD COLUMN step INTEGER NOT NULL DEFAULT 5")?
        }
        self.0
            .execute_batch("CREATE INDEX IF NOT EXISTS age ON samples(step,t)")?;
        Ok(())
    }
    fn insert(db: &Connection, s: &Sample) -> Result<()> {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
        serde_json::to_writer(&mut z, s)?;
        let cpu = match &s.summary {
            Some(m) => m.metrics["cpu"].get(ALL).map_or(0., |p| p.2),
            None => s.rows.iter().filter_map(|r| r.cpu).sum(),
        };
        db.execute(
            "INSERT INTO samples(t,data,cpu,step) VALUES (?,?,?,?)",
            params![s.ts, z.finish()?, cpu, s.step],
        )?;
        Ok(())
    }
    fn reduce(db: &Connection, cut: f64, step: u32) -> Result<()> {
        let width = step as f64;
        let until = (cut / width).floor() * width;
        let sql = if step == 60 {
            "SELECT min(t) FROM samples WHERE step IN (5,10) AND t<?"
        } else {
            "SELECT min(t) FROM samples WHERE step=60 AND t<?"
        };
        let first: Option<f64> = db.query_row(sql, [until], |r| r.get(0))?;
        let Some(t) = first else { return Ok(()) };
        let start = (t / width).floor() * width;
        let end = start + width;
        if step == 300
            && db.query_row(
                "SELECT EXISTS(SELECT 1 FROM samples WHERE step IN (5,10) AND t<?)",
                [end],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Ok(());
        }
        let mut items = Vec::new();
        {
            let mut q = db.prepare("SELECT data FROM samples WHERE t>=? AND t<? ORDER BY t")?;
            let mut rows = q.query([start, end])?;
            while let Some(r) = rows.next()? {
                items.push(decode(r.get_ref(0)?.as_blob()?)?)
            }
        }
        let merged = compact(items, step)?;
        db.execute("DELETE FROM samples WHERE t>=? AND t<?", [start, end])?;
        Self::insert(db, &merged)
    }
    pub fn append(&mut self, s: &Sample) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM samples WHERE t<?", [s.ts - 30. * DAY])?;
        Self::reduce(&tx, s.ts - DAY, 60)?;
        Self::reduce(&tx, s.ts - 7. * DAY, 300)?;
        let pages = |sql| tx.query_row(sql, [], |r| r.get::<_, usize>(0));
        if pages("PRAGMA page_count")? > 258000 && pages("PRAGMA freelist_count")? < 2000 {
            tx.execute(
                "DELETE FROM samples WHERE t IN (SELECT t FROM samples ORDER BY t LIMIT 512)",
                [],
            )?;
        }
        Self::insert(&tx, s)?;
        tx.commit()?;
        Ok(())
    }
    pub fn latest(&self) -> Result<Option<f64>> {
        Ok(self
            .0
            .query_row(
                "SELECT t FROM samples WHERE t>=? ORDER BY t DESC LIMIT 1",
                [now() - 30. * DAY],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn load(&self, end: f64, seconds: f64) -> Result<Vec<Sample>> {
        let start = (end - seconds).max(now() - 30. * DAY);
        let sql = if seconds <= 1800. {
            "SELECT data FROM samples WHERE t BETWEEN ?1 AND ?2 ORDER BY t"
        } else {
            "SELECT data FROM samples WHERE t IN (SELECT t FROM (SELECT t,max(cpu) FROM samples WHERE t BETWEEN ?1 AND ?2 GROUP BY CAST((t-?1)/?3 AS INTEGER)) UNION SELECT max(t) FROM samples WHERE t BETWEEN ?1 AND ?2) ORDER BY t"
        };
        let mut q = self.0.prepare(sql)?;
        let mut rows = if seconds <= 1800. {
            q.query([start, end])?
        } else {
            q.query([start, end, seconds / 360.])?
        };
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            out.push(decode(r.get_ref(0)?.as_blob()?)?)
        }
        Ok(out)
    }
    pub fn batch(&self, after: f64, end: f64) -> Result<Vec<Sample>> {
        let mut q = self
            .0
            .prepare("SELECT data FROM samples WHERE t>? AND t<=? ORDER BY t LIMIT 16")?;
        let blobs = q
            .query_map([after, end], |r| r.get::<_, Vec<u8>>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(q);
        blobs.iter().map(|v| decode(v)).collect()
    }
}
