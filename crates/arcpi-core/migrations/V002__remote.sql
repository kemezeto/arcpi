-- ADR-019 P1b：远程访问主机身份与已配对设备（不修改 V001__init.sql）。

CREATE TABLE IF NOT EXISTS remote_identity (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    public_key  TEXT    NOT NULL,
    private_key TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS paired_devices (
    id         TEXT    PRIMARY KEY,
    name       TEXT    NOT NULL,
    public_key TEXT    NOT NULL UNIQUE,
    added_at   INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_paired_devices_added_at
    ON paired_devices(added_at);
