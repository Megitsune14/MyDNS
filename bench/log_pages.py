"""Run python3 bench/log_pages.py to compare SQLite log pagination before and after migration."""

import sqlite3
from pathlib import Path
from statistics import median
from time import perf_counter

migrations = Path(__file__).resolve().parents[1] / "apps/backend/migrations/sqlite"
db = sqlite3.connect(":memory:")
db.executescript((migrations / "0001_init.sql").read_text())
db.execute("""
    WITH RECURSIVE n(i) AS (
        VALUES(0) UNION ALL SELECT i + 1 FROM n WHERE i < 299999
    )
    INSERT INTO query_logs(time, client_ip, domain, qtype, action, response_time_ms)
    SELECT i / 4, '192.168.1.' || (i % 41), 'example.org', 1,
           CASE WHEN i % 5 = 0 THEN 'blocked' ELSE 'allowed' END, 1 FROM n
""")
db.commit()


def measure(offset):
    samples = []
    for _ in range(7):
        start = perf_counter()
        total = db.execute("SELECT COUNT(*) FROM query_logs").fetchone()[0]
        rows = db.execute(
            "SELECT * FROM query_logs ORDER BY time DESC, id DESC LIMIT ? OFFSET ?",
            (50, offset),
        ).fetchall()
        samples.append((perf_counter() - start) * 1000)
        assert [row[0] for row in rows] == list(range(total - offset, total - offset - 50, -1))
    return median(samples)


before = {offset: measure(offset) for offset in (0, 100000, 290000)}
db.executescript((migrations / "0002_log_order.sql").read_text())
for offset, old in before.items():
    new = measure(offset)
    print(f"Offset {offset:6}: {old:.3f} ms -> {new:.3f} ms ({old / new:.1f}x)")
