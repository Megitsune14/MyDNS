import { execFile, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, statSync, statfsSync, writeFileSync } from "node:fs";
import { cpus } from "node:os";
import { fileURLToPath } from "node:url";
import { parseArgs, promisify } from "node:util";

const { values: options } = parseArgs({
  options: {
    quick: { type: "boolean", default: false },
    only: { type: "string", default: "" },
    "skip-build": { type: "boolean", default: false },
    "server-cpus": { type: "string", default: "0-3" },
    "other-cpus": { type: "string", default: "4-7" },
    memory: { type: "string", default: "1g" },
    "min-free-gb": { type: "string", default: "30" },
    out: { type: "string", default: "" },
  },
});

const root = fileURLToPath(new URL("..", import.meta.url));
const listsDir = fileURLToPath(new URL("results/lists/", import.meta.url));
const run = promisify(execFile);
const PREFIX = "mydns-bench";
const NETWORK = PREFIX;
const SUBNET = "172.31.253";
const UPSTREAM_IP = `${SUBNET}.53`;
const SERVER_IP = `${SUBNET}.10`;
const UNLIMITED = 1_000_000_000;
const PASSWORD = "benchmark";

const seconds = options.quick ? 3 : 10;
const repetitions = options.quick ? 1 : 3;
const soakSeconds = options.quick ? 5 : 60;
const settleMs = options.quick ? 3_000 : 20_000;
const CLIENTS = 128;
const MAX_QUERIES = 1_000_000;
const SOAK_RATE = 1_000;
const LIGHT_RATE = 100;
const RAMP = [
  50, 100, 250, 500, 1_000, 2_500, 5_000, 10_000, 25_000, 50_000, 100_000, 150_000, 200_000,
];
const RAMP_SECONDS = options.quick ? 2 : 4;
const DRAIN_PATIENCE_SECONDS = 15;
const WORKLOADS = ["cached", "blocked", "upstream"];

const LISTS = {
  hosts: {
    url: "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts",
    name: "Steven Black Unified",
    format: "hosts",
  },
  oisd: { url: "https://big.oisd.nl/domainswild", name: "OISD Big", format: "domains" },
};
const DEFAULT_ONLY = ["rust-mongodb"];
const LIST_SETS = { default: ["hosts", "oisd"], "hosts-only": ["hosts"] };
const VARIANTS = {
  "rust-sqlite": { image: "mydns", database: "sqlite" },
  "rust-mongodb": { image: "mydns", database: "mongodb" },
};

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const docker = async (...args) => {
  const { stdout } = await run("docker", args, { cwd: root, maxBuffer: 1 << 28 });
  return stdout.trim();
};

const checkDisk = () => {
  const { bavail, bsize } = statfsSync(root);
  const freeGb = (bavail * bsize) / 1e9;
  if (freeGb < Number(options["min-free-gb"])) {
    throw new Error(
      `stopping: ${freeGb.toFixed(0)} GB left on the disk, --min-free-gb is ${options["min-free-gb"]}`,
    );
  }
};

const remove = (...names) => docker("rm", "-f", "-v", ...names).catch(() => {});
const container = (name) => `${PREFIX}-${name}`;

const IMAGES = ["mydns", "mydns-load"];

const pinImages = async () => {
  for (const image of IMAGES) await docker("create", "--name", container(`pin-${image}`), image);
};

const build = async () => {
  const stream = (...args) =>
    new Promise((resolve, reject) => {
      const child = spawn("docker", args, { cwd: root, stdio: "inherit" });
      child.on("exit", (code) =>
        code ? reject(new Error(`docker ${args.join(" ")} failed`)) : resolve(),
      );
    });
  await stream("build", "-f", "deploy/Dockerfile", "-t", "mydns", ".");
  await stream("build", "-f", "deploy/Dockerfile", "--target", "load", "-t", "mydns-load", ".");
};

