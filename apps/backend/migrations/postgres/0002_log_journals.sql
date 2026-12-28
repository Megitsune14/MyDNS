-- How far each journal is stored, saved in the same transaction as its rows.
CREATE TABLE log_journals (
    journal BIGINT PRIMARY KEY,
    position BIGINT NOT NULL
);
