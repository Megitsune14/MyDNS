use std::{io, net::SocketAddr, sync::Arc};

use futures_util::{StreamExt, stream};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    sync::Semaphore,
    task::JoinSet,
    time::{Duration, sleep, timeout},
};
use tracing::warn;

use super::{Answer, Engine, Transport};

const MAX_UDP_QUERY: usize = 4096;
const SOCKET_BUFFER: usize = 1 << 20;
const MAX_TCP_CONNECTIONS: usize = 256;
const TCP_PIPELINE: usize = 16;
const TCP_IDLE: Duration = Duration::from_secs(10);
const ERROR_PAUSE: Duration = Duration::from_millis(50);
const EVICTION_INTERVAL: Duration = Duration::from_secs(60);

pub struct Server {
    udp: Vec<UdpSocket>,
    tcp: TcpListener,
    address: SocketAddr,
}

impl Server {
    pub async fn bind(address: SocketAddr) -> io::Result<Self> {
        let tcp = TcpListener::bind(address).await?;
        let address = SocketAddr::new(address.ip(), tcp.local_addr()?.port());
        let listeners = if cfg!(target_os = "linux") {
            std::thread::available_parallelism()?.get()
        } else {
            1
        };
        let udp = (0..listeners)
            .map(|_| bind_udp(address))
            .collect::<io::Result<_>>()?;
        Ok(Self { udp, tcp, address })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub async fn run(self, engine: Arc<Engine>, shutdown: impl Future<Output = ()>) {
        let mut tasks = JoinSet::new();
        for socket in self.udp {
            tasks.spawn(serve_udp(Arc::new(socket), engine.clone()));
        }
        tasks.spawn(serve_tcp(self.tcp, engine.clone()));
        tasks.spawn(async move {
            loop {
                sleep(EVICTION_INTERVAL).await;
                engine.evict_idle_clients();
            }
        });
        shutdown.await;
        tasks.shutdown().await;
    }
}

fn bind_udp(address: SocketAddr) -> io::Result<UdpSocket> {
    let domain = Domain::for_address(address);
    let socket = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))?;
    if domain == Domain::IPV6 {
        socket.set_only_v6(false)?;
    }
    #[cfg(target_os = "linux")]
    socket.set_reuse_port(true)?;
    let _ = socket.set_recv_buffer_size(SOCKET_BUFFER);
    let _ = socket.set_send_buffer_size(SOCKET_BUFFER);
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    UdpSocket::from_std(socket.into())
}

async fn serve_udp(socket: Arc<UdpSocket>, engine: Arc<Engine>) {
    let mut packet = [0; MAX_UDP_QUERY];
    let mut out = Vec::with_capacity(MAX_UDP_QUERY);
    loop {
        let (len, peer) = match socket.recv_from(&mut packet).await {
            Ok(received) => received,
            Err(err) => {
                warn!(%err, "udp receive failed");
                sleep(ERROR_PAUSE).await;
                continue;
            }
        };
        let client = peer.ip().to_canonical();
        let answer = engine
            .answer(&packet[..len], client, Transport::Udp, &mut out)
            .await;
        match answer {
            Answer::Ready => {
                let _ = socket.send_to(&out, peer).await;
            }
            Answer::Silence => {}
            Answer::Forward(forward) => {
                let (socket, engine) = (socket.clone(), engine.clone());
                tokio::spawn(async move {
                    let response = engine.forward(forward).await;
                    let _ = socket.send_to(&response, peer).await;
                });
            }
        }
    }
}

async fn serve_tcp(listener: TcpListener, engine: Arc<Engine>) {
    let connections = Arc::new(Semaphore::new(MAX_TCP_CONNECTIONS));
    let mut tasks = JoinSet::new();
    loop {
        while tasks.try_join_next().is_some() {}
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(err) => {
                warn!(%err, "tcp accept failed");
                sleep(ERROR_PAUSE).await;
                continue;
            }
        };
        let Ok(permit) = connections.clone().try_acquire_owned() else {
            continue;
        };
        let engine = engine.clone();
        tasks.spawn(async move {
            let _ = serve_connection(stream, peer, engine).await;
            drop(permit);
        });
    }
}

async fn serve_connection(
    stream: TcpStream,
    peer: SocketAddr,
    engine: Arc<Engine>,
) -> io::Result<()> {
    let client = peer.ip().to_canonical();
    let (reader, mut writer) = stream.into_split();
    // Keep partial reads alive while earlier lookups finish. Buffered preserves
    // request order and stops reading when the connection has 16 replies pending.
    let requests = stream::unfold(
        (reader, Vec::new(), engine),
        move |(mut reader, mut packet, engine)| async move {
            timeout(TCP_IDLE, read_frame(&mut reader, &mut packet))
                .await
                .ok()?
                .ok()?;
            let mut out = Vec::new();
            let answer = engine
                .answer(&packet, client, Transport::Tcp, &mut out)
                .await;
            if matches!(answer, Answer::Silence) {
                return None;
            }
            let resolver = engine.clone();
            let reply = async move {
                match answer {
                    Answer::Forward(forward) => resolver.forward(forward).await,
                    _ => out,
                }
            };
            Some((reply, (reader, packet, engine)))
        },
    );
    let replies = requests.buffered(TCP_PIPELINE);
    tokio::pin!(replies);
    let mut frame = Vec::new();
    while let Some(out) = replies.next().await {
        let len = u16::try_from(out.len()).map_err(|_| io::ErrorKind::InvalidData)?;
        frame.clear();
        frame.extend_from_slice(&len.to_be_bytes());
        frame.extend_from_slice(&out);
        timeout(TCP_IDLE, writer.write_all(&frame)).await??;
    }
    Ok(())
}

async fn read_frame(
    stream: &mut tokio::net::tcp::OwnedReadHalf,
    packet: &mut Vec<u8>,
) -> io::Result<()> {
    let len = stream.read_u16().await?;
    packet.resize(len.into(), 0);
    stream.read_exact(packet).await?;
    Ok(())
}
