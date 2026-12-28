# Recent statistics read the logs, not the rollups

`stats_hourly` holds hourly rollups, but the 24 hour overview, the timeline and the top lists still read the query log. Rollups refresh every 5 minutes, and reading the log keeps these figures exact.

## Consequences

- These queries depend on the `(time, action, client_ip)` index.
- The timeline counts one index range per hour. Grouping by hour looks simpler, but sorted every row and was 8 times slower on 3.5 million rows.
