use rusqlite::Connection;
use std::sync::Mutex;

pub struct AppState {
    pub db: Mutex<Connection>,
}

pub fn init_database(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS projects (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            description TEXT DEFAULT '',
            owner TEXT DEFAULT '',
            due_date TEXT DEFAULT '',
            progress REAL DEFAULT 0.0,
            created_at TEXT DEFAULT (datetime('now')),
            updated_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS task_phases (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            sort_order INTEGER DEFAULT 0,
            created_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS task_mains (
            id TEXT PRIMARY KEY,
            phase_id TEXT NOT NULL REFERENCES task_phases(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            status TEXT DEFAULT 'pending',
            sort_order INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS task_subs (
            id TEXT PRIMARY KEY,
            main_id TEXT NOT NULL REFERENCES task_mains(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            assignee TEXT DEFAULT '',
            start_date TEXT DEFAULT '',
            due_date TEXT DEFAULT '',
            completed INTEGER DEFAULT 0,
            sort_order INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS kanban_cards (
            id TEXT PRIMARY KEY,
            project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
            column_type TEXT NOT NULL DEFAULT 'todo',
            title TEXT NOT NULL,
            tags TEXT DEFAULT '[]',
            source_task_id TEXT DEFAULT '',
            sort_order INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS skills (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            excerpt TEXT DEFAULT '',
            tags TEXT DEFAULT '[]',
            file_path TEXT DEFAULT '',
            updated_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS bookmarks (
            id TEXT PRIMARY KEY,
            category TEXT DEFAULT '',
            title TEXT NOT NULL,
            url TEXT NOT NULL,
            sort_order INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS reviews (
            date TEXT PRIMARY KEY,
            file_path TEXT DEFAULT '',
            template_used TEXT DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        INSERT OR IGNORE INTO settings (key, value) VALUES ('workspace_root', '');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('skills_root', '');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('review_root', '');
        ",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();
        conn
    }

    #[test]
    fn test_init_creates_tables() {
        let conn = setup_test_db();
        // Verify tables exist
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        assert!(tables.contains(&"projects".to_string()));
        assert!(tables.contains(&"task_phases".to_string()));
        assert!(tables.contains(&"task_mains".to_string()));
        assert!(tables.contains(&"task_subs".to_string()));
        assert!(tables.contains(&"kanban_cards".to_string()));
        assert!(tables.contains(&"skills".to_string()));
        assert!(tables.contains(&"bookmarks".to_string()));
        assert!(tables.contains(&"reviews".to_string()));
        assert!(tables.contains(&"settings".to_string()));
    }

    #[test]
    fn test_project_crud() {
        let conn = setup_test_db();
        // Create
        conn.execute(
            "INSERT INTO projects (id, title, description, owner, due_date, progress) VALUES ('p1', 'Test Project', 'Desc', 'Me', '2026-12-31', 0.0)",
            [],
        ).unwrap();

        // Read
        let (title, progress): (String, f64) = conn
            .query_row("SELECT title, progress FROM projects WHERE id='p1'", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(title, "Test Project");
        assert_eq!(progress, 0.0);

        // Update
        conn.execute("UPDATE projects SET progress=50.0 WHERE id='p1'", []).unwrap();
        let progress: f64 = conn
            .query_row("SELECT progress FROM projects WHERE id='p1'", [], |row| row.get(0))
            .unwrap();
        assert!((progress - 50.0).abs() < 0.001);

        // Delete
        conn.execute("DELETE FROM projects WHERE id='p1'", []).unwrap();
        let count: i32 = conn
            .query_row("SELECT COUNT(*) FROM projects", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn test_task_phase_main_sub_relation() {
        let conn = setup_test_db();
        // Insert project
        conn.execute("INSERT INTO projects (id, title) VALUES ('p1', 'Project')", []).unwrap();
        // Insert phase
        conn.execute("INSERT INTO task_phases (id, project_id, title, sort_order) VALUES ('ph1', 'p1', 'Phase 1', 0)", []).unwrap();
        // Insert main task
        conn.execute("INSERT INTO task_mains (id, phase_id, title, status) VALUES ('m1', 'ph1', 'Main Task', 'pending')", []).unwrap();
        // Insert sub tasks
        conn.execute("INSERT INTO task_subs (id, main_id, title, completed) VALUES ('s1', 'm1', 'Sub 1', 0)", []).unwrap();
        conn.execute("INSERT INTO task_subs (id, main_id, title, completed) VALUES ('s2', 'm1', 'Sub 2', 1)", []).unwrap();

        // Verify data
        let phase_count: i32 = conn
            .query_row("SELECT COUNT(*) FROM task_phases WHERE project_id='p1'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(phase_count, 1);

        let sub_done: i32 = conn
            .query_row("SELECT COUNT(*) FROM task_subs WHERE main_id='m1' AND completed=1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(sub_done, 1);

        // Cascade delete should work
        conn.execute("DELETE FROM task_phases WHERE id='ph1'", []).unwrap();
        let main_count: i32 = conn
            .query_row("SELECT COUNT(*) FROM task_mains WHERE phase_id='ph1'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(main_count, 0);
    }

    #[test]
    fn test_settings_kv() {
        let conn = setup_test_db();
        // Insert
        conn.execute("INSERT INTO settings (key, value) VALUES ('theme', 'dark')", []).unwrap();
        // Read
        let val: String = conn
            .query_row("SELECT value FROM settings WHERE key='theme'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(val, "dark");
        // Upsert
        conn.execute("INSERT INTO settings (key, value) VALUES ('theme', 'light') ON CONFLICT(key) DO UPDATE SET value='light'", []).unwrap();
        let val: String = conn
            .query_row("SELECT value FROM settings WHERE key='theme'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(val, "light");
    }
}
