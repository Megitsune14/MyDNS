#![allow(dead_code)]

pub mod app;
pub mod contract;

use std::{
    collections::HashSet,
    io::ErrorKind,
    net::SocketAddr,
    str::FromStr,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};

use hickory_proto::{
    op::{Message, OpCode, Query},
    rr::{Name, RData, Record, RecordType, rdata::A},
};
use mydns::{
    db::Storage,
    dns::{QueryEvent, QuerySink, Server},
    model::{DeviceActivity, LogBatch, NewQueryLog},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    sync::mpsc,
    task::JoinSet,
    time::timeout,
};

/// Stores logs and device activity as a journal of their own.
pub async fn store(storage: &dyn Storage, logs: &[NewQueryLog], devices: &[DeviceActivity]) {
    let batch = LogBatch {
        journal: rand::random(),
        start: 0,
        end: 1,
        logs: logs.to_vec(),
        devices: devices.to_vec(),
    };
    assert_eq!(storage.store_logs(&batch).await.unwrap(), 1);
}

/// Hands events to a test, and makes answers wait while the channel is full.
pub struct TestSink(pub mpsc::Sender<QueryEvent>);

impl QuerySink for TestSink {
    fn poll_record(&self, event: &QueryEvent, context: &mut Context<'_>) -> Poll<()> {
        if self.0.try_send(event.clone()).is_ok() {
            return Poll::Ready(());
        }
        context.waker().wake_by_ref();
        Poll::Pending
    }
}

pub const ANSWER: [u8; 4] = [192, 0, 2, 1];

pub fn name(domain: &str) -> Name {
    let mut name = Name::from_str(domain).unwrap();
    name.set_fqdn(true);
    name
}

pub fn query(domain: &str, kind: RecordType) -> Message {
    let mut message = Message::query();
    message.metadata.recursion_desired = true;
    message.add_query(Query::query(name(domain), kind));
    message
}

pub fn reply(request: &Message) -> Message {
    let mut response = Message::response(request.metadata.id, OpCode::Query);
    response.metadata.recursion_desired = request.metadata.recursion_desired;
    response.metadata.recursion_available = true;
    response.add_queries(request.queries.iter().cloned());
    response
}

pub fn reply_with(request: &Message, ttl: u32, addresses: &[[u8; 4]]) -> Message {
    let mut response = reply(request);
    for address in addresses {
        response.add_answer(Record::from_rdata(
            request.queries[0].name.clone(),
            ttl,
            RData::A(A((*address).into())),
        ));
    }
    response
}

pub fn addresses(response: &Message) -> Vec<String> {
    response
        .answers
        .iter()
        .map(|record| record.data.to_string())
        .collect()
}

/// The free TCP port that the system picks can be taken for UDP.
pub async fn bind_server() -> Server {
    loop {
        match Server::bind("127.0.0.1:0".parse().unwrap()).await {
            Err(err) if err.kind() == ErrorKind::AddrInUse => {}
            server => return server.unwrap(),
        }
    }
}

#[derive(Default)]
struct Seen {
    queries: Vec<Message>,
    sources: HashSet<SocketAddr>,
}

pub struct FakeUpstream {
    pub address: SocketAddr,
    seen: Arc<Mutex<Seen>>,
    _tasks: JoinSet<()>,
}

impl FakeUpstream {
    pub async fn start(
        handler: impl Fn(&Message, bool) -> Option<Message> + Send + Sync + 'static,
    ) -> Self {
        let (tcp, udp) = loop {
            let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
            if let Ok(udp) = UdpSocket::bind(tcp.local_addr().unwrap()).await {
                break (tcp, udp);
            }
        };
        let address = tcp.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Seen::default()));
        let handler = Arc::new(handler);
        let mut tasks = JoinSet::new();

        let (log, handle) = (seen.clone(), handler.clone());
        tasks.spawn(async move {
            let mut buffer = [0; 4096];
            loop {
                let (len, peer) = udp.recv_from(&mut buffer).await.unwrap();
                let request = Message::from_vec(&buffer[..len]).unwrap();
                let response = handle(&request, false);
                {
                    let mut seen = log.lock().unwrap();
                    seen.queries.push(request);
                    seen.sources.insert(peer);
                }
                if let Some(response) = response {
                    udp.send_to(&response.to_vec().unwrap(), peer)
                        .await
                        .unwrap();
                }
            }
        });
        tasks.spawn(async move {
            loop {
                let (mut stream, _) = tcp.accept().await.unwrap();
                let request = read_message(&mut stream).await;
                if let Some(response) = handler(&request, true) {
                    write_message(&mut stream, &response).await;
                }
            }
        });
        Self {
            address,
            seen,
            _tasks: tasks,
        }
    }

    pub async fn answering(ttl: u32) -> Self {
        Self::start(move |request, _| Some(reply_with(request, ttl, &[ANSWER]))).await
    }

    pub async fn silent() -> Self {
        Self::start(|_, _| None).await
    }

    pub fn queries(&self) -> usize {
        self.seen.lock().unwrap().queries.len()
    }

    pub fn ids(&self) -> Vec<u16> {
        let seen = self.seen.lock().unwrap();
        seen.queries.iter().map(|query| query.metadata.id).collect()
    }

    pub fn source_ports(&self) -> usize {
        self.seen.lock().unwrap().sources.len()
    }
}

pub async fn read_message(stream: &mut TcpStream) -> Message {
    let len = stream.read_u16().await.unwrap();
    let mut packet = vec![0; len.into()];
    stream.read_exact(&mut packet).await.unwrap();
    Message::from_vec(&packet).unwrap()
}

pub async fn write_message(stream: &mut TcpStream, message: &Message) {
    let packet = message.to_vec().unwrap();
    stream.write_u16(packet.len() as u16).await.unwrap();
    stream.write_all(&packet).await.unwrap();
}

pub async fn send_udp(server: SocketAddr, packet: &[u8]) -> Option<Vec<u8>> {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    socket.connect(server).await.unwrap();
    socket.send(packet).await.unwrap();
    let mut buffer = vec![0; 65_535];
    let received = timeout(Duration::from_secs(8), socket.recv(&mut buffer)).await;
    let len = received.ok()?.unwrap();
    buffer.truncate(len);
    Some(buffer)
}

pub async fn ask_udp(server: SocketAddr, message: &Message) -> Message {
    let response = send_udp(server, &message.to_vec().unwrap())
        .await
        .expect("no answer");
    Message::from_vec(&response).unwrap()
}

pub async fn ask_tcp(server: SocketAddr, message: &Message) -> Message {
    let mut stream = TcpStream::connect(server).await.unwrap();
    write_message(&mut stream, message).await;
    read_message(&mut stream).await
}
