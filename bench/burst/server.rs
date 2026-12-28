use mydns::{
    dns::{Engine, QueryEvent, QuerySink, Server},
    filter::{Filter, IndexBuilder},
    model::{Settings, Timestamp},
};
use std::{
    sync::Arc,
    task::{Context, Poll},
};

struct Discard;

impl QuerySink for Discard {
    fn poll_record(&self, _: &QueryEvent, _: &mut Context<'_>) -> Poll<()> {
        Poll::Ready(())
    }
}

#[tokio::main]
async fn main() {
    let mut index = IndexBuilder::default();
    for i in 0..300000 {
        index.insert(&format!("*.ad{i}.example"));
    }
    let filter = Filter::default();
    filter.set_blocklist(index.build());
    let mut settings = Settings::defaults(Timestamp::now());
    settings.upstreams = vec!["127.0.0.1:35463".into()];
    settings.rate_limit_per_ip = 100000000;
    let engine = Arc::new(Engine::new(
        settings,
        Box::new(move |name| filter.check(name).reason),
        Arc::new(Discard),
    ));
    let server = Server::bind("127.0.0.1:35464".parse().unwrap())
        .await
        .unwrap();
    println!("ready {}", std::thread::available_parallelism().unwrap());
    server.run(engine, std::future::pending()).await;
}