const downloadLists = async () => {
  mkdirSync(listsDir, { recursive: true });
  for (const [id, { url }] of Object.entries(LISTS)) {
    const file = `${listsDir}${id}`;
    if (existsSync(file)) continue;
    const response = await fetch(url, { headers: { "User-Agent": "MyDNS/0.1.0" } });
    if (!response.ok) throw new Error(`${url}: ${response.status}`);
    writeFileSync(file, await response.text());
  }
  const names = readFileSync(`${listsDir}hosts`, "utf8")
    .split("\n")
    .map((line) => line.match(/^0\.0\.0\.0 ([a-z0-9-]+(?:\.[a-z0-9-]+)+)\s*$/)?.[1])
    .filter(
      (name) =>
        name &&
        /[a-z]$/.test(name) &&
        name.length < 200 &&
        name.split(".").every((label) => label.length < 64),
    );
  const step = Math.max(1, Math.floor(names.length / 5000));
  const blocked = names.filter((_, index) => index % step === 0);
  writeFileSync(`${listsDir}blocked`, blocked.join("\n"));
  return blocked[0];
};

const startSupport = async () => {
  const others = ["--network", NETWORK, "--cpuset-cpus", options["other-cpus"]];
  await docker("network", "create", "--subnet", `${SUBNET}.0/24`, NETWORK);
  await docker(
    "run",
    "-d",
    "--name",
    container("upstream"),
    ...others,
    "--ip",
    UPSTREAM_IP,
    "mydns-load",
    "upstream",
    "--bind",
    "0.0.0.0:53",
  );
  await docker(
    "run",
    "-d",
    "--name",
    container("lists"),
    ...others,
    "-v",
    `${listsDir}:/lists:ro`,
    "busybox",
    "httpd",
    "-f",
    "-p",
    "80",
    "-h",
    "/lists",
  );
  await docker(
    "run",
    "-d",
    "--name",
    container("probe"),
    "--pid",
    "host",
    "busybox",
    "sleep",
    "infinity",
  );
};

const startMongo = async () => {
  await docker(
    "run",
    "-d",
    "--name",
    container("mongo"),
    "--network",
    NETWORK,
    "--cpuset-cpus",
    options["other-cpus"],
    "mongo:4.4.18",
    "--wiredTigerCacheSizeGB",
    "0.25",
  );
  for (let attempt = 0; ; attempt++) {
    try {
      await mongo("db.runCommand({ ping: 1 })");
      return;
    } catch (error) {
      if (attempt > 60) throw error;
      await sleep(500);
    }
  }
};

const mongo = (script) =>
  docker("exec", container("mongo"), "mongo", "--quiet", "mydns", "--eval", script);

const sources = (listSet) =>
  LIST_SETS[listSet].map((id) => ({
    name: LISTS[id].name,
    url: `http://${container("lists")}/${id}`,
    enabled: true,
    format: LISTS[id].format,
    schedule: "daily",
  }));

const prepareMongo = async (listSet) => {
  const rows = sources(listSet).map((source) => ({
    ...source,
    lastSyncAt: null,
    lastSyncStatus: "pending",
    entryCount: 0,
  }));
  const settings = {
    _id: "global",
    upstreams: [UPSTREAM_IP],
    blockResponse: "null_ip",
    cacheMaxEntries: 10000,
    cacheMinTtl: 60,
    cacheMaxTtl: 86400,
    logRetentionDays: 7,
    logBlockedOnly: false,
    rateLimitPerIp: UNLIMITED,
  };
  await mongo(
    `db.blocklist_sources.insertMany(${JSON.stringify(rows)}); db.settings.insertOne(Object.assign(${JSON.stringify(settings)}, { updatedAt: new Date() }))`,
  );
};

const prepareSqlite = async (listSet, variant) => {
  await startServer(variant);
  for (
    let attempt = 0;
    !(await docker("logs", container("server"))).includes("http server listening");
    attempt++
  ) {
    if (attempt > 100) throw new Error("the first start did not finish");
    await sleep(100);
  }
  await docker("stop", container("server"));
  const script = `
    const { DatabaseSync } = require("node:sqlite");
    const db = new DatabaseSync("/data/mydns.db");
    db.exec("DELETE FROM blocklist_sources");
    const insert = db.prepare("INSERT INTO blocklist_sources VALUES (?, ?, ?, 1, ?, ?, NULL, 'pending', 0)");
    ${JSON.stringify(sources(listSet))}.forEach((s, i) => insert.run(String(i).padStart(24, "0"), s.name, s.url, s.format, s.schedule));
    db.prepare("UPDATE settings SET upstreams = ?, rate_limit_per_ip = ?").run(${JSON.stringify(JSON.stringify([UPSTREAM_IP]))}, ${UNLIMITED});
  `;
  await docker(
    "run",
    "--rm",
    "-v",
    `${container("data")}:/data`,
    "node:22-slim",
    "node",
    "--no-warnings",
    "-e",
    script,
  );
};

