use std::fmt::Write;

use smallvec::SmallVec;

use crate::model::BlockResponse;

pub const HEADER_LEN: usize = 12;
pub const MIN_UDP_SIZE: usize = 512;
/// Holds nearly every query without a heap allocation. The allocator of musl
/// has one global lock, which forwarded queries would otherwise queue for.
pub type PacketBuf = SmallVec<[u8; 128]>;

const MAX_NAME_LEN: usize = 255;
const BLOCKED_TTL: u32 = 60;

pub const TYPE_A: u16 = 1;
const TYPE_SOA: u16 = 6;
pub const TYPE_AAAA: u16 = 28;
const TYPE_OPT: u16 = 41;
const CLASS_IN: u16 = 1;

const FLAG_RESPONSE: u8 = 0x80;
const FLAG_TRUNCATED: u8 = 0x02;
const FLAG_RECURSION_DESIRED: u8 = 0x01;
const FLAG_RECURSION_AVAILABLE: u8 = 0x80;
const FLAG_CHECKING_DISABLED: u8 = 0x10;
const OPCODE_MASK: u8 = 0x78;

const RCODE_NO_ERROR: u8 = 0;
const RCODE_NXDOMAIN: u8 = 3;
const RCODE_REFUSED: u8 = 5;

#[derive(Debug, PartialEq, Eq)]
pub enum Invalid {
    Ignore,
    Refuse,
}

#[derive(Debug, Clone, Copy)]
pub struct Query<'a> {
    packet: &'a [u8],
    question_end: usize,
    pub qtype: u16,
    qclass: u16,
    pub udp_size: usize,
    dnssec_ok: bool,
}

impl<'a> Query<'a> {
    pub fn parse(packet: &'a [u8]) -> Result<Self, Invalid> {
        if packet.len() < HEADER_LEN || packet[2] & FLAG_RESPONSE != 0 {
            return Err(Invalid::Ignore);
        }
        if packet[2] & OPCODE_MASK != 0 || u16_at(packet, 4) != Some(1) {
            return Err(Invalid::Refuse);
        }
        let name_end = question_name_end(packet).ok_or(Invalid::Refuse)?;
        let qtype = u16_at(packet, name_end).ok_or(Invalid::Refuse)?;
        let qclass = u16_at(packet, name_end + 2).ok_or(Invalid::Refuse)?;
        let mut query = Self {
            packet,
            question_end: name_end + 4,
            qtype,
            qclass,
            udp_size: MIN_UDP_SIZE,
            dnssec_ok: false,
        };
        for record in Records::new(packet, query.question_end) {
            let Some(record) = record else { break };
            if record.kind == TYPE_OPT {
                query.udp_size = usize::from(record.class).max(MIN_UDP_SIZE);
                query.dnssec_ok = record.ttl & 0x8000 != 0;
            }
        }
        Ok(query)
    }

