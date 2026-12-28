//! Query events on disk, between the DNS engine and the database.
//!
//! A journal is a sequence of append-only segment files. A position counts the
//! bytes since the journal began, across its segments, and a segment is named
//! after the position of its first byte. A segment is deleted once the database
//! holds all of it.
//!
//! Writes go through the page cache and are not synced one by one: they survive
//! a crash of the process, but a power cut can lose the last seconds.

use std::{
    collections::{HashMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use tracing::{error, warn};

use crate::{
    dns::QueryEvent,
    model::{DeviceActivity, LogBatch, NewQueryLog, QueryAction, Timestamp},
};

const MAGIC: [u8; 8] = *b"mydnslg1";
const SEGMENT_HEADER: usize = MAGIC.len() + size_of::<i64>();
const FRAME_HEADER: usize = 2 * size_of::<u32>();
const EXTENSION: &str = "journal";
/// A query takes about 40 bytes here and 170 in SQLite. The journal leaves that
/// room free, or its own size could keep it from ever being stored.
const DATABASE_GROWTH: u64 = 5;

const ACTIONS: [QueryAction; 3] = [
    QueryAction::Allowed,
    QueryAction::Blocked,
    QueryAction::Cached,
];
const ACTION: u8 = 0b11;
const LOGGED: u8 = 1 << 2;
const IPV6: u8 = 1 << 3;
const REASON: u8 = 1 << 4;
const UPSTREAM: u8 = 1 << 5;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Size after which a new segment starts.
    pub segment: u64,
    /// Size of all segments together. Must hold several of them, and several
    /// times what [`super::QueryQueue`] can pass on at once.
    pub total: u64,
    /// Space on the disk that is left to the database and the system.
    pub min_free: u64,
    /// How long a full journal waits for a database that reports errors before
    /// it loses rows.
    pub patience: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            segment: 8 << 20,
            total: 1 << 30,
            min_free: 64 << 20,
            patience: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AppendError {
    #[error("the journal reached its size limit")]
    Full,
    #[error("the disk is almost full")]
    DiskAlmostFull,
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Clone, Copy, Debug)]
struct Segment {
    start: u64,
    len: u64,
}

impl Segment {
    const fn data(self) -> u64 {
        self.start + SEGMENT_HEADER as u64
    }

    const fn end(self) -> u64 {
        self.start + self.len
    }
}

/// What the writer and the reader share. The writer owns the last segment, and
/// `len` only ever covers complete frames.
pub struct Journal {
    dir: PathBuf,
    id: i64,
    limits: Limits,
    reusable: AtomicU64,
    segments: Mutex<VecDeque<Segment>>,
}

impl Journal {
    /// Finds the segments that a previous run left.
    pub fn open(dir: PathBuf, limits: Limits) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        let mut segments = Vec::new();
        let mut id = None;
        let mut starts: Vec<u64> = fs::read_dir(&dir)?
            .filter_map(|entry| segment_start(&entry.ok()?.path()))
            .collect();
        starts.sort_unstable();
        for start in starts {
            let path = segment_path(&dir, start);
            let mut file = File::open(&path)?;
            let len = file.metadata()?.len();
            match read_header(&mut file) {
                Ok(found) if id.is_none_or(|id| id == found) => {
                    id = Some(found);
                    segments.push(Segment { start, len });
                }
                _ if len <= SEGMENT_HEADER as u64 => fs::remove_file(&path)?,
                _ => {
                    let kept = path.with_extension("damaged");
                    warn!(file = %kept.display(), len, "unreadable query log journal set aside");
                    fs::rename(&path, kept)?;
                }
            }
        }
        Ok(Self {
            dir,
            id: id.unwrap_or_else(rand::random),
            limits,
            reusable: AtomicU64::new(0),
            segments: Mutex::new(segments.into()),
        })
    }

    pub const fn id(&self) -> i64 {
        self.id
    }

    pub const fn limits(&self) -> Limits {
        self.limits
    }

    /// Tells how much the database can store without growing on this disk.
    pub fn set_reusable(&self, bytes: u64) {
        self.reusable.store(bytes, Relaxed);
    }

    /// Whether the disk keeps enough space once the database has stored `total`
    /// bytes of journal.
    fn has_space(&self, total: u64) -> io::Result<bool> {
        let free = free_space(&self.dir)?;
        let for_logs = free.saturating_add(self.reusable.load(Relaxed));
        let min_free = self.limits.min_free;
        Ok(free >= min_free / 2 && for_logs >= min_free + total * DATABASE_GROWTH)
    }

    /// Bytes after `position`.
    pub fn backlog(&self, position: u64) -> u64 {
        self.segments()
            .iter()
            .map(|segment| segment.end().saturating_sub(position.max(segment.data())))
            .sum()
    }

    fn segments(&self) -> MutexGuard<'_, VecDeque<Segment>> {
        self.segments.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether storing more logs will delete a segment.
    pub fn can_shrink(&self) -> bool {
        self.segments().len() > 1
    }

    /// Deletes the segments that end before `position`, except the last one: it
    /// holds the identity of the journal.
    fn delete_until(&self, position: u64) {
        loop {
            let first = {
                let mut segments = self.segments();
                match segments.front() {
                    Some(first) if segments.len() > 1 && first.end() <= position => {
                        segments.pop_front().map(|first| first.start)
                    }
                    _ => None,
                }
            };
            let Some(start) = first else { return };
            let path = segment_path(&self.dir, start);
            if let Err(err) = fs::remove_file(&path) {
                warn!(%err, file = %path.display(), "cannot delete a stored query log journal");
            }
        }
    }
}

