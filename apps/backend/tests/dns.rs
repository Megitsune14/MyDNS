use std::{
    collections::HashSet,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use hickory_proto::{
    op::{Edns, Message, ResponseCode},
    rr::RecordType,
};
use mydns::{
    dns::{Engine, QueryEvent, parse_address},
    model::{BlockResponse, QueryAction, Settings, Timestamp},
};
use tokio::{
    net::{TcpStream, UdpSocket},
    sync::mpsc,
    task::JoinSet,
    time::Instant,
};

mod support;
use support::{
    ANSWER, FakeUpstream, TestSink, addresses, ask_tcp, ask_udp, query, reply, reply_with,
};

const EVENTS: usize = 1024;

struct TestServer {
    engine: Arc<Engine>,
    address: SocketAddr,
    events: mpsc::Receiver<QueryEvent>,
    _task: JoinSet<()>,
}

fn settings(upstreams: &[&FakeUpstream]) -> Settings {
    Settings {
        upstreams: upstreams
            .iter()
            .map(|upstream| upstream.address.to_string())
            .collect(),
        rate_limit_per_ip: 1_000_000,
        ..Settings::defaults(Timestamp::now())
    }
}

async fn serve(settings: Settings) -> TestServer {
    let (sender, events) = mpsc::channel(EVENTS);
    let blocked = |domain: &str| domain.starts_with("ads.").then_some("blocklist");
    let sink = Arc::new(TestSink(sender));
    let engine = Arc::new(Engine::new(settings, Box::new(blocked), sink));
    let server = support::bind_server().await;
    let address = server.address();
    let mut task = JoinSet::new();
    task.spawn(server.run(engine.clone(), std::future::pending()));
    TestServer {
        engine,
        address,
        events,
        _task: task,
    }
}

#[test]
fn upstream_addresses_default_to_port_53() {
    let parse = |text| parse_address(text).map(|address| address.to_string());
    assert_eq!(parse("1.1.1.1").as_deref(), Some("1.1.1.1:53"));
    assert_eq!(parse(" 9.9.9.9:5353 ").as_deref(), Some("9.9.9.9:5353"));
    assert_eq!(
        parse("2606:4700::1111").as_deref(),
        Some("[2606:4700::1111]:53")
    );
    assert_eq!(parse("[::1]:5353").as_deref(), Some("[::1]:5353"));
    assert_eq!(parse("dns.example"), None);
}

#[tokio::test]
async fn blocked_only_logging_marks_the_other_queries() {
    let upstream = FakeUpstream::answering(300).await;
    let mut server = serve(Settings {
        log_blocked_only: true,
        ..settings(&[&upstream])
    })
    .await;
    for (domain, logged) in [
        ("ads.example", true),
        ("www.example", false),
        ("www.example", false),
    ] {
        ask_udp(server.address, &query(domain, RecordType::A)).await;
        assert_eq!(server.events.recv().await.unwrap().logged, logged);
    }
}

#[tokio::test]
async fn no_answer_leaves_before_its_log_has_a_place() {
    let upstream = FakeUpstream::answering(300).await;
    let mut server = serve(settings(&[&upstream])).await;
    let mut waiting = JoinSet::new();
    for _ in 0..EVENTS {
        ask_udp(server.address, &query("ads.example", RecordType::A)).await;
    }
    for domain in ["ads.example", "www.example"] {
        let address = server.address;
        waiting.spawn(async move { ask_udp(address, &query(domain, RecordType::A)).await });
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(waiting.try_join_next().is_none(), "answered without a log");

    for _ in 0..EVENTS + 2 {
        server.events.recv().await.unwrap();
    }
    assert_eq!(waiting.join_all().await.len(), 2);
}

#[tokio::test]
async fn forwards_over_udp_then_answers_from_the_cache() {
    let upstream = FakeUpstream::answering(300).await;
    let mut server = serve(settings(&[&upstream])).await;

    let first = query("www.example.com", RecordType::A);
    let response = ask_udp(server.address, &first).await;
    assert_eq!(response.metadata.id, first.metadata.id);
    assert_eq!(addresses(&response), ["192.0.2.1"]);

    let second = query("WWW.example.com", RecordType::A);
    let response = ask_udp(server.address, &second).await;
    assert_eq!(response.metadata.id, second.metadata.id);
    assert_eq!(
        response.queries[0].name.to_string(),
        second.queries[0].name.to_string()
    );
    assert_eq!(addresses(&response), ["192.0.2.1"]);

    assert_eq!(upstream.queries(), 1);
    assert_eq!(
        (server.engine.cache_hits(), server.engine.cache_misses()),
        (1, 1)
    );
    assert_eq!(server.engine.queries(), 2);

    let allowed = server.events.recv().await.unwrap();
    assert_eq!(allowed.action, QueryAction::Allowed);
    assert_eq!(allowed.domain, "www.example.com");
    assert_eq!(allowed.client.to_string(), "127.0.0.1");
    assert_eq!(allowed.qtype, 1);
    let name = upstream.address.to_string();
    assert_eq!(allowed.upstream.as_deref(), Some(name.as_str()));
    let cached = server.events.recv().await.unwrap();
    assert_eq!(cached.action, QueryAction::Cached);
    assert_eq!(cached.upstream, None);
}

#[tokio::test]
async fn record_types_are_cached_separately() {
    let upstream = FakeUpstream::start(|request, _| {
        Some(match request.queries[0].query_type {
            RecordType::A => reply_with(request, 300, &[ANSWER]),
            _ => reply(request),
        })
    })
    .await;
    let server = serve(settings(&[&upstream])).await;

    let a = ask_udp(server.address, &query("example.com", RecordType::A)).await;
    let https = ask_udp(server.address, &query("example.com", RecordType::HTTPS)).await;
    assert_eq!(a.answers.len(), 1);
    assert_eq!(https.answers.len(), 0);
    assert_eq!(https.queries[0].query_type, RecordType::HTTPS);
    assert_eq!(upstream.queries(), 2);
}

#[tokio::test]
async fn several_queries_share_a_tcp_connection() {
    let upstream = FakeUpstream::answering(300).await;
    let server = serve(settings(&[&upstream])).await;

    let mut stream = TcpStream::connect(server.address).await.unwrap();
    for domain in ["a.example", "ads.example", "a.example"] {
        let request = query(domain, RecordType::A);
        support::write_message(&mut stream, &request).await;
        let response = support::read_message(&mut stream).await;
        assert_eq!(response.metadata.id, request.metadata.id);
        assert_eq!(response.answers.len(), 1);
    }
    assert_eq!(upstream.queries(), 1);
}

#[tokio::test]
async fn concurrent_queries_get_their_own_answers_over_reused_sockets() {
    let upstream = FakeUpstream::start(|request, _| {
        let label = request.queries[0].name.to_string();
        let number: u16 = label.split('.').next().unwrap()[1..].parse().unwrap();
        let [high, low] = number.to_be_bytes();
        Some(reply_with(request, 300, &[[10, 0, high, low]]))
    })
    .await;
    let server = serve(settings(&[&upstream])).await;

    // Linux drops what does not fit in the receive buffer of a socket, about 300
    // packets. The upstream would then count fewer queries than it was sent.
    const AT_ONCE: usize = 100;
    let mut clients = JoinSet::new();
    for number in 0..500_u16 {
        if clients.len() == AT_ONCE {
            clients.join_next().await.unwrap().unwrap();
        }
        let address = server.address;
        clients.spawn(async move {
            let request = query(&format!("h{number}.example"), RecordType::A);
            let response = ask_udp(address, &request).await;
            let [high, low] = number.to_be_bytes();
            assert_eq!(response.metadata.id, request.metadata.id);
            assert_eq!(addresses(&response), [format!("10.0.{high}.{low}")]);
        });
    }
    while let Some(result) = clients.join_next().await {
        result.unwrap();
    }
    // A busy machine can take longer than the head start. The query is then
    // sent again, and the socket that was too slow is replaced.
    let resent = upstream.queries() - 500;
    let ports = upstream.source_ports();
    assert!(ports <= 4 + resent, "{ports} ports, {resent} resent");
    let ids: HashSet<_> = upstream.ids().into_iter().collect();
    assert!(ids.len() > 400, "{}", ids.len());
}

#[tokio::test]
async fn fails_over_when_an_upstream_is_silent_or_closed() {
    let silent = FakeUpstream::silent().await;
    let closed = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let closed_address = closed.local_addr().unwrap();
    drop(closed);
    let working = FakeUpstream::answering(300).await;
    let mut config = settings(&[&silent, &working]);
    config.upstreams.insert(0, closed_address.to_string());
    let mut server = serve(config).await;

    let started = Instant::now();
    let response = ask_udp(server.address, &query("example.com", RecordType::A)).await;
    let elapsed = started.elapsed();
    assert_eq!(addresses(&response), ["192.0.2.1"]);
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    assert_eq!(silent.queries(), 1);
    let event = server.events.recv().await.unwrap();
    let name = working.address.to_string();
    assert_eq!(event.upstream.as_deref(), Some(name.as_str()));
}

#[tokio::test]
async fn a_lost_packet_does_not_stall_the_only_upstream() {
    let lost = AtomicBool::new(false);
    let upstream = FakeUpstream::start(move |request, _| {
        lost.swap(true, Relaxed)
            .then(|| reply_with(request, 300, &[ANSWER]))
    })
    .await;
    let server = serve(settings(&[&upstream])).await;

    let started = Instant::now();
    let response = ask_udp(server.address, &query("example.com", RecordType::A)).await;
    let elapsed = started.elapsed();
    assert_eq!(addresses(&response), ["192.0.2.1"]);
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    assert_eq!(upstream.queries(), 2);
}

#[tokio::test]
async fn a_slow_upstream_can_still_answer_after_the_next_one_is_asked() {
    let slow = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let slow_address = slow.local_addr().unwrap();
    let silent = FakeUpstream::silent().await;
    let mut config = settings(&[&silent]);
    config.upstreams.insert(0, slow_address.to_string());
    let server = serve(config).await;
    tokio::spawn(async move {
        let mut buffer = [0; 4096];
        let (len, peer) = slow.recv_from(&mut buffer).await.unwrap();
        tokio::time::sleep(Duration::from_millis(700)).await;
        let request = Message::from_vec(&buffer[..len]).unwrap();
        let response = reply_with(&request, 300, &[ANSWER]).to_vec().unwrap();
        slow.send_to(&response, peer).await.unwrap();
    });

    let started = Instant::now();
    let response = ask_udp(server.address, &query("example.com", RecordType::A)).await;
    let elapsed = started.elapsed();
    assert_eq!(addresses(&response), ["192.0.2.1"]);
    assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
    assert_eq!(silent.queries(), 1);
}

#[tokio::test]
async fn stops_waiting_for_an_upstream_that_never_answers() {
    let silent = FakeUpstream::silent().await;
    let working = FakeUpstream::answering(300).await;
    let server = serve(settings(&[&silent, &working])).await;
    let ask = async |n: usize| {
        let request = query(&format!("host{n}.example"), RecordType::A);
        assert_eq!(addresses(&ask_udp(server.address, &request).await).len(), 1);
    };

    tokio::join!(ask(0), ask(1), ask(2));
    let started = Instant::now();
    for n in 3..20 {
        ask(n).await;
    }
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(silent.queries(), 3);
    assert_eq!(working.queries(), 20);
}

#[tokio::test]
async fn refuses_when_no_upstream_answers() {
    let mut config = settings(&[]);
    config.upstreams = vec!["127.0.0.1:1".into(), "not an address".into()];
    let mut server = serve(config).await;

    let response = ask_udp(server.address, &query("example.com", RecordType::A)).await;
    assert_eq!(response.metadata.response_code, ResponseCode::Refused);
    assert_eq!(server.engine.cache_len(), 0);
    assert!(server.events.try_recv().is_err());
}

#[tokio::test]
async fn an_answer_to_another_question_is_ignored() {
    let upstream = FakeUpstream::start(|request, _| {
        let mut forged = reply_with(request, 300, &[[6, 6, 6, 6]]);
        forged.queries[0].name = support::name("evil.example");
        Some(forged)
    })
    .await;
    let working = FakeUpstream::answering(300).await;
    let server = serve(settings(&[&upstream, &working])).await;

    let response = ask_udp(server.address, &query("bank.example", RecordType::A)).await;
    assert_eq!(addresses(&response), ["192.0.2.1"]);
}

#[tokio::test]
async fn blocked_domains_follow_the_configured_response() {
    let upstream = FakeUpstream::answering(300).await;
    let mut server = serve(settings(&[&upstream])).await;
    let request = query("ads.example", RecordType::A);

    let null_ip = ask_udp(server.address, &request).await;
    assert_eq!(addresses(&null_ip), ["0.0.0.0"]);

    server.engine.apply_settings(Settings {
        block_response: BlockResponse::Nxdomain,
        ..settings(&[&upstream])
    });
    let nxdomain = ask_tcp(server.address, &request).await;
    assert_eq!(nxdomain.metadata.response_code, ResponseCode::NXDomain);

    assert_eq!(upstream.queries(), 0);
    assert_eq!(server.engine.blocked(), 2);
    let event = server.events.recv().await.unwrap();
    assert_eq!(event.action, QueryAction::Blocked);
    assert_eq!(event.block_reason, Some("blocklist"));
}

#[tokio::test]
async fn cached_answers_age_expire_and_flush() {
    let upstream = FakeUpstream::answering(3).await;
    let mut config = settings(&[&upstream]);
    config.cache_min_ttl = 0;
    let server = serve(config.clone()).await;
    let ask = async || ask_udp(server.address, &query("example.com", RecordType::A)).await;

    assert_eq!(ask().await.answers[0].ttl, 3);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let aged = ask().await.answers[0].ttl;
    assert!((1..=2).contains(&aged), "{aged}");
    assert_eq!(upstream.queries(), 1);

    tokio::time::sleep(Duration::from_millis(2100)).await;
    ask().await;
    assert_eq!(upstream.queries(), 2);

    server.engine.flush_cache();
    assert_eq!(server.engine.cache_len(), 0);
    ask().await;
    assert_eq!(upstream.queries(), 3);
}

#[tokio::test]
async fn cache_ttl_is_clamped() {
    let upstream = FakeUpstream::answering(1).await;
    let mut config = settings(&[&upstream]);
    config.cache_min_ttl = 60;
    let server = serve(config.clone()).await;
    let ask = async || ask_udp(server.address, &query("example.com", RecordType::A)).await;
    ask().await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    ask().await;
    assert_eq!(upstream.queries(), 1);

    config.cache_min_ttl = 0;
    config.cache_max_ttl = 1;
    server.engine.apply_settings(config);
    server.engine.flush_cache();
    ask().await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    ask().await;
    assert_eq!(upstream.queries(), 3);
}

#[tokio::test]
async fn cache_size_is_bounded_and_can_shrink() {
    let upstream = FakeUpstream::answering(300).await;
    let mut config = settings(&[&upstream]);
    config.cache_max_entries = 160;
    let server = serve(config.clone()).await;
    for number in 0..400 {
        let request = query(&format!("h{number}.example"), RecordType::A);
        ask_udp(server.address, &request).await;
    }
    let len = server.engine.cache_len();
    assert!((100..=160).contains(&len), "{len}");

    config.cache_max_entries = 32;
    server.engine.apply_settings(config);
    assert!(server.engine.cache_len() <= 32);
}

#[tokio::test]
async fn failures_are_not_cached() {
    let upstream = FakeUpstream::start(|request, _| {
        let mut failure = reply(request);
        failure.metadata.response_code = ResponseCode::ServFail;
        Some(failure)
    })
    .await;
    let server = serve(settings(&[&upstream])).await;
    for _ in 0..2 {
        let response = ask_udp(server.address, &query("example.com", RecordType::A)).await;
        assert_eq!(response.metadata.response_code, ResponseCode::ServFail);
    }
    assert_eq!(upstream.queries(), 2);
}

#[tokio::test]
async fn large_answers_use_tcp_upstream_and_are_truncated_for_small_udp_clients() {
    let many = [[10, 0, 0, 1]; 60];
    let upstream = FakeUpstream::start(move |request, tcp| {
        if tcp {
            return Some(reply_with(request, 300, &many));
        }
        let mut truncated = reply(request);
        truncated.metadata.truncation = true;
        Some(truncated)
    })
    .await;
    let server = serve(settings(&[&upstream])).await;
    let small = query("big.example", RecordType::A);
    let mut large = small.clone();
    let mut edns = Edns::new();
    edns.set_max_payload(4096);
    large.set_edns(edns);

    for _ in 0..2 {
        let over_udp = ask_udp(server.address, &small).await;
        assert!(over_udp.metadata.truncation);
        assert_eq!(over_udp.answers.len(), 0);
        let over_tcp = ask_tcp(server.address, &small).await;
        assert!(!over_tcp.metadata.truncation);
        assert_eq!(over_tcp.answers.len(), 60);
        let with_edns = ask_udp(server.address, &large).await;
        assert_eq!(with_edns.answers.len(), 60);
    }
    assert_eq!(upstream.queries(), 1);
}

#[tokio::test]
async fn clients_over_the_rate_limit_are_refused() {
    let upstream = FakeUpstream::answering(300).await;
    let mut config = settings(&[&upstream]);
    config.rate_limit_per_ip = 10;
    let mut server = serve(config).await;

    let mut refused = 0;
    for _ in 0..30 {
        let response = ask_udp(server.address, &query("ads.example", RecordType::A)).await;
        if response.metadata.response_code == ResponseCode::Refused {
            assert_eq!(response.queries.len(), 1);
            refused += 1;
        }
    }
    assert!((15..=20).contains(&refused), "{refused}");
    let mut logged = 0;
    while server.events.try_recv().is_ok() {
        logged += 1;
    }
    assert_eq!(logged, 30 - refused);
}

#[tokio::test]
async fn malformed_queries_are_refused_and_the_server_keeps_answering() {
    let upstream = FakeUpstream::answering(300).await;
    let server = serve(settings(&[&upstream])).await;
    let valid = query("ads.example", RecordType::A);
    let packet = valid.to_vec().unwrap();

    let refused = support::send_udp(server.address, &packet[..packet.len() - 2])
        .await
        .unwrap();
    let refused = Message::from_vec(&refused).unwrap();
    assert_eq!(refused.metadata.response_code, ResponseCode::Refused);
    assert_eq!(refused.metadata.id, valid.metadata.id);
    assert_eq!(ask_udp(server.address, &valid).await.answers.len(), 1);
}

#[tokio::test]
async fn new_upstreams_apply_without_a_restart() {
    let before = FakeUpstream::answering(300).await;
    let after = FakeUpstream::answering(300).await;
    let server = serve(settings(&[&before])).await;
    ask_udp(server.address, &query("one.example", RecordType::A)).await;
    server.engine.apply_settings(settings(&[&after]));
    ask_udp(server.address, &query("two.example", RecordType::A)).await;
    assert_eq!((before.queries(), after.queries()), (1, 1));
}

#[tokio::test]
async fn simultaneous_misses_share_one_exchange_and_keep_client_ids() {
    let upstream = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut config = settings(&[]);
    config.upstreams = vec![upstream.local_addr().unwrap().to_string()];
    let server = serve(config).await;
    let mut clients = JoinSet::new();
    for id in 0..32 {
        let address = server.address;
        clients.spawn(async move {
            let mut request = query("burst.example", RecordType::A);
            request.metadata.id = id;
            let response = ask_udp(address, &request).await;
            assert_eq!(response.metadata.id, id);
            assert_eq!(addresses(&response), ["192.0.2.1"]);
        });
    }
    let mut buf = [0; 512];
    let (len, peer) = tokio::time::timeout(Duration::from_secs(2), upstream.recv_from(&mut buf))
        .await
        .unwrap()
        .unwrap();
    let request = Message::from_vec(&buf[..len]).unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while server.engine.cache_misses() < 32 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let answer = reply_with(&request, 300, &[ANSWER]).to_vec().unwrap();
    upstream.send_to(&answer, peer).await.unwrap();
    while let Some(result) = clients.join_next().await {
        result.unwrap();
    }
    assert_eq!(
        upstream.try_recv_from(&mut buf).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[tokio::test]
async fn hot_answers_refresh_before_expiry_without_delaying_clients() {
    let upstream = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut config = settings(&[]);
    config.upstreams = vec![upstream.local_addr().unwrap().to_string()];
    let server = serve(config).await;
    let ask = async || ask_udp(server.address, &query("hot.example", RecordType::A)).await;
    let respond = async |ip| {
        let mut buf = [0; 512];
        let (len, peer) = upstream.recv_from(&mut buf).await.unwrap();
        let request = Message::from_vec(&buf[..len]).unwrap();
        let answer = reply_with(&request, 60, &[ip]).to_vec().unwrap();
        upstream.send_to(&answer, peer).await.unwrap();
    };
    tokio::time::timeout(Duration::from_secs(2), async {
        tokio::join!(ask(), respond(ANSWER))
    })
    .await
    .unwrap();
    ask().await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(56)).await;
    tokio::time::resume();
    assert_eq!(addresses(&ask().await), ["192.0.2.1"]);
    assert_eq!(addresses(&ask().await), ["192.0.2.1"]);
    tokio::time::timeout(Duration::from_secs(1), respond([192, 0, 2, 2]))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while addresses(&ask().await) != ["192.0.2.2"] {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(server.engine.cache_misses(), 1);
}

#[tokio::test]
async fn pipelined_tcp_queries_overlap_upstream_waits() {
    use tokio::io::AsyncWriteExt;

    tokio::time::timeout(Duration::from_secs(5), async {
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let mut config = settings(&[]);
        config.upstreams = vec![socket.local_addr().unwrap().to_string()];
        let server = serve(config).await;
        let upstream = tokio::spawn(async move {
            let mut replies = JoinSet::new();
            let mut buffer = [0; 4096];
            let mut overlap = false;
            let mut handles = Vec::<tokio::task::AbortHandle>::new();
            for _ in 0..16 {
                let (len, peer) = socket.recv_from(&mut buffer).await.unwrap();
                overlap |= handles.iter().any(|task| !task.is_finished());
                let request = Message::from_vec(&buffer[..len]).unwrap();
                let response = reply_with(&request, 300, &[ANSWER]).to_vec().unwrap();
                let socket = socket.clone();
                handles.push(replies.spawn(async move {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    socket.send_to(&response, peer).await.unwrap();
                }));
            }
            replies.join_all().await;
            overlap
        });
        let mut stream = TcpStream::connect(server.address).await.unwrap();
        stream.set_nodelay(true).unwrap();
        let started = Instant::now();
        for id in 0..16 {
            let mut request = query(&format!("host{id}.example"), RecordType::A);
            request.metadata.id = id;
            support::write_message(&mut stream, &request).await;
        }
        stream.shutdown().await.unwrap();
        for id in 0..16 {
            let response = support::read_message(&mut stream).await;
            assert_eq!(response.metadata.id, id);
            assert_eq!(addresses(&response), ["192.0.2.1"]);
        }
        eprintln!("16 TCP lookups: {:?}", started.elapsed());
        assert!(upstream.await.unwrap());
    })
    .await
    .unwrap();
}