const startServer = async ({ image, database }) => {
  await remove(container("server"));
  const env = {
    DNS_PORT: "53",
    DNS_BIND: "0.0.0.0",
    HTTP_PORT: "3000",
    DATA_DIR: "/data",
    ADMIN_PASSWORD: PASSWORD,
    JWT_SECRET: "benchmark",
    DB_BACKEND: database,
    MONGODB_URI: `mongodb://${container("mongo")}:27017/mydns`,
  };
  await docker(
    "run",
    "-d",
    "--name",
    container("server"),
    "--network",
    NETWORK,
    "--ip",
    SERVER_IP,
    "--cpuset-cpus",
    options["server-cpus"],
    "--memory",
    options.memory,
    "-v",
    `${container("data")}:/data`,
    "-p",
    "127.0.0.1::3000",
    ...Object.entries(env).flatMap(([name, value]) => ["-e", `${name}=${value}`]),
    image,
  );
};

const load = async (...args) => {
  checkDisk();
  await remove(container("load"));
  return docker(
    "run",
    "--rm",
    "--name",
    container("load"),
    "--network",
    NETWORK,
    "--cpuset-cpus",
    options["other-cpus"],
    "-v",
    `${listsDir}:/lists:ro`,
    "mydns-load",
    args[0],
    "--server",
    `${SERVER_IP}:53`,
    ...args.slice(1),
  );
};

const measure = async (workload, duration, ...mode) =>
  JSON.parse(
    await load(
      "run",
      "--workload",
      workload,
      "--blocked",
      "/lists/blocked",
      "--seconds",
      String(duration),
      ...mode.map(String),
    ),
  );

const startAndTime = async (variant, blockedName) => {
  await remove(container("server"));
  const answered = load("wait", "--name", blockedName);
  await sleep(1500);
  await startServer(variant);
  const firstAnswer = Number(await answered);
  const startedAt = new Date(
    await docker("inspect", "-f", "{{.State.StartedAt}}", container("server")),
  );
  return firstAnswer - startedAt.getTime();
};

const processStats = async (name) => {
  const pid = await docker("inspect", "-f", "{{.State.Pid}}", container(name));
  if (pid === "0") throw new Error(`${name} is not running`);
  const text = await docker(
    "exec",
    container("probe"),
    "cat",
    `/proc/${pid}/status`,
    `/proc/${pid}/stat`,
  );
  const kib = (field) => Number(text.match(new RegExp(`${field}:\\s+(\\d+)`))[1]);
  const stat = text.slice(text.lastIndexOf(")") + 2).split(" ");
  return {
    rssMb: kib("VmRSS") / 1024,
    peakMb: kib("VmHWM") / 1024,
    cpuSeconds: (Number(stat[11]) + Number(stat[12])) / 100,
  };
};

const api = async (path) => {
  const address = await docker("port", container("server"), "3000");
  const url = `http://${address.split("\n")[0]}/api/v1`;
  const headers = { "Content-Type": "application/json" };
  const login = await fetch(`${url}/auth/login`, {
    method: "POST",
    headers,
    body: JSON.stringify({ username: "admin", password: PASSWORD }),
  });
  const { token } = await login.json();
  const reply = await fetch(`${url}${path}`, { headers: { Authorization: `Bearer ${token}` } });
  return reply.json();
};

const queryCounts = async () => {
  const { dns } = await api("/system/info");
  const { total } = await api("/queries?limit=1");
  return { served: dns.queriesTotal, stored: total };
};

const drainLogs = async (before) => {
  const started = Date.now();
  const served = (await queryCounts()).served - before.served;
  let stored = -1;
  for (let stuck = 0; stored < served && stuck < DRAIN_PATIENCE_SECONDS;) {
    const now = (await queryCounts()).stored - before.stored;
    stuck = now === stored ? stuck + 1 : 0;
    stored = now;
    await sleep(1000);
  }
  return { served, stored, drainSeconds: (Date.now() - started) / 1000 };
};

