use std::str::FromStr;

use hickory_proto::{
    op::{Edns, Message, MessageType, OpCode, ResponseCode},
    rr::{Name, RData, Record, RecordType, rdata::SOA},
};
use mydns::{
    dns::wire::{Invalid, Lifetime, Query, age_ttls, write_refused_header},
    model::BlockResponse,
};

mod support;
use support::{name, query, reply, reply_with};

fn blocked(domain: &str, kind: RecordType, response: BlockResponse) -> Message {
    let request = query(domain, kind);
    let packet = request.to_vec().unwrap();
    let mut out = Vec::new();
    Query::parse(&packet)
        .unwrap()
        .write_blocked(response, &mut out);
    let message = Message::from_vec(&out).unwrap();
    assert_eq!(message.metadata.id, request.metadata.id);
    assert_eq!(message.metadata.message_type, MessageType::Response);
    assert!(message.metadata.recursion_desired);
    assert!(message.metadata.recursion_available);
    assert_eq!(message.queries, request.queries);
    message
}

#[test]
fn reads_domain_and_type() {
    let packet = query("Www.Example.COM", RecordType::HTTPS)
        .to_vec()
        .unwrap();
    let parsed = Query::parse(&packet).unwrap();
    assert_eq!(parsed.domain(), "www.example.com");
    assert_eq!(parsed.qtype, 65);
    assert_eq!(parsed.udp_size, 512);

    let root = query(".", RecordType::NS).to_vec().unwrap();
    assert_eq!(Query::parse(&root).unwrap().domain(), ".");
}

#[test]
fn escapes_bytes_that_would_be_ambiguous_or_unprintable() {
    let mut packet = query("abcd.example", RecordType::A).to_vec().unwrap();
    packet[13..17].copy_from_slice(b"\0.\\\xff");
    let domain = Query::parse(&packet).unwrap().domain();
    assert_eq!(domain, "\\000\\.\\\\\\255.example");
}

#[test]
fn reads_the_edns_payload_size() {
    let mut message = query("example.com", RecordType::A);
    let mut edns = Edns::new();
    edns.set_max_payload(1232);
    message.set_edns(edns);
    let packet = message.to_vec().unwrap();
    assert_eq!(Query::parse(&packet).unwrap().udp_size, 1232);
}

#[test]
fn responses_and_fragments_are_ignored_and_malformed_queries_refused() {
    let packet = query("example.com", RecordType::A).to_vec().unwrap();
    assert_eq!(Query::parse(&packet[..11]).unwrap_err(), Invalid::Ignore);
    let mut response = packet.clone();
    response[2] |= 0x80;
    assert_eq!(Query::parse(&response).unwrap_err(), Invalid::Ignore);

    let truncated = &packet[..packet.len() - 3];
    assert_eq!(Query::parse(truncated).unwrap_err(), Invalid::Refuse);
    let mut two_questions = packet.clone();
    two_questions[5] = 2;
    assert_eq!(Query::parse(&two_questions).unwrap_err(), Invalid::Refuse);
    let mut compressed = packet.clone();
    compressed[12] = 0xc0;
    assert_eq!(Query::parse(&compressed).unwrap_err(), Invalid::Refuse);

    let mut out = Vec::new();
    write_refused_header(truncated, &mut out);
    let refused = Message::from_vec(&out).unwrap();
    assert_eq!(refused.metadata.response_code, ResponseCode::Refused);
    assert_eq!(out[..2], packet[..2]);
}

#[test]
fn null_ip_answers_with_the_unspecified_address() {
    let a = blocked("ads.example", RecordType::A, BlockResponse::NullIp);
    assert_eq!(a.metadata.response_code, ResponseCode::NoError);
    assert_eq!(support::addresses(&a), ["0.0.0.0"]);
    assert_eq!(a.answers[0].name, name("ads.example"));
    assert_eq!(a.answers[0].ttl, 60);

    let aaaa = blocked("ads.example", RecordType::AAAA, BlockResponse::NullIp);
    assert_eq!(support::addresses(&aaaa), ["::"]);

    let https = blocked("ads.example", RecordType::HTTPS, BlockResponse::NullIp);
    assert_eq!(https.metadata.response_code, ResponseCode::NoError);
    assert_eq!(https.answers, []);
}

