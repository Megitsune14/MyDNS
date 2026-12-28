use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use futures_util::{StreamExt, future::Either, stream::FuturesUnordered};
use smallvec::SmallVec;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpStream, UdpSocket},
    sync::oneshot,
    task::AbortHandle,
    time::{Duration, Instant, sleep, timeout},
};
use tracing::warn;

use super::wire::{self, PacketBuf, Query};

const TIMEOUT: Duration = Duration::from_secs(3);
/// How long an upstream has to answer before the next one is asked too. Most
/// answers take well under this, so it rarely costs a second query.
const HEAD_START: Duration = Duration::from_millis(300);
/// More than one, so that a single lost packet does not move queries to an
/// upstream that may answer differently.
const FAILURES_BEFORE_SKIP: u32 = 3;
const RETRY_INTERVAL: Duration = Duration::from_secs(30);
const SOCKETS_PER_UPSTREAM: usize = 4;
const MAX_UDP_RESPONSE: usize = 65_535;
const DNS_PORT: u16 = 53;

pub fn parse_address(upstream: &str) -> Option<SocketAddr> {
    let upstream = upstream.trim();
    match upstream.parse::<IpAddr>() {
        Ok(ip) => Some(SocketAddr::new(ip, DNS_PORT)),
        Err(_) => upstream.parse().ok(),
    }
}

#[derive(Clone)]
pub struct Resolved {
    pub response: Vec<u8>,
    pub upstream: Arc<str>,
}

type Followers = Mutex<HashMap<PacketBuf, Vec<oneshot::Sender<Resolved>>>>;

struct Flight<'a> {
    followers: &'a Followers,
    key: Option<&'a [u8]>,
}

impl Drop for Flight<'_> {
    fn drop(&mut self) {
        if let Some(key) = self.key {
            lock(self.followers).remove(key);
        }
    }
}

pub struct Resolver {
    followers: Followers,
    upstreams: Vec<Upstream>,
}

impl Resolver {
    pub fn new(upstreams: &[String]) -> Self {
        let upstreams = upstreams
            .iter()
            .filter_map(|name| {
                let address = parse_address(name);
                if address.is_none() {
                    warn!(upstream = name, "ignored: not an IP address");
                }
                Some(Upstream {
                    name: name.as_str().into(),
                    address: address?,
                    slots: Default::default(),
                    health: Mutex::default(),
                })
            })
            .collect();
        Self {
            upstreams,
            followers: Mutex::default(),
        }
    }

    pub async fn resolve(
        &self,
        query: &Query<'_>,
        on_answer: impl FnOnce(&[u8]),
    ) -> Option<Resolved> {
        // Match every wire byte except the transaction ID, including EDNS options.
        let key = &query.packet()[2..];
        let follower = {
            let mut flights = lock(&self.followers);
            if let Some(waiters) = flights.get_mut(key) {
                let (tx, rx) = oneshot::channel();
                waiters.push(tx);
                Some(rx)
            } else {
                flights.insert(key.into(), Vec::new());
                None
            }
        };
        if let Some(rx) = follower {
            let mut result = rx.await.ok()?;
            query.adopt(&mut result.response);
            return Some(result);
        }
        let mut flight = Flight {
            followers: &self.followers,
            key: Some(key),
        };
        let result = self.exchange(query).await?;
        // Populate the cache once, before releasing the waiting clients.
        on_answer(&result.response);
        let waiters = lock(flight.followers).remove(key).unwrap_or_default();
        flight.key = None;
        for waiter in waiters {
            let _ = waiter.send(result.clone());
        }
        Some(result)
    }

    /// Asks the upstreams in order and returns the first answer. The next one is
    /// asked when one fails or uses up its head start, and the earlier ones can
    /// still answer.
    async fn exchange<'a>(&'a self, query: &Query<'_>) -> Option<Resolved> {
        let (mut order, failing): (SmallVec<[_; 4]>, SmallVec<[_; 4]>) = self
            .upstreams
            .iter()
            .partition(|upstream| lock(&upstream.health).is_usable());
        order.extend(failing);
        if let [only] = order[..] {
            order.push(only);
        }
        let mut next = order.into_iter();
        let ask = |upstream: &'a Upstream| async move {
            let result = timeout(TIMEOUT, upstream.exchange(query)).await;
            (upstream, result)
        };
        let first = next.next()?;
        let mut first_attempt = pin!(ask(first));
        let early = tokio::select! {
            (_, result) = &mut first_attempt => Some(result),
            () = sleep(HEAD_START) => None,
        };
        // Nearly every query ends here, without allocating for more attempts.
        if let Some(Ok(Ok(response))) = early {
            lock(&first.health).record(true);
            return Some(first.resolved(response));
        }
        let mut unanswered: Vec<&Upstream> = Vec::new();
        let mut attempts = FuturesUnordered::new();
        if early.is_some() {
            lock(&first.health).record(false);
        } else {
            unanswered.push(first);
            attempts.push(Either::Left(first_attempt));
        }
        loop {
            if let Some(upstream) = next.next() {
                unanswered.push(upstream);
                attempts.push(Either::Right(ask(upstream)));
            } else if attempts.is_empty() {
                return None;
            }
            tokio::select! {
                Some((upstream, result)) = attempts.next() => {
                    if let Some(at) = unanswered.iter().position(|other| std::ptr::eq(*other, upstream)) {
                        unanswered.swap_remove(at);
                    }
                    let Ok(Ok(response)) = result else {
                        lock(&upstream.health).record(false);
                        continue;
                    };
                    // Beaten despite their head start. Without this a dead
                    // upstream would never be skipped.
                    for beaten in unanswered {
                        lock(&beaten.health).record(false);
                    }
                    lock(&upstream.health).record(true);
                    return Some(upstream.resolved(response));
                }
                () = sleep(HEAD_START), if next.len() > 0 => {}
            }
        }
    }
}