const watchDisk = async () => {
  await remove(container("disk"));
  const sizes = "$(du -sk /data/query-logs | cut -f1) $(du -sk /data | cut -f1)";
  await docker(
    "run",
    "-d",
    "--name",
    container("disk"),
    "--cpuset-cpus",
    options["other-cpus"],
    "-v",
    `${container("data")}:/data:ro`,
    "busybox",
    "sh",
    "-c",
    `while :; do echo ${sizes}; sleep 0.5; done`,
  );
};

const diskPeaks = async () => {
  const samples = (await docker("logs", container("disk")))
    .split("\n")
    .map((line) => line.split(" ").map((kib) => Number(kib) / 1024));
  await remove(container("disk"));
  return {
    journalPeakMb: Math.max(...samples.map(([journal]) => journal)),
    dataPeakMb: Math.max(...samples.map(([, data]) => data)),
  };
};

const withCpu = async (action) => {
  const before = await processStats("server");
  const result = await action();
  const after = await processStats("server");
  const cpuSeconds = after.cpuSeconds - before.cpuSeconds;
  return {
    ...result,
    cpuSeconds,
    cpuUsPerQuery: result.answered ? (cpuSeconds * 1e6) / (result.answered + result.warmUp) : null,
    rssMb: after.rssMb,
  };
};

const sampleMemory = async (action) => {
  const finished = new AbortController();
  const samples = [];
  const sampler = (async () => {
    while (!finished.signal.aborted) {
      samples.push((await processStats("server")).rssMb);
      await sleep(1000);
    }
  })();
  const result = await action();
  finished.abort();
  await sampler;
  return { ...result, rssSamplesMb: samples, maxRssMb: Math.max(...samples) };
};

const median = (runs) => runs.toSorted((a, b) => a.qps - b.qps)[Math.floor(runs.length / 2)];

const benchmark = async (name, listSet, blockedName) => {
  const variant = VARIANTS[name];
  const say = (text) => process.stdout.write(`[${name}, ${listSet}] ${text}\n`);
  await remove(container("server"), container("mongo"));
  await docker("volume", "rm", "-f", container("data"));
  if (variant.database === "mongodb") {
    await startMongo();
    await prepareMongo(listSet);
  } else {
    await prepareSqlite(listSet, variant);
  }

  const result = { variant: name, listSet };
  result.firstStartMs = await startAndTime(variant, blockedName);
  await sleep(settleMs);
  await docker("stop", container("server"));
  const starts = [];
  for (let n = 0; n < repetitions; n++) {
    starts.push(await startAndTime(variant, blockedName));
  }
  result.restartMs = starts.toSorted((a, b) => a - b)[Math.floor(starts.length / 2)];
  say(`first start ${result.firstStartMs} ms, restart ${result.restartMs} ms`);

  await sleep(settleMs);
  const idle = await processStats("server");
  await sleep(settleMs);
  const later = await processStats("server");
  result.idle = {
    rssMb: later.rssMb,
    peakMb: later.peakMb,
    cpuPercent: ((later.cpuSeconds - idle.cpuSeconds) / (settleMs / 1000)) * 100,
  };
  say(`idle: ${result.idle.rssMb.toFixed(1)} MB, ${result.idle.cpuPercent.toFixed(2)} % of a core`);

  await watchDisk();
  const before = await queryCounts();
  let answered = 0;
  const count = (outcome) => {
    answered += outcome.answered + outcome.warmUp;
    return outcome;
  };
  result.light = {};
  for (const workload of WORKLOADS) {
    result.light[workload] = count(
      await withCpu(() => measure(workload, seconds, "--rate", LIGHT_RATE)),
    );
    say(
      `${workload} at ${LIGHT_RATE} qps: p50 ${result.light[workload].latencyUs.p50} µs, p99 ${result.light[workload].latencyUs.p99} µs`,
    );
  }
  const saturate = async (cores) => {
    const outcomes = {};
    for (const workload of WORKLOADS) {
      const runs = [];
      for (let n = 0; n < repetitions; n++) {
        const mode = ["--clients", CLIENTS, "--queries", MAX_QUERIES];
        runs.push(count(await withCpu(() => measure(workload, seconds, ...mode))));
      }
      outcomes[workload] = { ...median(runs), allQps: runs.map((outcome) => outcome.qps) };
      const { qps, latencyUs, cpuUsPerQuery } = outcomes[workload];
      say(
        `${workload} flat out on ${cores}: ${qps.toFixed(0)} qps, p99 ${latencyUs.p99} µs, ${cpuUsPerQuery?.toFixed(1)} µs CPU per query`,
      );
    }
    return outcomes;
  };
  result.fourCores = await saturate("4 cores");
  await docker(
    "update",
    "--cpuset-cpus",
    options["server-cpus"].split("-")[0],
    container("server"),
  );
  result.oneCore = await saturate("1 core");
  await docker("update", "--cpuset-cpus", options["server-cpus"], container("server"));

  result.logs = { answered, ...(await drainLogs(before)), ...(await diskPeaks()) };
  const { served, stored, drainSeconds, journalPeakMb, dataPeakMb } = result.logs;
  await sleep(settleMs);
  result.afterLoad = await processStats("server");
  say(
    `after load: ${result.afterLoad.rssMb.toFixed(1)} MB, ${stored} of ${served} queries in the log after ${drainSeconds.toFixed(0)} s, journal at most ${journalPeakMb.toFixed(0)} MB, all data ${dataPeakMb.toFixed(0)} MB`,
  );

  result.soak = await sampleMemory(() =>
    withCpu(() => measure("mixed", soakSeconds, "--rate", SOAK_RATE)),
  );
  say(
    `soak at ${SOAK_RATE} qps: ${((100 * result.soak.answered) / result.soak.sent).toFixed(1)} % answered, at most ${result.soak.maxRssMb.toFixed(1)} MB`,
  );

  result.stress = [];
  for (const rate of RAMP) {
    const step = await withCpu(() => measure("mixed", RAMP_SECONDS, "--rate", rate));
    const ratio = step.answered / step.sent;
    result.stress.push({ rate, ratio, ...step });
    say(`stress ${rate} qps: ${(ratio * 100).toFixed(1)} % answered, p99 ${step.latencyUs.p99} µs`);
    if (ratio < 0.9) break;
  }
  const overloaded = Date.now();
  await load("wait", "--name", blockedName);
  result.recoveryMs = Date.now() - overloaded;
  await sleep(settleMs);
  result.afterStress = await processStats("server");
  if (variant.database === "mongodb") result.mongo = await processStats("mongo");
  say(
    `after stress: ${result.afterStress.rssMb.toFixed(1)} MB, peak ${result.afterStress.peakMb.toFixed(1)} MB`,
  );
  result.warnings = (await docker("logs", container("server")).catch(() => ""))
    .split("\n")
    .filter((line) => /WARN|ERROR/.test(line))
    .slice(-20);
  return result;
};