    pub fn packet(&self) -> &'a [u8] {
        self.packet
    }

    pub fn question(&self) -> &'a [u8] {
        &self.packet[HEADER_LEN..self.question_end]
    }

    pub fn domain(&self) -> String {
        let mut domain = String::with_capacity(self.question_end - HEADER_LEN);
        let mut rest = self.question();
        while let [len, tail @ ..] = rest {
            let (label, tail) = tail.split_at(usize::from(*len));
            if label.is_empty() {
                break;
            }
            if !domain.is_empty() {
                domain.push('.');
            }
            for &byte in label {
                match byte {
                    b'.' | b'\\' => {
                        domain.push('\\');
                        domain.push(byte.into());
                    }
                    0x21..=0x7e => domain.push(byte.to_ascii_lowercase().into()),
                    _ => {
                        let _ = write!(domain, "\\{byte:03}");
                    }
                }
            }
            rest = tail;
        }
        if domain.is_empty() {
            domain.push('.');
        }
        domain
    }

    pub fn cache_key(&self) -> CacheKey {
        let mut key = CacheKey {
            bytes: [0; MAX_NAME_LEN + 5],
            len: 1,
        };
        let checking_disabled = self.packet[3] & FLAG_CHECKING_DISABLED != 0;
        key.bytes[0] = u8::from(self.dnssec_ok) | u8::from(checking_disabled) << 1;
        for &byte in self.question() {
            key.bytes[key.len] = byte.to_ascii_lowercase();
            key.len += 1;
        }
        key
    }

    pub fn write_blocked(&self, response: BlockResponse, out: &mut Vec<u8>) {
        if response == BlockResponse::Nxdomain {
            return self.write_empty(RCODE_NXDOMAIN, out);
        }
        self.write_empty(RCODE_NO_ERROR, out);
        let address: &[u8] = match self.qtype {
            TYPE_A => &[0; 4],
            TYPE_AAAA => &[0; 16],
            _ => return,
        };
        if self.qclass != CLASS_IN {
            return;
        }
        out[7] = 1;
        out.extend_from_slice(&[0xc0, HEADER_LEN as u8]);
        out.extend_from_slice(&self.qtype.to_be_bytes());
        out.extend_from_slice(&CLASS_IN.to_be_bytes());
        out.extend_from_slice(&BLOCKED_TTL.to_be_bytes());
        out.extend_from_slice(&(address.len() as u16).to_be_bytes());
        out.extend_from_slice(address);
    }

    pub fn write_refused(&self, out: &mut Vec<u8>) {
        self.write_empty(RCODE_REFUSED, out);
    }

    fn write_empty(&self, rcode: u8, out: &mut Vec<u8>) {
        write_header(self.packet, rcode, out);
        out[5] = 1;
        out.extend_from_slice(self.question());
    }

    pub fn adopt(&self, response: &mut [u8]) {
        response[..2].copy_from_slice(&self.packet[..2]);
        response[2] =
            response[2] & !FLAG_RECURSION_DESIRED | self.packet[2] & FLAG_RECURSION_DESIRED;
        response[HEADER_LEN..self.question_end].copy_from_slice(self.question());
    }

    pub fn fit_udp(&self, response: &mut Vec<u8>) {
        if response.len() > self.udp_size {
            response.truncate(self.question_end);
            response[2] |= FLAG_TRUNCATED;
            response[6..HEADER_LEN].fill(0);
        }
    }

    pub fn is_answered_by(&self, response: &[u8]) -> bool {
        is_answer_to(self.question(), response)
    }
}

pub fn is_answer_to(question: &[u8], response: &[u8]) -> bool {
    response
        .get(HEADER_LEN..HEADER_LEN + question.len())
        .is_some_and(|answered| same_question(question, answered))
        && response[2] & FLAG_RESPONSE != 0
        && u16_at(response, 4) == Some(1)
}

fn same_question(a: &[u8], b: &[u8]) -> bool {
    let name = a.len() - 4;
    a[..name].eq_ignore_ascii_case(&b[..name]) && a[name..] == b[name..]
}

pub struct CacheKey {
    bytes: [u8; MAX_NAME_LEN + 5],
    len: usize,
}

