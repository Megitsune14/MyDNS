# Every answered query reaches the log

This replaces the first version of this decision, which dropped log rows when the database could not keep up. On a laptop that lost about half of the rows under full load. A missing row now counts as a bug, except in the one case below.

DNS answers up to a million queries per second on that laptop, and SQLite stores about half a million rows per second with a core to itself. Faster inserts cannot close that gap, and a queue in memory would break the memory target. So finished queries first go to a **journal**: append-only files in `DATA_DIR/query-logs`, about 40 bytes per query. The recorder copies the journal to the database in large transactions and deletes each file once it is stored. An answer leaves only after its query has a place in the queue in front of the journal.

The `dns` module still does not call `db`, and a normal answer never waits for the database.

## What is guaranteed

| Situation                                | What happens to the log                                                                                                          |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| More queries than the database can store | Nothing is lost. The backlog waits in the journal. At 1 GB, about 25 million queries, DNS slows down to the database's speed     |
| Database errors or outage                | Nothing is lost until the journal is full. Writes are retried every 2 seconds                                                    |
| Normal shutdown                          | Nothing is lost. The backlog is written for up to 3 seconds, and the rest at the next start                                      |
| Crash or `kill -9` of MyDNS              | Queries of the last millisecond or so can be lost                                                                                |
| Power cut or crash of the system         | The last seconds can be lost, up to about 30 with Linux defaults: neither the journal nor SQLite forces each write to the card   |
| Disk almost full                         | **Queries are lost**, counted and reported as an error every 10 seconds. DNS keeps answering                                     |
| Journal full and the database failing    | **Queries are lost**, in the same way, after a wait of at most 5 seconds once the error is known. A hung database takes up to 35 |

When neither the journal nor the database can take a query, one of DNS and the log has to give. We keep DNS, because a full disk must not cut the whole network off.

Queries that MyDNS refuses (malformed, over the rate limit, no upstream answered) are not logged, and `log_blocked_only` still skips rows on purpose.

## Consequences

- The position reached in the journal is saved in the same transaction as the rows, so a retry or a restart never stores a row twice. A MongoDB server alone has no transactions: there, the `_id` of a row comes from its place in the journal, and a retry can only count a device twice.
- The journal goes through the page cache without `fsync`, because one per batch would wear out the SD card.
- A row takes about 4 times more space in SQLite than in the journal. The journal therefore stops growing while there is still room to store it, and leaves 64 MB free. Without that margin, a full disk could never recover.
- Rows can arrive late. The hourly rollup recomputes every hour that got some. Clearing the log during a backlog does not clear the rows still in the journal.
- While the backlog grows, the recorder rests half of the time and leaves the processor to DNS.
- Settings, upstreams, rules and the domain index are swapped in with `arc-swap`, so queries never wait for a lock on them.