const cleanUp = async () => {
  await remove(
    ...[
      "load",
      "server",
      "mongo",
      "upstream",
      "lists",
      "probe",
      "disk",
      ...IMAGES.map((image) => `pin-${image}`),
    ].map(container),
  );
  await docker("volume", "rm", "-f", container("data")).catch(() => {});
  await docker("network", "rm", NETWORK).catch(() => {});
};

checkDisk();
if (!options["skip-build"]) await build();
await cleanUp();
for (const signal of ["SIGINT", "SIGTERM"]) {
  process.once(signal, () => void cleanUp().finally(() => process.exit(1)));
}
const blockedName = await downloadLists();
const report = {
  date: new Date().toISOString(),
  host: cpus()[0].model,
  docker: await docker("version", "-f", "{{.Server.Version}} {{.Server.Arch}}"),
  options: {
    ...options,
    seconds,
    repetitions,
    soakSeconds,
    soakRate: SOAK_RATE,
    clients: CLIENTS,
    lightRate: LIGHT_RATE,
  },
  lists: Object.fromEntries(
    Object.keys(LISTS).map((id) => [id, statSync(`${listsDir}${id}`).size]),
  ),
  results: [],
};
const out = options.out || fileURLToPath(new URL("results/latest.json", import.meta.url));
try {
  await pinImages();
  await startSupport();
  for (const listSet of Object.keys(LIST_SETS)) {
    for (const name of Object.keys(VARIANTS)) {
      if (!options.only && listSet !== "default" && DEFAULT_ONLY.includes(name)) continue;
      if (options.only && !options.only.split(",").includes(`${name}:${listSet}`)) continue;
      report.results.push(await benchmark(name, listSet, blockedName));
      writeFileSync(out, JSON.stringify(report, null, 2));
    }
  }
  process.stdout.write(`results written to ${out}\n`);
} finally {
  await cleanUp();
}
