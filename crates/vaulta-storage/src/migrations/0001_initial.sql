-- Vaulta schema, version 1.
-- All timestamps are UTC RFC 3339 strings. Foreign keys are enforced.

CREATE TABLE commands (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    command       TEXT NOT NULL,
    description   TEXT NOT NULL DEFAULT '',
    explanation   TEXT NOT NULL DEFAULT '',
    category      TEXT NOT NULL DEFAULT 'general',
    shell         TEXT,
    cwd           TEXT,
    env           TEXT NOT NULL DEFAULT '[]',
    example       TEXT NOT NULL DEFAULT '',
    notes         TEXT NOT NULL DEFAULT '',
    risk          TEXT NOT NULL DEFAULT 'unknown',
    source        TEXT NOT NULL DEFAULT 'manual',
    favorite      INTEGER NOT NULL DEFAULT 0,
    usage_count   INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    last_used_at  TEXT
);

CREATE INDEX idx_commands_updated ON commands(updated_at DESC);
CREATE INDEX idx_commands_created ON commands(created_at DESC);
CREATE INDEX idx_commands_last_used ON commands(last_used_at DESC);
CREATE INDEX idx_commands_usage ON commands(usage_count DESC);
CREATE INDEX idx_commands_favorite ON commands(favorite);

