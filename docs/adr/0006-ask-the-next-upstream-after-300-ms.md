# Ask the next upstream after 300 ms

Upstreams are asked in order, but one that has not answered after 300 ms gets company: the next one is asked too, and the first answer wins. A lost packet then costs 300 ms instead of the full 3 second timeout. Asking every upstream at once would be faster still, but would multiply the traffic and show every query to every provider.

## Consequences

- An upstream that fails or is beaten 3 times in a row is asked last. One query tries it first again every 30 seconds, and an answer restores its place.
- The configured order is a preference, not a guarantee: a slow answer lets a later upstream see the query.
- With a single upstream, the same one is asked a second time.
