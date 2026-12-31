-- ADR-030：放开 agent_profiles.kind 与 sessions.agent_kind 的硬编码枚举 CHECK，
-- 改为非空标识符校验，支持全部内置 ACP Agent 与自定义 ACP（不修改 V001__init.sql）。
-- 注意：迁移执行器在事务外临时关闭并在提交后恢复 PRAGMA foreign_keys。

CREATE TABLE agent_profiles_new (
    id                TEXT    PRIMARY KEY,
    kind              TEXT    NOT NULL CHECK (length(trim(kind)) > 0),
    name              TEXT    NOT NULL,
    executable        TEXT    NOT NULL,
    default_model     TEXT,
    permission_mode   TEXT    NOT NULL DEFAULT 'manual',
    extra_args_json   TEXT    NOT NULL DEFAULT '[]',
    detected_version  TEXT,
    last_verified_at  INTEGER,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);

INSERT INTO agent_profiles_new (
    id, kind, name, executable, default_model, permission_mode,
    extra_args_json, detected_version, last_verified_at, created_at, updated_at
)
SELECT
    id, kind, name, executable, default_model, permission_mode,
    extra_args_json, detected_version, last_verified_at, created_at, updated_at
FROM agent_profiles;

DROP TABLE agent_profiles;
ALTER TABLE agent_profiles_new RENAME TO agent_profiles;
CREATE INDEX IF NOT EXISTS idx_profiles_kind ON agent_profiles(kind);

CREATE TABLE sessions_new (
    id                   TEXT    PRIMARY KEY,
    space_id             TEXT    NOT NULL,
    profile_id           TEXT    NOT NULL,
    agent_kind           TEXT    NOT NULL CHECK (length(trim(agent_kind)) > 0),
    external_session_id  TEXT,
    title                TEXT    NOT NULL,
    cwd                  TEXT    NOT NULL,
    pin_state            TEXT    NOT NULL DEFAULT 'today' CHECK (pin_state IN ('pinned', 'today')),
    status               TEXT    NOT NULL DEFAULT 'idle'
                         CHECK (status IN ('idle', 'running', 'waiting_approval', 'done', 'error')),
    unread               INTEGER NOT NULL DEFAULT 0 CHECK (unread IN (0, 1)),
    last_error           TEXT,
    archived_at          INTEGER,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL,
    deleted_at           INTEGER
);

INSERT INTO sessions_new (
    id, space_id, profile_id, agent_kind, external_session_id, title, cwd,
    pin_state, status, unread, last_error, archived_at, created_at, updated_at, deleted_at
)
SELECT
    id, space_id, profile_id, agent_kind, external_session_id, title, cwd,
    pin_state, status, unread, last_error, archived_at, created_at, updated_at, deleted_at
FROM sessions;

DROP TABLE sessions;
ALTER TABLE sessions_new RENAME TO sessions;
CREATE INDEX IF NOT EXISTS idx_sessions_space_list
    ON sessions(space_id, deleted_at, archived_at, pin_state, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_status
    ON sessions(deleted_at, archived_at, status);
