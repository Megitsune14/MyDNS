use std::{
    error::Error,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use tokio::{
    net::TcpListener,
    sync::oneshot,
    task::{JoinHandle, JoinSet},
    time::timeout,
};
use tracing::{info, warn};

use crate::{
    api::{self, Services, Tokens},
    blocklists::Blocklists,
    config::Config,
    db::{self, Storage},
    dns::{Engine, Server},
    filter::{Filter, RuleSet},
    live::LiveBus,
    workers::{Journal, Limits, Maintenance, QueryQueue, Recorder, StoredHours},
};

const HTTP_SHUTDOWN: Duration = Duration::from_secs(5);

pub type BoxError = Box<dyn Error + Send + Sync>;

pub fn error_chain(err: &(dyn Error + 'static)) -> String {
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}

pub struct App {
    pub dns_address: SocketAddr,
    pub http_address: SocketAddr,
    storage: Arc<dyn Storage>,
    dns: Stoppable,
    http: Stoppable,
    recorder: Stoppable,
    background: JoinSet<()>,
}

impl App {
    pub async fn start(config: &Config) -> Result<Self, BoxError> {
        let storage = db::connect(&config.database).await?;
        let settings = db::seed(
            &*storage,
            &config.admin_username,
            config.admin_password.expose(),
        )
        .await?;
        info!(backend = %config.database.backend(), "storage ready");

        let live = Arc::new(LiveBus::default());
        let filter = Arc::new(Filter::default());
        filter.set_rules(RuleSet::new(&storage.rules(None).await?));
        let blocklists = Arc::new(Blocklists::new(
            storage.clone(),
            filter.clone(),
            live.clone(),
            &config.data_dir,
        )?);
        blocklists.load().await?;

        let queue = Arc::new(QueryQueue::new(live.clone()));
        let check = {
            let filter = filter.clone();
            move |domain: &str| filter.check(domain).reason
        };
        let engine = Arc::new(Engine::new(settings, Box::new(check), queue.clone()));
        let server = Server::bind(config.dns_addr)
            .await
            .map_err(|err| format!("cannot listen for DNS on {}: {err}", config.dns_addr))?;
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, config.http_port))
            .await
            .map_err(|err| format!("cannot listen on HTTP port {}: {err}", config.http_port))?;
        let dns_address = server.address();
        let http_address = listener.local_addr()?;

        let stored_hours = Arc::new(StoredHours::default());
        let journal = Journal::open(config.data_dir.join("query-logs"), Limits::default())?;
        let recorder = Recorder::new(storage.clone(), queue, journal, stored_hours.clone()).await?;
        let recorder = Stoppable::spawn(|stop| recorder.run(stop));
        let dns = Stoppable::spawn(|stop| server.run(engine.clone(), stop));
        info!(addr = %dns_address, "dns server listening");

        let index = config.frontend_dir.join("index.html");
        if !index.exists() {
            warn!(path = %index.display(), "web interface not found, serving only the API");
        }
        let router = api::router(Services {
            storage: storage.clone(),
            engine: engine.clone(),
            filter,
            blocklists: blocklists.clone(),
            live: live.clone(),
            tokens: Tokens::new(config.jwt_secret.expose())?,
            dns_port: dns_address.port(),
            frontend_dir: config.frontend_dir.clone(),
        })
        .into_make_service_with_connect_info::<SocketAddr>();
        let http = Stoppable::spawn(|stop| async move {
            let served = axum::serve(listener, router).with_graceful_shutdown(stop);
            if let Err(err) = served.await {
                warn!(%err, "http server failed");
            }
        });
        info!(addr = %http_address, "http server listening");

        let mut background = JoinSet::new();
        background.spawn(async move { blocklists.run_schedule().await });
        let maintenance = Maintenance {
            storage: storage.clone(),
            engine,
            live,
            stored_hours,
        };
        background.spawn(maintenance.run());
        Ok(Self {
            dns_address,
            http_address,
            storage,
            dns,
            http,
            recorder,
            background,
        })
    }

    pub async fn stop(mut self) {
        self.dns.stop().await;
        if timeout(HTTP_SHUTDOWN, self.http.stop()).await.is_err() {
            warn!("http requests still running, closing anyway");
        }
        self.background.shutdown().await;
        self.recorder.stop().await;
        self.storage.close().await;
    }
}

struct Stoppable {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl Stoppable {
    fn spawn<F>(run: impl FnOnce(Stopped) -> F) -> Self
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(run(Box::pin(async {
            let _ = stopped.await;
        })));
        Self { stop, task }
    }

    async fn stop(self) {
        let _ = self.stop.send(());
        if let Err(err) = self.task.await {
            warn!(%err, "task failed");
        }
    }
}

type Stopped = std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;
