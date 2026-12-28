use mydns::{
    filter::{BlockDecision, DomainIndex, Filter, IndexBuilder, ListParser, RuleSet},
    model::{BlocklistFormat, PatternType, Rule, RuleType, Timestamp},
};

const ALLOWED: BlockDecision = BlockDecision {
    blocked: false,
    reason: None,
};

fn blocked_by(reason: &'static str) -> BlockDecision {
    BlockDecision {
        blocked: true,
        reason: Some(reason),
    }
}

fn index(entries: &[&str]) -> DomainIndex {
    let mut builder = IndexBuilder::default();
    for entry in entries {
        builder.insert(entry);
    }
    builder.build()
}

fn parse(format: BlocklistFormat, content: &str) -> Vec<String> {
    let whole = parse_in_chunks(format, content, content.len().max(1));
    for size in [1, 2, 7] {
        assert_eq!(parse_in_chunks(format, content, size), whole);
    }
    whole
}

fn parse_in_chunks(format: BlocklistFormat, content: &str, size: usize) -> Vec<String> {
    let mut parser = ListParser::new(format);
    let mut domains = Vec::new();
    for chunk in content.as_bytes().chunks(size) {
        parser.push(chunk, |domain| domains.push(domain.into()));
    }
    parser.finish(|domain| domains.push(domain.into()));
    domains
}

fn rule(kind: RuleType, pattern_type: PatternType, pattern: &str, priority: i64) -> Rule {
    Rule {
        id: String::new(),
        kind,
        pattern: pattern.into(),
        pattern_type,
        comment: None,
        enabled: true,
        priority,
        created_at: Timestamp::from_millis(0),
    }
}

#[test]
fn parses_hosts_files() {
    let content = "# comment\r\n0.0.0.0 Ads.Example.com # inline\n\n  127.0.0.1\ttracker.example.\n0.0.0.0\n! note\n0.0.0.0 last.example";
    assert_eq!(
        parse(BlocklistFormat::Hosts, content),
        ["ads.example.com", "tracker.example", "last.example"]
    );
}

#[test]
fn parses_domain_lists() {
    let content = "# OISD\nads.example\n*.Wild.example\nb\u{fc}cher.example\nnot a domain\n";
    assert_eq!(
        parse(BlocklistFormat::Domains, content),
        ["ads.example", "*.wild.example", "xn--bcher-kva.example"]
    );
}

#[test]
fn parses_adblock_lists() {
    let content = "\
[Adblock Plus 2.0]
! Title
||ads.example^
||cdn.example^$third-party
|http://plain.example^
|https://secure.example^
anchor.example$
@@||allowed.example^
||path.example/banner^
||noend.example
example.com##.banner
wild*.example$
";
    assert_eq!(
        parse(BlocklistFormat::Adblock, content),
        [
            "ads.example",
            "cdn.example",
            "plain.example",
            "secure.example",
            "anchor.example"
        ]
    );
}

#[test]
fn overlong_lines_are_skipped() {
    let content = format!("{}.example\nads.example\n", "a".repeat(100_000));
    assert_eq!(parse(BlocklistFormat::Domains, &content), ["ads.example"]);
}

#[test]
fn entries_also_block_subdomains() {
    let index = index(&["ads.example.com", "*.wild.example"]);
    for domain in [
        "ads.example.com",
        "a.b.ads.example.com",
        "wild.example",
        "x.wild.example",
    ] {
        assert!(index.blocks(domain), "{domain}");
    }
    for domain in [
        "example.com",
        "badads.example.com",
        "ads.example.com.evil",
        "notwild.example",
        "com",
        ".",
        "",
    ] {
        assert!(!index.blocks(domain), "{domain}");
    }
    assert!(!DomainIndex::default().blocks("ads.example.com"));
}

#[test]
fn a_single_label_blocks_its_subdomains_only_as_a_wildcard() {
    let index = index(&["localhost", "*.zip"]);
    assert!(index.blocks("localhost"));
    assert!(!index.blocks("app.localhost"));
    assert!(index.blocks("zip"));
    assert!(index.blocks("invoice.zip"));
}

#[test]
fn counts_distinct_entries() {
    let index = index(&["a.example", "a.example", "*.a.example", "b.example", ""]);
    assert_eq!(index.len(), 3);
}

#[test]
fn large_lists_stay_exact_and_compact() {
    const ENTRIES: usize = 310_000;
    let domain = |n: usize| {
        let word = n.wrapping_mul(0x9e37_79b9) & 0xffff_ffff;
        format!("{word:x}-{n}.tracker{}.example", n % 977)
    };
    let mut builder = IndexBuilder::default();
    for n in 0..ENTRIES {
        builder.insert(&domain(n));
    }
    let index = builder.build();

    assert_eq!(index.len(), ENTRIES);
    for n in (0..ENTRIES).step_by(7) {
        assert!(index.blocks(&domain(n)));
        assert!(!index.blocks(&format!("x{}", domain(n))));
    }
    let raw: usize = (0..ENTRIES).map(|n| domain(n).len()).sum();
    let overhead = (index.memory_usage() - raw) as f64 / ENTRIES as f64;
    assert!(overhead < 13.0, "{overhead} bytes per entry");
}