#[cfg(unix)]
fn free_space(dir: &Path) -> io::Result<u64> {
    let disk = rustix::fs::statvfs(dir)?;
    Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
}

#[cfg(not(unix))]
fn free_space(_: &Path) -> io::Result<u64> {
    Ok(u64::MAX)
}

fn segment_path(dir: &Path, start: u64) -> PathBuf {
    dir.join(format!("{start:016x}.{EXTENSION}"))
}

fn segment_start(path: &Path) -> Option<u64> {
    if path.extension()? != EXTENSION {
        return None;
    }
    u64::from_str_radix(path.file_stem()?.to_str()?, 16).ok()
}

fn read_header(file: &mut File) -> io::Result<i64> {
    let mut magic = [0; MAGIC.len()];
    file.read_exact(&mut magic)?;
    if magic != MAGIC {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut id = [0; size_of::<i64>()];
    file.read_exact(&mut id)?;
    Ok(i64::from_le_bytes(id))
}

/// Events that are written and read back together.
pub struct Frame {
    bytes: Vec<u8>,
    logged: u64,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            bytes: vec![0; FRAME_HEADER],
            logged: 0,
        }
    }
}

impl Frame {
    pub fn clear(&mut self) {
        self.bytes.truncate(FRAME_HEADER);
        self.logged = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.len() == FRAME_HEADER
    }

    pub fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    /// How many of the events belong in the query log.
    pub const fn logged(&self) -> u64 {
        self.logged
    }

    pub fn push(&mut self, event: &QueryEvent) {
        self.logged += u64::from(event.logged);
        let out = &mut self.bytes;
        let action = ACTIONS.iter().position(|&action| action == event.action);
        let mut flags = action.unwrap_or_default() as u8;
        for (flag, set) in [
            (LOGGED, event.logged),
            (IPV6, event.client.is_ipv6()),
            (REASON, event.block_reason.is_some()),
            (UPSTREAM, event.upstream.is_some()),
        ] {
            flags |= if set { flag } else { 0 };
        }
        out.push(flags);
        out.extend(event.timestamp.as_millis().to_le_bytes());
        let response_time = u32::try_from(event.response_time_ms()).unwrap_or(u32::MAX);
        out.extend(response_time.to_le_bytes());
        out.extend(event.qtype.to_le_bytes());
        match event.client {
            IpAddr::V4(ip) => out.extend(ip.octets()),
            IpAddr::V6(ip) => out.extend(ip.octets()),
        }
        for text in [
            Some(event.domain.as_str()),
            event.block_reason,
            event.upstream.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            // Domains, reasons and addresses are far shorter than 64 KB.
            out.extend((text.len() as u16).to_le_bytes());
            out.extend(text.as_bytes());
        }
    }

    fn seal(&mut self) -> &[u8] {
        let (header, payload) = self.bytes.split_at_mut(FRAME_HEADER);
        header[..4].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        header[4..].copy_from_slice(&crc32fast::hash(payload).to_le_bytes());
        &self.bytes
    }
}

