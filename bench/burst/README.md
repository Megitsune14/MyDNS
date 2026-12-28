# Batched DNS load generator

Run from the repository root with Python 3 and Linux Docker BuildKit exposing
CPUs 0–9. The client only sends to 127.0.0.1:35464 in an isolated Docker
network namespace. The endpoint and answer checks are specific to this fixture.

```sh
sh bench/burst/build.sh
python3 bench/burst/run.py old 4 4 old
```

The build copies the working tree's backend into a temporary directory, adds
a benchmark binary, and patches the UDP loop there to allow a synthetic
control. The base mode uses the real MyDNS DNS engine with 300,000 wildcard
rules, a high rate limit and a sink that discards events. There is no journal
and no database, so query logging costs nothing here.
The control constructs replies from the benchmark naming convention without
running resolution. Both modes use the same release binary. That binary
keeps musl's allocator: mimalloc is set in `main.rs`, which it does not use,
so these figures are not those of the shipped server. The local upstream runs on CPUs 8–9, MyDNS on 0–3 and the generator on 4–7.

Each argument selects one pass over cached, blocked, unique forwarded and
mixed queries (60/30/10 percent). Each sample lasts two seconds. The old
Rust generator runs 128 sockets with one outstanding request each. A number
from 1 to 32 selects the new generator's per-socket depth. Four threads each
drive eight connected sockets, so depth 4 matches 128 requests in flight.
Socket count changes how Linux distributes traffic across server workers.
The C client precomputes recurring queries, stamps unique names into a
template, sends batches and matches replies by socket, ID and question.
Each lost reply occupies a slot until the end of the sample. The final drain
allows 100 ms. Treat runs with losses as overload signals.

Columns are server, generator, workload, answered QPS, p50 and p99 in
microseconds, lost, wrong, and unexpected IDs. The new client counts only validated replies
towards QPS. The original counts all replies and reports errors separately.
Latencies in the new client include batch preparation and polling, and are
capped at 100 ms. Compare throughput at equal concurrency and check errors
before comparing latency. Results describe this entire loopback setup.

`results.txt` holds the output of an earlier run on a laptop.
