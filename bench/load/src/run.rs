use std::{
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    str::FromStr,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use tokio::{
    net::UdpSocket,
    task::JoinSet,
    time::{Instant, sleep, sleep_until, timeout},
};

use crate::{Result, packet};

const TIMEOUT: Duration = Duration::from_secs(2);
const CACHED_NAMES: u64 = 1000;
const OPEN_SOCKETS: u64 = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Workload {
    Cached,
    Blocked,
    Upstream,
    Mixed,
}

impl FromStr for Workload {
    type Err = ();

    fn from_str(value: &str) -> std::result::Result<Self, ()> {
        match value {
            "cached" => Ok(Self::Cached),
            "blocked" => Ok(Self::Blocked),
            "upstream" => Ok(Self::Upstream),
            "mixed" => Ok(Self::Mixed),
            _ => Err(()),
        }
    }
}

pub enum Mode {
    Closed { clients: u64, total: u64 },
    Open { rate: u64 },
}

pub struct Plan {
    pub server: SocketAddr,
    pub workload: Workload,
    pub blocked: Vec<String>,
    pub duration: Duration,
    pub mode: Mode,
}

struct Names {
    workload: Workload,
    blocked: Vec<String>,
    run: u64,
}

struct Question {
    name: String,
    blocked: bool,
}

impl Names {
    fn nth(&self, worker: u64, n: u64) -> Question {
        let workload = match self.workload {
            Workload::Mixed => match n % 10 {
                0 => Workload::Upstream,
                1..=3 => Workload::Blocked,
                _ => Workload::Cached,
            },
            workload => workload,
        };
        let spread = worker.wrapping_mul(7919).wrapping_add(n.wrapping_mul(31));
        let name = match workload {
            Workload::Blocked => self.blocked[spread as usize % self.blocked.len()].clone(),
            Workload::Cached => cached_name(spread % CACHED_NAMES),
            _ => format!("u{n}-{worker}-{:x}.upstream.example", self.run),
        };
        Question {
            name,
            blocked: workload == Workload::Blocked,
        }
    }
}

fn cached_name(n: u64) -> String {
    format!("h{n}.cached.example")
}

#[derive(Default)]
struct Tally {
    latencies: Vec<u32>,
    send_lags: Vec<u32>,
    sent: u64,
    wrong: u64,
    id_mismatches: u64,
}

impl Tally {
    fn record(&mut self, elapsed: Duration, response: &[u8], blocked: bool, id: u16) {
        self.latencies.push(elapsed.as_micros() as u32);
        self.wrong += u64::from(!packet::is_expected(response, blocked));
        self.id_mismatches += u64::from(packet::id(response) != Some(id));
    }

    fn merge(&mut self, other: Self) {
        self.latencies.extend(other.latencies);
        self.send_lags.extend(other.send_lags);
        self.sent += other.sent;
        self.wrong += other.wrong;
        self.id_mismatches += other.id_mismatches;
    }

    fn report(mut self, elapsed: Duration) -> Value {
        self.latencies.sort_unstable();
        self.send_lags.sort_unstable();
        let percentile = |p| percentile(&self.latencies, p);
        let answered = self.latencies.len() as u64;
        json!({
            "sent": self.sent,
            "answered": answered,
            "lost": self.sent - answered,
            "wrong": self.wrong,
            "idMismatches": self.id_mismatches,
            "qps": answered as f64 / elapsed.as_secs_f64(),
            "latencyUs": {
                "p50": percentile(0.5),
                "p95": percentile(0.95),
                "p99": percentile(0.99),
                "p999": percentile(0.999),
                "max": percentile(1.0),
            },
            "sendLagP99Us": self::percentile(&self.send_lags, 0.99),
        })
    }
}

fn percentile(sorted: &[u32], p: f64) -> Option<u32> {
    let last = sorted.len().checked_sub(1)?;
    Some(sorted[(last as f64 * p).round() as usize])
}

pub async fn run(plan: Plan) -> Result<Value> {
    let warm_up_queries = match plan.workload {
        Workload::Cached | Workload::Mixed => warm_up(plan.server).await?,
        Workload::Blocked | Workload::Upstream => 0,
    };
    let names = Arc::new(Names {
        workload: plan.workload,
        blocked: plan.blocked,
        run: SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64,
    });
    let start = Instant::now();
    let end = start + plan.duration;
    let mut workers = JoinSet::new();
    match plan.mode {
        Mode::Closed { clients, total } => {
            let budget = total / clients;
            for worker in 0..clients {
                workers.spawn(ask_in_turn(plan.server, names.clone(), worker, budget, end));
            }
        }
        Mode::Open { rate } => {
            for worker in 0..OPEN_SOCKETS {
                let names = names.clone();
                workers.spawn(ask_at_rate(plan.server, names, worker, rate, start, end));
            }
        }
    }
    let mut total = Tally::default();
    while let Some(tally) = workers.join_next().await {
        total.merge(tally??);
    }
    let elapsed = match plan.mode {
        Mode::Closed { .. } => start.elapsed(),
        Mode::Open { .. } => plan.duration,
    };
    let mut report = total.report(elapsed);
    report["warmUp"] = warm_up_queries.into();
    Ok(report)
}

async fn connect(server: SocketAddr) -> Result<UdpSocket> {
    let socket = UdpSocket::bind("0.0.0.0:0").await?;
    socket.connect(server).await?;
    Ok(socket)
}

async fn warm_up(server: SocketAddr) -> Result<u64> {
    let socket = connect(server).await?;
    let mut buffer = [0; 2048];
    let mut sent = 0;
    for n in 0..CACHED_NAMES {
        let query = packet::query(n as u16, &cached_name(n));
        loop {
            socket.send(&query).await?;
            sent += 1;
            if let Ok(Ok(len)) = timeout(TIMEOUT, socket.recv(&mut buffer)).await
                && packet::question(&buffer[..len]) == packet::question(&query)
            {
                break;
            }
        }
    }
    Ok(sent)
}

async fn ask_in_turn(
    server: SocketAddr,
    names: Arc<Names>,
    worker: u64,
    budget: u64,
    end: Instant,
) -> Result<Tally> {
    let mut socket = connect(server).await?;
    let mut buffer = [0; 2048];
    let mut tally = Tally::default();
    while tally.sent < budget && Instant::now() < end {
        let question = names.nth(worker, tally.sent);
        let id = tally.sent as u16;
        let query = packet::query(id, &question.name);
        let started = Instant::now();
        socket.send(&query).await?;
        tally.sent += 1;
        match timeout(TIMEOUT, socket.recv(&mut buffer)).await {
            Ok(Ok(len)) => tally.record(started.elapsed(), &buffer[..len], question.blocked, id),
            _ => socket = connect(server).await?,
        }
    }
    Ok(tally)
}

struct Waiting {
    sent: Instant,
    blocked: bool,
    id: u16,
}

type Pending = Mutex<HashMap<Box<[u8]>, VecDeque<Waiting>>>;

async fn ask_at_rate(
    server: SocketAddr,
    names: Arc<Names>,
    worker: u64,
    rate: u64,
    start: Instant,
    end: Instant,
) -> Result<Tally> {
    let socket = Arc::new(connect(server).await?);
    let pending = Arc::new(Pending::default());
    let receiver = tokio::spawn(receive(socket.clone(), pending.clone(), end + TIMEOUT));
    let gap = Duration::from_secs_f64(OPEN_SOCKETS as f64 / rate as f64);
    let mut due = start + gap.mul_f64(worker as f64 / OPEN_SOCKETS as f64);
    let mut sent = 0;
    let mut send_lags = Vec::new();
    while due < end {
        while due <= Instant::now() && due < end {
            let question = names.nth(worker, sent);
            let id = sent as u16;
            let query = packet::query(id, &question.name);
            let key = packet::question(&query).unwrap_or_default().into();
            let now = Instant::now();
            send_lags.push((now - due).as_micros() as u32);
            let waiting = Waiting {
                sent: now,
                blocked: question.blocked,
                id,
            };
            if let Ok(mut pending) = pending.lock() {
                pending.entry(key).or_default().push_back(waiting);
            }
            let _ = socket.send(&query).await;
            sent += 1;
            due += gap;
        }
        sleep_until(due).await;
    }
    sleep(TIMEOUT).await;
    let mut tally = receiver.await?;
    tally.sent = sent;
    tally.send_lags = send_lags;
    Ok(tally)
}

async fn receive(socket: Arc<UdpSocket>, pending: Arc<Pending>, end: Instant) -> Tally {
    let mut buffer = [0; 2048];
    let mut tally = Tally::default();
    while let Ok(received) = tokio::time::timeout_at(end, socket.recv(&mut buffer)).await {
        let Ok(len) = received else { continue };
        let response = &buffer[..len];
        let waiting = packet::question(response).and_then(|question| {
            let mut pending = pending.lock().ok()?;
            pending.get_mut(question)?.pop_front()
        });
        if let Some(waiting) = waiting {
            let elapsed = waiting.sent.elapsed();
            tally.record(elapsed, response, waiting.blocked, waiting.id);
        }
    }
    tally
}
