import type { BlocklistSource, BlocklistStatus } from "@mydns/shared";

export interface BlocklistFixture {
  label: string;
  sources: BlocklistSource[] | null;
  status: BlocklistStatus;
}

const SYNCED_AT = "2026-12-24T03:00:12Z";
const HAGEZI = "https://raw.example.com/hagezi/dns-blocklists/main/wildcard";

const source = (id: number, fields: Partial<BlocklistSource>): BlocklistSource => ({
  _id: id.toString(16).padStart(24, "0"),
  name: "Liste",
  url: "https://lists.example.com/hosts",
  enabled: true,
  format: "domains",
  lastSyncAt: SYNCED_AT,
  lastSyncStatus: "ok",
  entryCount: 0,
  schedule: "daily",
  ...fields,
});

const demo = [
  source(1, { name: "OISD Big", url: "https://big.oisd.nl/domainswild", entryCount: 218_101 }),
  source(2, {
    name: "Steven Black Unified",
    url: "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts",
    format: "hosts",
    entryCount: 91_988,
  }),
];

const worst = [
  source(1, {
    name: "HaGeZi Multi PRO++ : publicités, pistage, télémétrie, hameçonnage et logiciels malveillants (maison)",
    url: `${HAGEZI}/pro.plus-onlydomains.txt`,
    lastSyncStatus: "error",
    entryCount: 12_345_678,
  }),
  source(2, {
    name: "Pro",
    url: "https://git.example.com/api/v4/projects/homelab%2Fdns-blocklists/repository/files/lists%2Fproduction%2Fcombined-domains.txt/raw?ref=main&private_token=glpat-EXAMPLE",
    entryCount: 1,
  }),
  source(3, { name: "T", url: "http://a.test", format: "hosts", lastSyncStatus: "pending" }),
  source(4, {
    name: "https://raw.example.com/hagezi/dns-blocklists/main/adblock/threat-intelligence-feeds.medium.txt",
    url: "https://raw.example.com/hagezi/dns-blocklists/main/adblock/threat-intelligence-feeds.medium.txt",
    format: "adblock",
    enabled: false,
    entryCount: 1284,
  }),
  source(5, {
    name: "Jugendschutz & Glücksspielwerbungsblockierliste",
    url: `${HAGEZI}/gambling.medium-onlydomains.txt`,
    lastSyncStatus: "error",
    entryCount: 91_988,
  }),
  source(6, {
    name: "قائمة حظر الإعلانات (عربي)",
    url: `${HAGEZI}/gambling.mini-onlydomains.txt`,
    entryCount: 23_541,
  }),
];

const first = source(1, {
  name: "Ma liste",
  url: "https://lists.example.com/perso.txt",
  lastSyncAt: null,
  lastSyncStatus: "pending",
  entryCount: 1,
});

const many = Array.from({ length: 1000 }, (_, i) => {
  const template = worst[i % worst.length] ?? first;
  return { ...template, _id: i.toString(16).padStart(24, "0") };
});

const synced = (entryCount: number): BlocklistStatus => ({
  syncing: false,
  lastSyncAt: SYNCED_AT,
  entryCount,
});

export const BLOCKLIST_FIXTURES = new Map<string, BlocklistFixture>([
  ["demo", { label: "Demo data", sources: demo, status: synced(285_412) }],
  ["worst", { label: "Worst case", sources: worst, status: synced(12_345_678) }],
  [
    "empty",
    { label: "Empty", sources: [], status: { syncing: false, lastSyncAt: null, entryCount: 0 } },
  ],
  [
    "one",
    { label: "One", sources: [first], status: { syncing: true, lastSyncAt: null, entryCount: 1 } },
  ],
  ["many", { label: "1,000 rows", sources: many, status: synced(12_345_678) }],
  ["error", { label: "API error", sources: null, status: synced(285_412) }],
]);
