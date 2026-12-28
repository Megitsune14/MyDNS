-- Match ORDER BY time DESC, id DESC while keeping stats queries covered.
DROP INDEX query_logs_time;
CREATE INDEX query_logs_time ON query_logs (time, id, action, client_ip);
