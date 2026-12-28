use std::borrow::Cow;

use super::normalize_domain;
use crate::model::BlocklistFormat;

const MAX_LINE_LEN: usize = 4096;

pub struct ListParser {
    format: BlocklistFormat,
    partial: Vec<u8>,
}

impl ListParser {
    pub fn new(format: BlocklistFormat) -> Self {
        Self {
            format,
            partial: Vec::new(),
        }
    }

    pub fn push(&mut self, chunk: &[u8], mut emit: impl FnMut(&str)) {
        let mut lines = chunk.split(|&byte| byte == b'\n');
        let last = lines.next_back().unwrap_or_default();
        for line in lines {
            if self.partial.is_empty() {
                parse_line(line, self.format, &mut emit);
            } else {
                self.extend_partial(line);
                parse_line(&self.partial, self.format, &mut emit);
                self.partial.clear();
            }
        }
        self.extend_partial(last);
    }

    pub fn finish(self, mut emit: impl FnMut(&str)) {
        parse_line(&self.partial, self.format, &mut emit);
    }

    fn extend_partial(&mut self, bytes: &[u8]) {
        let room = (MAX_LINE_LEN + 1).saturating_sub(self.partial.len());
        self.partial
            .extend_from_slice(&bytes[..bytes.len().min(room)]);
    }
}

fn parse_line(line: &[u8], format: BlocklistFormat, emit: &mut impl FnMut(&str)) {
    if line.len() > MAX_LINE_LEN {
        return;
    }
    let line: Cow<str> = String::from_utf8_lossy(line);
    let line = line.trim();
    if line.is_empty() || line.starts_with(['#', '!']) {
        return;
    }
    let entry = match format {
        BlocklistFormat::Hosts => line.split_whitespace().nth(1),
        BlocklistFormat::Domains => Some(line),
        BlocklistFormat::Adblock => adblock_domain(line),
    };
    let Some(entry) = entry else { return };
    let domain = normalize_domain(entry);
    if !domain.is_empty() && !domain.starts_with('#') && !domain.contains(char::is_whitespace) {
        emit(&domain);
    }
}

fn adblock_domain(line: &str) -> Option<&str> {
    let anchored = line
        .strip_prefix("||")
        .or_else(|| line.strip_prefix("|http://"))
        .or_else(|| line.strip_prefix("|https://"));
    if let Some(rest) = anchored {
        let end = rest.find(['/', '|', '^'])?;
        return (end > 0 && rest[end..].starts_with('^')).then(|| &rest[..end]);
    }
    let (domain, _) = line.split_once('$')?;
    let (_, tld) = domain.rsplit_once('.')?;
    let valid = domain.len() > tld.len() + 1
        && tld.len() >= 2
        && tld.bytes().all(|byte| byte.is_ascii_alphabetic())
        && domain
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'));
    valid.then_some(domain)
}
