use std::{
    collections::HashMap,
    env,
    error::Error,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

mod packet;
mod run;

use run::{Mode, Plan, Workload};
use tokio::{net::UdpSocket, task::JoinSet, time::timeout};

const UPSTREAM_WORKERS: usize = 4;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const USAGE: &str = "usage: mydns-load upstream --bind ADDR
       mydns-load wait --server ADDR --name DOMAIN
       mydns-load run --server ADDR --workload cached|blocked|upstream|mixed --blocked FILE
                      --seconds N (--clients N [--queries MAX] | --rate QPS)";

struct Args(HashMap<String, String>);

impl Args {
    fn get<T: std::str::FromStr>(&self, name: &str) -> Result<T> {
        self.optional(name)?
            .ok_or_else(|| format!("--{name} is missing\n{USAGE}").into())
    }

    fn optional<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>> {
        self.0
            .get(name)
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| format!("--{name} {value} is invalid").into())
            })
            .transpose()
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut words = env::args().skip(1);
    let command = words.next().unwrap_or_default();
    let mut options = HashMap::new();
    while let (Some(name), Some(value)) = (words.next(), words.next()) {
        options.insert(name.trim_start_matches("--").to_owned(), value);
    }
    let args = Args(options);
    match command.as_str() {
        "upstream" => upstream(args.get("bind")?).await,
        "wait" => wait(args.get("server")?, &args.get::<String>("name")?).await,
        "run" => {
            let mode = match args.optional("rate")? {
                Some(rate) => Mode::Open { rate },
                None => Mode::Closed {
                    clients: args.get("clients")?,
                    total: args.optional("queries")?.unwrap_or(u64::MAX),
                },
            };
            let blocked = std::fs::read_to_string(args.get::<String>("blocked")?)?;
            let plan = Plan {
                server: args.get("server")?,
                workload: args.get::<Workload>("workload")?,
                blocked: blocked.lines().map(str::to_owned).collect(),
                duration: Duration::from_secs(args.get("seconds")?),
                mode,
            };
            println!("{}", run::run(plan).await?);
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

async fn upstream(bind: SocketAddr) -> Result<()> {
    let socket = Arc::new(UdpSocket::bind(bind).await?);
    let mut workers = JoinSet::new();
    for _ in 0..UPSTREAM_WORKERS {
        let socket = socket.clone();
        workers.spawn(async move {
            let mut buffer = [0; 2048];
            loop {
                if let Ok((len, peer)) = socket.recv_from(&mut buffer).await
                    && let Some(response) = packet::answer(&buffer[..len])
                {
                    let _ = socket.send_to(&response, peer).await;
                }
            }
        });
    }
    workers.join_all().await;
    Ok(())
}

async fn wait(server: SocketAddr, name: &str) -> Result<()> {
    let query = packet::query(1, name);
    let mut buffer = [0; 2048];
    loop {
        let socket = UdpSocket::bind("0.0.0.0:0").await?;
        socket.connect(server).await?;
        let _ = socket.send(&query).await;
        let received = timeout(Duration::from_millis(20), socket.recv(&mut buffer)).await;
        if let Ok(Ok(len)) = received
            && packet::address(&buffer[..len]) == Some([0; 4])
        {
            println!(
                "{}",
                SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()
            );
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}