#[test]
fn nxdomain_answers_without_records() {
    for kind in [RecordType::A, RecordType::AAAA, RecordType::TXT] {
        let message = blocked("ads.example", kind, BlockResponse::Nxdomain);
        assert_eq!(message.metadata.response_code, ResponseCode::NXDomain);
        assert_eq!(message.answers, []);
    }
}

#[test]
fn cache_lifetime_is_the_lowest_answer_ttl() {
    let request = query("example.com", RecordType::A);
    let mut response = reply_with(&request, 900, &[[1, 1, 1, 1]]);
    response.add_answer(reply_with(&request, 300, &[[2, 2, 2, 2]]).answers.remove(0));
    response.set_edns(Edns::new());
    let mut packet = response.to_vec().unwrap();

    let lifetime = Lifetime::of(&packet).unwrap();
    assert_eq!(lifetime.ttl, 300);
    assert_eq!(lifetime.ttl_offsets.len(), 2);

    age_ttls(&mut packet, &lifetime.ttl_offsets, 400);
    let aged = Message::from_vec(&packet).unwrap();
    let ttls: Vec<_> = aged.answers.iter().map(|record| record.ttl).collect();
    assert_eq!(ttls, [500, 0]);
}

#[test]
fn negative_answers_use_the_soa_minimum() {
    let mut response = reply(&query("missing.example", RecordType::A));
    response.metadata.response_code = ResponseCode::NXDomain;
    let soa = SOA::new(
        Name::from_str("ns.example.").unwrap(),
        Name::from_str("root.example.").unwrap(),
        1,
        2,
        3,
        4,
        120,
    );
    response.add_authority(Record::from_rdata(name("example"), 3600, RData::SOA(soa)));
    let lifetime = Lifetime::of(&response.to_vec().unwrap()).unwrap();
    assert_eq!(lifetime.ttl, 120);
}

#[test]
fn failures_and_truncated_answers_are_not_cacheable() {
    let request = query("example.com", RecordType::A);
    let mut failure = reply(&request);
    failure.metadata.response_code = ResponseCode::ServFail;
    assert_eq!(Lifetime::of(&failure.to_vec().unwrap()), None);
    let mut truncated = reply(&request);
    truncated.metadata.truncation = true;
    assert_eq!(Lifetime::of(&truncated.to_vec().unwrap()), None);
}

#[test]
fn arbitrary_bytes_never_panic() {
    let mut message = reply_with(&query("a.example.com", RecordType::A), 60, &[[1; 4]; 3]);
    message.set_edns(Edns::new());
    let valid = message.to_vec().unwrap();
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as usize
    };
    let mut out = Vec::new();
    for _ in 0..200_000 {
        let mut packet = valid.clone();
        for _ in 0..random() % 6 {
            let at = random() % packet.len();
            packet[at] = random() as u8;
        }
        packet.truncate(random() % (packet.len() + 1));
        if packet.len() >= 12 {
            if let Some(lifetime) = Lifetime::of(&packet) {
                age_ttls(&mut packet.clone(), &lifetime.ttl_offsets, 1);
            }
            packet[2] &= 0x7f;
        }
        if let Ok(query) = Query::parse(&packet) {
            query.domain();
            query.cache_key();
            query.write_blocked(BlockResponse::NullIp, &mut out);
            Message::from_vec(&out).unwrap();
            if query.is_answered_by(&valid) {
                query.adopt(&mut valid.clone());
            }
        }
    }
    assert_eq!(message.metadata.op_code, OpCode::Query);
}