impl CacheKey {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

pub fn write_refused_header(packet: &[u8], out: &mut Vec<u8>) {
    write_header(packet, RCODE_REFUSED, out);
}

fn write_header(packet: &[u8], rcode: u8, out: &mut Vec<u8>) {
    let flags = FLAG_RESPONSE | packet[2] & (OPCODE_MASK | FLAG_RECURSION_DESIRED);
    out.clear();
    out.extend_from_slice(&packet[..2]);
    out.extend_from_slice(&[flags, FLAG_RECURSION_AVAILABLE | rcode]);
    out.resize(HEADER_LEN, 0);
}

pub fn is_truncated(response: &[u8]) -> bool {
    response[2] & FLAG_TRUNCATED != 0
}

pub type TtlOffsets = SmallVec<[u16; 8]>;

#[derive(Debug, PartialEq, Eq)]
pub struct Lifetime {
    pub ttl: u32,
    pub ttl_offsets: TtlOffsets,
}

impl Lifetime {
    pub fn of(response: &[u8]) -> Option<Self> {
        if !matches!(response[3] & 0x0f, RCODE_NO_ERROR | RCODE_NXDOMAIN) || is_truncated(response)
        {
            return None;
        }
        let answers = usize::from(u16_at(response, 6)?);
        let mut ttl_offsets = TtlOffsets::new();
        let mut answer_ttl = None;
        let mut negative_ttl = None;
        let question_end = question_name_end(response)? + 4;
        for (index, record) in Records::new(response, question_end).enumerate() {
            let record = record?;
            if record.kind == TYPE_OPT {
                continue;
            }
            ttl_offsets.push(u16::try_from(record.ttl_offset).ok()?);
            if index < answers {
                answer_ttl = Some(answer_ttl.unwrap_or(u32::MAX).min(record.ttl));
            } else if record.kind == TYPE_SOA && record.data.len() >= 4 {
                let minimum = u32_at(record.data, record.data.len() - 4)?;
                negative_ttl = Some(record.ttl.min(minimum));
            }
        }
        Some(Self {
            ttl: answer_ttl.or(negative_ttl).unwrap_or(0),
            ttl_offsets,
        })
    }
}

pub fn age_ttls(response: &mut [u8], ttl_offsets: &[u16], elapsed: u32) {
    for &offset in ttl_offsets {
        let offset = usize::from(offset);
        if let Some(ttl) = u32_at(response, offset) {
            let aged = ttl.saturating_sub(elapsed);
            response[offset..offset + 4].copy_from_slice(&aged.to_be_bytes());
        }
    }
}

struct Record<'a> {
    kind: u16,
    class: u16,
    ttl: u32,
    ttl_offset: usize,
    data: &'a [u8],
}

struct Records<'a> {
    packet: &'a [u8],
    offset: usize,
    remaining: usize,
}

impl<'a> Records<'a> {
    fn new(packet: &'a [u8], offset: usize) -> Self {
        let count = |at| usize::from(u16_at(packet, at).unwrap_or(0));
        Self {
            packet,
            offset,
            remaining: count(6) + count(8) + count(10),
        }
    }

    fn read(&mut self) -> Option<Record<'a>> {
        let fixed = skip_name(self.packet, self.offset)?;
        let len = usize::from(u16_at(self.packet, fixed + 8)?);
        let start = fixed + 10;
        let data = self.packet.get(start..start + len)?;
        self.offset = start + len;
        Some(Record {
            kind: u16_at(self.packet, fixed)?,
            class: u16_at(self.packet, fixed + 2)?,
            ttl: u32_at(self.packet, fixed + 4)?,
            ttl_offset: fixed + 4,
            data,
        })
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = Option<Record<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        self.remaining = self.remaining.checked_sub(1)?;
        let record = self.read();
        if record.is_none() {
            self.remaining = 0;
        }
        Some(record)
    }
}

fn question_name_end(packet: &[u8]) -> Option<usize> {
    let mut offset = HEADER_LEN;
    loop {
        let len = usize::from(*packet.get(offset)?);
        offset += 1 + len;
        if len > 63 || offset - HEADER_LEN > MAX_NAME_LEN {
            return None;
        }
        if len == 0 {
            return Some(offset);
        }
    }
}

fn skip_name(packet: &[u8], mut offset: usize) -> Option<usize> {
    loop {
        match *packet.get(offset)? {
            0 => return Some(offset + 1),
            len @ 1..=63 => offset += 1 + usize::from(len),
            0xc0.. => return Some(offset + 2),
            _ => return None,
        }
    }
}

fn u16_at(packet: &[u8], offset: usize) -> Option<u16> {
    let bytes = packet.get(offset..offset + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn u32_at(packet: &[u8], offset: usize) -> Option<u32> {
    let bytes = packet.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