struct Record {
    log: NewQueryLog,
    logged: bool,
}

struct Payload<'a>(&'a [u8]);

impl Payload<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*bytes)
    }

    fn text(&mut self) -> Option<String> {
        let len = u16::from_le_bytes(self.bytes()?);
        let (text, rest) = self.0.split_at_checked(len.into())?;
        self.0 = rest;
        String::from_utf8(text.into()).ok()
    }

    fn record(&mut self) -> Option<Record> {
        let [flags] = self.bytes()?;
        let has = |flag| flags & flag != 0;
        let timestamp = Timestamp::from_millis(i64::from_le_bytes(self.bytes()?));
        let response_time_ms = u32::from_le_bytes(self.bytes()?).into();
        let qtype = u16::from_le_bytes(self.bytes()?);
        let client_ip = if has(IPV6) {
            Ipv6Addr::from(self.bytes::<16>()?).to_string()
        } else {
            Ipv4Addr::from(self.bytes::<4>()?).to_string()
        };
        let log = NewQueryLog {
            timestamp,
            client_ip,
            domain: self.text()?,
            qtype,
            action: *ACTIONS.get(usize::from(flags & ACTION))?,
            block_reason: if has(REASON) {
                Some(self.text()?)
            } else {
                None
            },
            response_time_ms,
            upstream: if has(UPSTREAM) {
                Some(self.text()?)
            } else {
                None
            },
        };
        let logged = has(LOGGED);
        Some(Record { log, logged })
    }
}

/// Appends frames. There must be only one per journal.
pub struct Writer {
    next: u64,
    active: Option<File>,
}

impl Writer {
    /// Always starts a new segment, because a crash can leave half a frame at
    /// the end of the last one. `stored` is the position in the database, which
    /// is ahead of the files when a power cut took their end.
    pub fn new(journal: &Journal, stored: u64) -> Self {
        let written = journal.segments().back().map_or(0, |last| last.end());
        Self {
            next: written.max(stored),
            active: None,
        }
    }

    /// Writes all of `frame` or nothing. `force` ignores the size limit.
    pub fn append(
        &mut self,
        journal: &Journal,
        frame: &mut Frame,
        force: bool,
    ) -> Result<(), AppendError> {
        let frame = frame.seal();
        let (total, active_len) = {
            let segments = journal.segments();
            let total: u64 = segments.iter().map(|segment| segment.len).sum();
            (total, segments.back().map_or(0, |last| last.len))
        };
        if !force && total + frame.len() as u64 > journal.limits.total {
            return Err(AppendError::Full);
        }
        if !force && !journal.has_space(total)? {
            return Err(AppendError::DiskAlmostFull);
        }
        if active_len >= journal.limits.segment {
            self.active = None;
        }
        let file = match &mut self.active {
            Some(file) => file,
            None => self.active.insert(create_segment(journal, self.next)?),
        };
        // The segment just created is the last one, so its length is re-read.
        let len = journal.segments().back().map_or(0, |last| last.len);
        if let Err(err) = file.write_all(frame) {
            // Remove a frame cut short by a full disk. Without that, leave the
            // segment: the reader stops at its last complete frame.
            if file.set_len(len).is_err() {
                self.active = None;
            }
            return Err(err.into());
        }
        let mut segments = journal.segments();
        if let Some(last) = segments.back_mut() {
            last.len += frame.len() as u64;
            self.next = last.end();
        }
        Ok(())
    }

    /// Forces the active segment to the disk.
    pub fn sync(&self) -> io::Result<()> {
        self.active.as_ref().map_or(Ok(()), File::sync_data)
    }
}

fn create_segment(journal: &Journal, start: u64) -> io::Result<File> {
    let path = segment_path(&journal.dir, start);
    let mut header = [0; SEGMENT_HEADER];
    header[..MAGIC.len()].copy_from_slice(&MAGIC);
    header[MAGIC.len()..].copy_from_slice(&journal.id.to_le_bytes());
    let mut file = OpenOptions::new()
        .append(true)
        .create_new(true)
        .open(&path)?;
    if let Err(err) = file.write_all(&header) {
        let _ = fs::remove_file(&path);
        return Err(err);
    }
    journal.segments().push_back(Segment {
        start,
        len: SEGMENT_HEADER as u64,
    });
    Ok(file)
}

