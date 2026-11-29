//! Port of `packages/core/src/database/migration/**`.

pub const MIGRATIONS: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS project (
        id TEXT PRIMARY KEY,
        worktree TEXT NOT NULL,
        vcs TEXT,
        name TEXT,
        icon TEXT,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS session (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL,
        directory TEXT NOT NULL,
        title TEXT NOT NULL,
        version TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        share TEXT,
        parent_id TEXT
    )",
    "CREATE INDEX IF NOT EXISTS session_project ON session(project_id)",
    "CREATE TABLE IF NOT EXISTS message (
        id TEXT PRIMARY KEY,
        session_id TEXT NOT NULL,
        role TEXT NOT NULL,
        data TEXT NOT NULL,
        created_at INTEGER NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS message_session ON message(session_id)",
    "CREATE TABLE IF NOT EXISTS credential (
        id TEXT PRIMARY KEY,
        data TEXT NOT NULL,
        created_at INTEGER NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS kv (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    )",
    "CREATE TABLE IF NOT EXISTS entity (
        kind TEXT NOT NULL,
        id TEXT NOT NULL,
        data TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (kind, id)
    )",
];

/// SQLite migration runner: each statement is idempotent.
pub fn migrate(connection: &rusqlite::Connection) -> Result<(), rusqlite::Error> {
    for statement in MIGRATIONS {
        connection.execute(statement, [])?;
    }
    // Older databases predate the session.parent_id column (fork linkage).
    let has_parent_id = connection
        .prepare("SELECT 1 FROM pragma_table_info('session') WHERE name = 'parent_id'")?
        .exists([])?;
    if !has_parent_id {
        connection.execute("ALTER TABLE session ADD COLUMN parent_id TEXT", [])?;
    }
    Ok(())
}