CREATE TABLE projects (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    description TEXT NOT NULL DEFAULT '',
    directory   TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE INDEX idx_projects_directory ON projects(directory);

CREATE TABLE technologies (
    id   INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

CREATE TABLE tags (
    id   INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

CREATE TABLE command_tags (
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    tag_id     INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (command_id, tag_id)
);

CREATE INDEX idx_command_tags_tag ON command_tags(tag_id);

CREATE TABLE command_technologies (
    command_id    TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    technology_id INTEGER NOT NULL REFERENCES technologies(id) ON DELETE CASCADE,
    PRIMARY KEY (command_id, technology_id)
);

CREATE INDEX idx_command_technologies_tech ON command_technologies(technology_id);

CREATE TABLE command_projects (
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    PRIMARY KEY (command_id, project_id)
);

CREATE INDEX idx_command_projects_project ON command_projects(project_id);

CREATE TABLE project_tags (
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    tag_id     INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (project_id, tag_id)
);

CREATE TABLE project_technologies (
    project_id    TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    technology_id INTEGER NOT NULL REFERENCES technologies(id) ON DELETE CASCADE,
    PRIMARY KEY (project_id, technology_id)
);

CREATE TABLE templates (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    content      TEXT NOT NULL,
    description  TEXT NOT NULL DEFAULT '',
    category     TEXT NOT NULL DEFAULT 'general',
    shell        TEXT,
    favorite     INTEGER NOT NULL DEFAULT 0,
    usage_count  INTEGER NOT NULL DEFAULT 0,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    last_used_at TEXT
);

CREATE INDEX idx_templates_name ON templates(name COLLATE NOCASE);

CREATE TABLE template_variables (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    template_id   TEXT NOT NULL REFERENCES templates(id) ON DELETE CASCADE,
    name          TEXT NOT NULL,
    label         TEXT NOT NULL DEFAULT '',
    default_value TEXT,
    required      INTEGER NOT NULL DEFAULT 1,
    kind          TEXT NOT NULL DEFAULT 'text',
    pattern       TEXT,
    choices       TEXT NOT NULL DEFAULT '[]',
    position      INTEGER NOT NULL DEFAULT 0,
    UNIQUE (template_id, name)
);

CREATE TABLE template_tags (
    template_id TEXT NOT NULL REFERENCES templates(id) ON DELETE CASCADE,
    tag_id      INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (template_id, tag_id)
);

CREATE TABLE template_technologies (
    template_id   TEXT NOT NULL REFERENCES templates(id) ON DELETE CASCADE,
    technology_id INTEGER NOT NULL REFERENCES technologies(id) ON DELETE CASCADE,
    PRIMARY KEY (template_id, technology_id)
);

CREATE TABLE workflows (
    id                TEXT PRIMARY KEY,
    name              TEXT NOT NULL,
    description       TEXT NOT NULL DEFAULT '',
    continue_on_error INTEGER NOT NULL DEFAULT 0,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    last_run_at       TEXT,
    last_status       TEXT
);

CREATE TABLE workflow_steps (
    id                TEXT PRIMARY KEY,
    workflow_id       TEXT NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
    position          INTEGER NOT NULL,
    name              TEXT NOT NULL,
    command           TEXT NOT NULL,
    template_id       TEXT,
    description       TEXT NOT NULL DEFAULT '',
    cwd               TEXT,
    env               TEXT NOT NULL DEFAULT '[]',
    confirm           INTEGER NOT NULL DEFAULT 1,
    continue_on_error INTEGER
);

CREATE INDEX idx_workflow_steps_workflow ON workflow_steps(workflow_id, position);

CREATE TABLE workflow_runs (
    id            TEXT PRIMARY KEY,
    workflow_id   TEXT NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
    workflow_name TEXT NOT NULL,
    started_at    TEXT NOT NULL,
    finished_at   TEXT,
    status        TEXT NOT NULL
);

CREATE INDEX idx_workflow_runs_workflow ON workflow_runs(workflow_id, started_at DESC);

CREATE TABLE workflow_run_steps (
    id          TEXT PRIMARY KEY,
    run_id      TEXT NOT NULL REFERENCES workflow_runs(id) ON DELETE CASCADE,
    step_id     TEXT NOT NULL,
    position    INTEGER NOT NULL,
    name        TEXT NOT NULL,
    command     TEXT NOT NULL,
    status      TEXT NOT NULL,
    exit_code   INTEGER,
    stdout      TEXT NOT NULL DEFAULT '',
    stderr      TEXT NOT NULL DEFAULT '',
    started_at  TEXT,
    finished_at TEXT
);

CREATE INDEX idx_workflow_run_steps_run ON workflow_run_steps(run_id, position);

CREATE TABLE command_usage (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    used_at    TEXT NOT NULL,
    action     TEXT NOT NULL,
    shell      TEXT,
    cwd        TEXT,
    exit_code  INTEGER
);

CREATE INDEX idx_command_usage_command ON command_usage(command_id, used_at DESC);

CREATE TABLE captured_history (
    id                  TEXT PRIMARY KEY,
    command             TEXT NOT NULL,
    source_hash         TEXT NOT NULL UNIQUE,
    shell               TEXT NOT NULL,
    cwd                 TEXT,
    executed_at         TEXT NOT NULL,
    captured_at         TEXT NOT NULL,
    exit_code           INTEGER,
    project_id          TEXT REFERENCES projects(id) ON DELETE SET NULL,
    redacted            INTEGER NOT NULL DEFAULT 0,
    status              TEXT NOT NULL DEFAULT 'new',
    promoted_command_id TEXT
);

CREATE INDEX idx_captured_status ON captured_history(status, executed_at DESC);

CREATE TABLE search_history (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    query        TEXT NOT NULL,
    searched_at  TEXT NOT NULL,
    result_count INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_search_history_time ON search_history(searched_at DESC);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE tombstones (
    entity     TEXT NOT NULL,
    entity_id  TEXT NOT NULL,
    deleted_at TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    PRIMARY KEY (entity, entity_id)
);

-- Full-text index. Rows are kept in sync by the repository inside the same
-- transaction as the owning command write. `tags`, `technologies` and
-- `category` are concatenated so one FTS query covers all metadata.
CREATE VIRTUAL TABLE commands_fts USING fts5(
    command_id UNINDEXED,
    name,
    command,
    description,
    explanation,
    tags,
    technologies,
    category,
    tokenize = 'unicode61 remove_diacritics 2'
);