/// Reads frames in order. Only [`Reader::commit`] moves it forward, so a batch
/// that could not be stored is read again.
pub struct Reader {
    position: u64,
    open: Option<(u64, File)>,
}

impl Reader {
    pub const fn new(stored: u64) -> Self {
        Self {
            position: stored,
            open: None,
        }
    }

    pub const fn position(&self) -> u64 {
        self.position
    }

    /// Everything before `position` was stored: the next read starts there.
    pub fn commit(&mut self, journal: &Journal, position: u64) {
        self.position = position;
        journal.delete_until(self.position);
    }

    /// Reads whole frames until there are `max` events. `None` when everything
    /// written so far was read.
    pub fn read(&mut self, journal: &Journal, max: usize) -> io::Result<Option<LogBatch>> {
        let mut position = self.position;
        let mut events = 0;
        let mut devices: HashMap<String, DeviceActivity> = HashMap::new();
        let mut batch = LogBatch {
            journal: journal.id,
            start: self.position as i64,
            ..LogBatch::default()
        };
        while events < max {
            let segment = {
                let segments = journal.segments();
                segments
                    .iter()
                    .copied()
                    .find(|segment| segment.end() > position.max(segment.data()))
            };
            let Some(segment) = segment else { break };
            position = position.max(segment.data());
            match self.frame(journal, segment, position)? {
                Some((records, end)) => {
                    events += records.len();
                    position = end;
                    for Record { log, logged } in records {
                        track_device(&mut devices, &log);
                        if logged {
                            batch.logs.push(log);
                        }
                    }
                }
                None => {
                    error!(
                        file = %segment_path(&journal.dir, segment.start).display(),
                        bytes = segment.end() - position,
                        "damaged end of a query log journal, its queries are lost"
                    );
                    position = segment.end();
                }
            }
        }
        if position == self.position {
            return Ok(None);
        }
        batch.end = position as i64;
        batch.devices = devices.into_values().collect();
        Ok(Some(batch))
    }

    /// The records of the frame at `position` and where it ends, or `None` if it
    /// is damaged.
    fn frame(
        &mut self,
        journal: &Journal,
        segment: Segment,
        position: u64,
    ) -> io::Result<Option<(Vec<Record>, u64)>> {
        let left = segment.end() - position;
        if left < FRAME_HEADER as u64 {
            return Ok(None);
        }
        let file = match &mut self.open {
            Some((start, file)) if *start == segment.start => file,
            _ => {
                let file = File::open(segment_path(&journal.dir, segment.start))?;
                &mut self.open.insert((segment.start, file)).1
            }
        };
        file.seek(SeekFrom::Start(position - segment.start))?;
        let mut word = [0; 4];
        file.read_exact(&mut word)?;
        let len = u32::from_le_bytes(word);
        file.read_exact(&mut word)?;
        let checksum = u32::from_le_bytes(word);
        if len == 0 || u64::from(len) > left - FRAME_HEADER as u64 {
            return Ok(None);
        }
        let mut payload = vec![0; len as usize];
        file.read_exact(&mut payload)?;
        if crc32fast::hash(&payload) != checksum {
            return Ok(None);
        }
        let mut payload = Payload(&payload);
        let mut records = Vec::new();
        while !payload.0.is_empty() {
            let Some(record) = payload.record() else {
                return Ok(None);
            };
            records.push(record);
        }
        Ok(Some((
            records,
            position + FRAME_HEADER as u64 + u64::from(len),
        )))
    }
}

fn track_device(devices: &mut HashMap<String, DeviceActivity>, log: &NewQueryLog) {
    let blocked = i64::from(log.action == QueryAction::Blocked);
    if let Some(device) = devices.get_mut(&log.client_ip) {
        device.last_seen = device.last_seen.max(log.timestamp);
        device.queries += 1;
        device.blocked += blocked;
        return;
    }
    let device = DeviceActivity {
        ip: log.client_ip.clone(),
        first_seen: log.timestamp,
        last_seen: log.timestamp,
        queries: 1,
        blocked,
    };
    devices.insert(log.client_ip.clone(), device);
}
