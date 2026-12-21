CREATE TABLE IF NOT EXISTS schema_migrations (
    version     TEXT    PRIMARY KEY,
    applied_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    key         TEXT    PRIMARY KEY,
    value_json  TEXT    NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS spaces (
    id                  TEXT    PRIMARY KEY,
    name                TEXT    NOT NULL,
    root_dir            TEXT    NOT NULL,
    accent_color        TEXT    NOT NULL,
    default_profile_id  TEXT,
    sort_order          INTEGER NOT NULL DEFAULT 0,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    deleted_at          INTEGER
);
CREATE INDEX IF NOT EXISTS idx_spaces_active_order
    ON spaces(deleted_at, sort_order);

CREATE TABLE IF NOT EXISTS agent_profiles (
    id                TEXT    PRIMARY KEY,
    kind              TEXT    NOT NULL CHECK (kind IN ('claude', 'codex', 'pi')),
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
CREATE INDEX IF NOT EXISTS idx_profiles_kind ON agent_profiles(kind);

CREATE TABLE IF NOT EXISTS sessions (
    id                   TEXT    PRIMARY KEY,
    space_id             TEXT    NOT NULL,
    profile_id           TEXT    NOT NULL,
    agent_kind           TEXT    NOT NULL CHECK (agent_kind IN ('claude', 'codex', 'pi')),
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
CREATE INDEX IF NOT EXISTS idx_sessions_space_list
    ON sessions(space_id, deleted_at, archived_at, pin_state, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_status
    ON sessions(deleted_at, archived_at, status);

CREATE TABLE IF NOT EXISTS messages (
    id             TEXT    PRIMARY KEY,
    session_id     TEXT    NOT NULL,
    seq            INTEGER NOT NULL,
    role           TEXT    NOT NULL CHECK (role IN ('user', 'assistant', 'system')),
    content        TEXT    NOT NULL DEFAULT '',
    thinking       TEXT    NOT NULL DEFAULT '',
    status         TEXT    NOT NULL DEFAULT 'complete' CHECK (status IN ('streaming', 'complete', 'interrupted', 'error')),
    client_msg_id  TEXT,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_messages_session_seq
    ON messages(session_id, seq);
CREATE UNIQUE INDEX IF NOT EXISTS idx_messages_client_id
    ON messages(client_msg_id) WHERE client_msg_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS tool_calls (
    id           TEXT    PRIMARY KEY,
    session_id   TEXT    NOT NULL,
    message_id   TEXT,
    call_id      TEXT    NOT NULL,
    name         TEXT    NOT NULL,
    input_json   TEXT    NOT NULL DEFAULT '{}',
    output_text  TEXT    NOT NULL DEFAULT '',
    output_bytes INTEGER NOT NULL DEFAULT 0,
    inline_diff  TEXT,
    status       TEXT    NOT NULL CHECK (status IN ('running', 'succeeded', 'failed', 'cancelled')),
    is_error     INTEGER NOT NULL DEFAULT 0 CHECK (is_error IN (0, 1)),
    started_at   INTEGER NOT NULL,
    finished_at  INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_tool_calls_session_call
    ON tool_calls(session_id, call_id);
CREATE INDEX IF NOT EXISTS idx_tool_calls_session_time
    ON tool_calls(session_id, started_at);

CREATE TABLE IF NOT EXISTS approvals (
    id                   TEXT    PRIMARY KEY,
    session_id           TEXT    NOT NULL,
    external_request_id  TEXT    NOT NULL,
    kind                 TEXT    NOT NULL,
    summary              TEXT    NOT NULL,
    details_json         TEXT    NOT NULL DEFAULT '{}',
    options_json         TEXT    NOT NULL DEFAULT '[]',
    decision             TEXT    CHECK (decision IS NULL OR decision IN ('allow_once', 'allow_always', 'deny', 'cancelled')),
    feedback             TEXT,
    created_at           INTEGER NOT NULL,
    resolved_at          INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_approvals_session_req
    ON approvals(session_id, external_request_id);
CREATE INDEX IF NOT EXISTS idx_approvals_pending
    ON approvals(resolved_at, session_id) WHERE resolved_at IS NULL;

CREATE TABLE IF NOT EXISTS layout_state (
    id                 TEXT    PRIMARY KEY CHECK (id = 'main'),
    active_space_id    TEXT,
    sidebar_collapsed  INTEGER NOT NULL DEFAULT 0 CHECK (sidebar_collapsed IN (0, 1)),
    panes_json         TEXT    NOT NULL DEFAULT '[]',
    split_ratios_json  TEXT    NOT NULL DEFAULT '[]',
    maximized_pane_id  TEXT,
    updated_at         INTEGER NOT NULL
);