#[derive(Default)]
struct Health {
    failures: u32,
    retry_at: Option<Instant>,
}

impl Health {
    /// Whether to ask this upstream before the failing ones. Once per
    /// `RETRY_INTERVAL` a single query gets `true` for a failing upstream, to
    /// find out whether it is back.
    fn is_usable(&mut self) -> bool {
        let now = Instant::now();
        match self.retry_at {
            Some(retry_at) if now < retry_at => false,
            Some(_) => {
                self.retry_at = Some(now + RETRY_INTERVAL);
                true
            }
            None => true,
        }
    }

    fn record(&mut self, answered: bool) {
        if answered {
            *self = Self::default();
            return;
        }
        self.failures = self.failures.saturating_add(1);
        if self.failures >= FAILURES_BEFORE_SKIP {
            self.retry_at = Some(Instant::now() + RETRY_INTERVAL);
        }
    }
}

struct Upstream {
    name: Arc<str>,
    address: SocketAddr,
    slots: [Mutex<Option<Arc<Channel>>>; SOCKETS_PER_UPSTREAM],
    health: Mutex<Health>,
}

impl Upstream {
    fn resolved(&self, response: Vec<u8>) -> Resolved {
        Resolved {
            response,
            upstream: self.name.clone(),
        }
    }

    async fn exchange(&self, query: &Query<'_>) -> io::Result<Vec<u8>> {
        let slot = &self.slots[usize::from(rand::random::<u8>()) % SOCKETS_PER_UPSTREAM];
        let channel = self.channel(slot).await?;
        let mut discard = DiscardUnlessAnswered {
            slot,
            channel: &channel,
            answered: false,
        };
        let response = channel.exchange(query).await?;
        discard.answered = true;
        if wire::is_truncated(&response) {
            return Ok(exchange_tcp(self.address, query).await.unwrap_or(response));
        }
        Ok(response)
    }

    async fn channel(&self, slot: &Mutex<Option<Arc<Channel>>>) -> io::Result<Arc<Channel>> {
        if let Some(channel) = &*lock(slot) {
            return Ok(channel.clone());
        }
        let channel = Arc::new(Channel::open(self.address).await?);
        Ok(lock(slot).get_or_insert(channel).clone())
    }
}

struct DiscardUnlessAnswered<'a> {
    slot: &'a Mutex<Option<Arc<Channel>>>,
    channel: &'a Arc<Channel>,
    answered: bool,
}

impl Drop for DiscardUnlessAnswered<'_> {
    fn drop(&mut self) {
        if self.answered {
            return;
        }
        let mut slot = lock(self.slot);
        if slot
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, self.channel))
        {
            *slot = None;
        }
    }
}

struct Waiter {
    ticket: u64,
    question: SmallVec<[u8; 64]>,
    reply: oneshot::Sender<Vec<u8>>,
}

#[derive(Default)]
struct Waiters {
    by_id: HashMap<u16, Waiter>,
    next_ticket: u64,
}

#[derive(Default)]
struct Pending(Mutex<Waiters>);

impl Pending {
    fn register(
        &self,
        question: &[u8],
        reply: oneshot::Sender<Vec<u8>>,
    ) -> io::Result<Registration<'_>> {
        let mut waiters = lock(&self.0);
        if waiters.by_id.len() > usize::from(u16::MAX / 2) {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        let id = loop {
            let id = rand::random();
            if !waiters.by_id.contains_key(&id) {
                break id;
            }
        };
        let ticket = waiters.next_ticket;
        waiters.next_ticket += 1;
        let waiter = Waiter {
            ticket,
            question: question.into(),
            reply,
        };
        waiters.by_id.insert(id, waiter);
        Ok(Registration {
            pending: self,
            id,
            ticket,
        })
    }

