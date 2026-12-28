//! Block decisions: blocklist parsing, the compact domain index and custom
//! allow/deny rules.
//!
//! Lookups are synchronous and lock-free. Reloads build a new index and swap it
//! in, so queries never wait for one.

mod index;
mod parser;
mod rules;

use std::{borrow::Cow, sync::Arc};

use arc_swap::ArcSwap;

pub use index::{DomainIndex, IndexBuilder};
pub use parser::ListParser;
pub use rules::{RuleSet, compile_regex};

const BLOCKLIST: &str = "blocklist";
const CUSTOM_RULE: &str = "custom_rule";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockDecision {
    pub blocked: bool,
    pub reason: Option<&'static str>,
}

impl BlockDecision {
    const ALLOWED: Self = Self {
        blocked: false,
        reason: None,
    };

    const fn blocked_by(reason: &'static str) -> Self {
        Self {
            blocked: true,
            reason: Some(reason),
        }
    }
}

#[derive(Default)]
pub struct Filter {
    blocklist: ArcSwap<DomainIndex>,
    rules: ArcSwap<RuleSet>,
}

impl Filter {
    pub fn check(&self, domain: &str) -> BlockDecision {
        match self.rules.load().blocks(domain) {
            Some(true) => BlockDecision::blocked_by(CUSTOM_RULE),
            Some(false) => BlockDecision::ALLOWED,
            None if self.blocklist.load().blocks(domain) => BlockDecision::blocked_by(BLOCKLIST),
            None => BlockDecision::ALLOWED,
        }
    }

    pub fn set_blocklist(&self, index: DomainIndex) {
        self.blocklist.store(Arc::new(index));
    }

    pub fn set_rules(&self, rules: RuleSet) {
        self.rules.store(Arc::new(rules));
    }

    pub fn blocklist_len(&self) -> usize {
        self.blocklist.load().len()
    }
}

pub fn normalize_domain(domain: &str) -> Cow<'_, str> {
    let domain = domain.trim();
    let domain = domain.strip_suffix('.').unwrap_or(domain);
    if !domain.is_ascii()
        && let Ok(ascii) = idna::domain_to_ascii(domain)
    {
        return Cow::Owned(ascii);
    }
    if domain.bytes().any(|byte| byte.is_ascii_uppercase()) || !domain.is_ascii() {
        return Cow::Owned(domain.to_lowercase());
    }
    Cow::Borrowed(domain)
}

struct Suffix<'a> {
    text: &'a str,
    whole: bool,
    single_label: bool,
}

impl Suffix<'_> {
    fn is_covered_by_exact_entry(&self) -> bool {
        self.whole || !self.single_label
    }
}

fn suffixes(domain: &str) -> impl Iterator<Item = Suffix<'_>> {
    let mut start = Some(0);
    std::iter::from_fn(move || {
        let at = start?;
        let text = &domain[at..];
        let dot = text.find('.');
        start = dot.map(|dot| at + dot + 1);
        Some(Suffix {
            text,
            whole: at == 0,
            single_label: dot.is_none(),
        })
    })
}