#[test]
fn rules_override_the_blocklist() {
    use PatternType::{Exact, Regex, Wildcard};
    use RuleType::{Allow, Deny};
    let filter = Filter::default();
    filter.set_blocklist(index(&["ads.example", "cdn.example"]));
    filter.set_rules(RuleSet::new(&[
        rule(Allow, Exact, "good.ads.example", 0),
        rule(Allow, Wildcard, "*.cdn.example", 0),
        rule(Deny, Exact, "Denied.example.", 0),
        rule(Deny, Wildcard, "*.wild.example", 0),
        rule(Deny, Regex, r"^track\d+\.", 0),
        rule(Deny, Regex, "(unclosed", 0),
        rule(Deny, Regex, r"look(?=ahead)", 0),
    ]));

    for domain in ["good.ads.example", "x.good.ads.example", "cdn.example"] {
        assert_eq!(filter.check(domain), ALLOWED, "{domain}");
    }
    assert_eq!(filter.check("ads.example"), blocked_by("blocklist"));
    for domain in [
        "denied.example",
        "sub.denied.example",
        "a.wild.example",
        "wild.example",
        "track42.example",
    ] {
        assert_eq!(filter.check(domain), blocked_by("custom_rule"), "{domain}");
    }
    assert_eq!(filter.check("www.example"), ALLOWED);
}

#[test]
fn regexes_ignore_case_and_disabled_rules_are_skipped() {
    let regex = rule(RuleType::Deny, PatternType::Regex, "TRACK", 0);
    let mut disabled = rule(RuleType::Deny, PatternType::Exact, "off.example", 0);
    disabled.enabled = false;
    let rules = RuleSet::new(&[regex, disabled]);
    assert_eq!(rules.blocks("track.example"), Some(true));
    assert_eq!(rules.blocks("off.example"), None);
}

#[test]
fn a_regex_can_be_written_between_slashes() {
    let blocks = |pattern: &str, domain: &str| {
        let regex = rule(RuleType::Deny, PatternType::Regex, pattern, 0);
        RuleSet::new(&[regex]).blocks(domain)
    };
    assert_eq!(blocks(r"/^ads\./", "ads.example"), Some(true));
    assert_eq!(blocks(r"/^ads\./", "x.ads.example"), None);
    for pattern in ["/", "//"] {
        assert_eq!(blocks(pattern, "ads.example"), None, "{pattern}");
    }
}

#[test]
fn allow_wins_at_equal_priority_and_higher_priority_wins_otherwise() {
    use PatternType::{Exact, Regex, Wildcard};
    use RuleType::{Allow, Deny};
    for (deny, allow) in [
        (Exact, Wildcard),
        (Exact, Regex),
        (Regex, Exact),
        (Wildcard, Regex),
        (Regex, Regex),
        (Exact, Exact),
    ] {
        let blocks = |deny_priority, allow_priority| {
            RuleSet::new(&[
                rule(Deny, deny, "site.example", deny_priority),
                rule(Allow, allow, "site.example", allow_priority),
            ])
            .blocks("site.example")
        };
        assert_eq!(blocks(0, 0), Some(false), "{deny:?} {allow:?}");
        assert_eq!(blocks(1, 0), Some(true), "{deny:?} {allow:?}");
        assert_eq!(blocks(1, 2), Some(false), "{deny:?} {allow:?}");
    }
}

#[test]
fn grouped_regexes_preserve_priority_and_ignore_invalid_patterns() {
    use PatternType::Regex;
    use RuleType::{Allow, Deny};
    let rules = RuleSet::new(&[
        rule(Deny, Regex, "ads", 1),
        rule(Allow, Regex, "trusted", 1),
        rule(Deny, Regex, "[", 1),
        rule(Deny, Regex, "TRACK", 1),
        rule(Allow, Regex, "safe", 1),
        rule(Deny, Regex, "override", 2),
    ]);
    assert_eq!(rules.blocks("ads.example"), Some(true));
    assert_eq!(rules.blocks("track.example"), Some(true));
    assert_eq!(rules.blocks("trusted.ads.example"), Some(false));
    assert_eq!(rules.blocks("safe.track.example"), Some(false));
    assert_eq!(rules.blocks("override.safe.example"), Some(true));
    assert_eq!(rules.blocks("other.example"), None);
}