    fn answer(&self, response: &[u8]) {
        let Some(id) = response.first_chunk().map(|id| u16::from_be_bytes(*id)) else {
            return;
        };
        let mut waiters = lock(&self.0);
        let expected = waiters
            .by_id
            .get(&id)
            .is_some_and(|waiter| wire::is_answer_to(&waiter.question, response));
        if expected && let Some(waiter) = waiters.by_id.remove(&id) {
            let _ = waiter.reply.send(response.to_vec());
        }
    }

    fn fail_all(&self) {
        lock(&self.0).by_id.clear();
    }
}

struct Registration<'a> {
    pending: &'a Pending,
    id: u16,
    ticket: u64,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        let mut waiters = lock(&self.pending.0);
        let current = waiters.by_id.get(&self.id);
        if current.is_some_and(|waiter| waiter.ticket == self.ticket) {
            waiters.by_id.remove(&self.id);
        }
    }
}

struct Channel {
    socket: Arc<UdpSocket>,
    pending: Arc<Pending>,
    reader: AbortHandle,
}

impl Channel {
    async fn open(address: SocketAddr) -> io::Result<Self> {
        let local: IpAddr = if address.is_ipv4() {
            Ipv4Addr::UNSPECIFIED.into()
        } else {
            Ipv6Addr::UNSPECIFIED.into()
        };
        let socket = Arc::new(UdpSocket::bind((local, 0)).await?);
        socket.connect(address).await?;
        let pending = Arc::new(Pending::default());
        let reader = tokio::spawn(read_responses(socket.clone(), pending.clone()));
        Ok(Self {
            socket,
            pending,
            reader: reader.abort_handle(),
        })
    }

    async fn exchange(&self, query: &Query<'_>) -> io::Result<Vec<u8>> {
        let (reply, response) = oneshot::channel();
        let registration = self.pending.register(query.question(), reply)?;
        let mut packet = PacketBuf::from_slice(query.packet());
        packet[..2].copy_from_slice(&registration.id.to_be_bytes());
        self.socket.send(&packet).await?;
        let mut response = response
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::ConnectionRefused))?;
        drop(registration);
        query.adopt(&mut response);
        Ok(response)
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

async fn read_responses(socket: Arc<UdpSocket>, pending: Arc<Pending>) {
    let mut buffer = vec![0; MAX_UDP_RESPONSE];
    loop {
        match socket.recv(&mut buffer).await {
            Ok(len) => pending.answer(&buffer[..len]),
            Err(_) => pending.fail_all(),
        }
    }
}

async fn exchange_tcp(address: SocketAddr, query: &Query<'_>) -> io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect(address).await?;
    let packet = query.packet();
    let len = u16::try_from(packet.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut framed = len.to_be_bytes().to_vec();
    framed.extend_from_slice(packet);
    stream.write_all(&framed).await?;
    let len = stream.read_u16().await?;
    let mut response = vec![0; len.into()];
    stream.read_exact(&mut response).await?;
    if !query.is_answered_by(&response) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    query.adopt(&mut response);
    Ok(response)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_failing_upstream_is_skipped_and_retried_by_one_query_at_a_time() {
        let mut health = Health::default();
        for _ in 1..FAILURES_BEFORE_SKIP {
            health.record(false);
            assert!(health.is_usable());
        }
        health.record(false);
        assert!(!health.is_usable());

        tokio::time::advance(RETRY_INTERVAL).await;
        assert!(health.is_usable());
        assert!(!health.is_usable());

        health.record(true);
        assert!(health.is_usable());
        health.record(false);
        assert!(health.is_usable());
    }

    const QUERY: [u8; 19] = [0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1, b'a', 0, 0, 1, 0, 1];

    #[test]
    fn a_finished_query_does_not_cancel_the_next_one_with_the_same_id() {
        let pending = Pending::default();
        let mut packet = QUERY;
        let (reply, mut first_answer) = oneshot::channel();
        let first = pending.register(&QUERY[wire::HEADER_LEN..], reply).unwrap();
        packet[..2].copy_from_slice(&first.id.to_be_bytes());
        packet[2] |= 0x80;
        pending.answer(&packet);
        assert!(first_answer.try_recv().is_ok());

        let (second, mut second_answer) = loop {
            let (reply, answer) = oneshot::channel();
            let second = pending.register(&QUERY[wire::HEADER_LEN..], reply).unwrap();
            if second.id == first.id {
                break (second, answer);
            }
        };
        drop(first);
        pending.answer(&packet);
        assert!(second_answer.try_recv().is_ok());
        drop(second);
        assert!(lock(&pending.0).by_id.is_empty());
    }
}
