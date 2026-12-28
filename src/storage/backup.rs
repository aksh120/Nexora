use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use crate::core::error::{NexoraError, Result};
use crate::storage::db::SqliteConnection;

/// Database Backup and Recovery Manager
///
/// Ensures zero data loss through integrity verification (`PRAGMA integrity_check`),
/// automated WAL compaction (`PRAGMA wal_checkpoint`), and corruption recovery.
pub struct DatabaseBackupManager;

impl DatabaseBackupManager {
    /// Validates database file integrity using SQLite's internal B-tree check
    pub fn check_integrity(conn: &SqliteConnection) -> Result<bool> {
        let rows = conn.query("PRAGMA integrity_check(1);", &[], |r| Ok(r.get_text(0)))?;
        let status = rows.first().map(|s| s.as_str()).ok_or_else(|| NexoraError::Storage("No integrity result".into()))?;
        let is_ok = status.eq_ignore_ascii_case("ok");

        if is_ok {
            log::debug!("Database integrity verification passed: OK");
        } else {
            log::warn!("Database integrity check FAILED: {}", status);
        }

        Ok(is_ok)
    }

    /// Flushes all WAL (Write-Ahead Logging) journal pages back to the primary database file
    pub fn checkpoint_wal(conn: &SqliteConnection) -> Result<()> {
        conn.execute("PRAGMA wal_checkpoint(TRUNCATE);")?;
        log::debug!("Flushed SQLite WAL journal to disk (TRUNCATE mode).");
        Ok(())
    }

    /// Creates an atomic snapshot backup of the current database file
    pub fn create_backup(conn: &SqliteConnection, db_path: &Path, backup_path: &Path) -> Result<()> {
        if !db_path.exists() {
            return Err(NexoraError::Storage("Source database file does not exist".into()));
        }

        // VACUUM INTO creates a consistent SQLite snapshot including WAL content.
        let tmp = backup_path.with_extension(format!("snapshot.{}.tmp", std::process::id()));
        let snapshot = tmp.to_string_lossy().replace("'","''");
        conn.execute(&format!("VACUUM INTO '{snapshot}';"))?;
        let check = SqliteConnection::open(&tmp)?;
        if !Self::check_integrity(&check)? {
            return Err(NexoraError::Storage("Backup verification failed".into()));
        }
        drop(check);
        if backup_path.exists() {
            fs::copy(backup_path, backup_path.with_extension("previous.bak"))?;
        }
        fs::rename(&tmp, backup_path)?;
        log::info!("Created verified database backup at {:?}", backup_path);
        Ok(())
    }

    /// Restores the database from a verified backup file
    pub fn restore_from_backup(db_path: &Path, backup_path: &Path) -> Result<bool> {
        if !backup_path.exists() {
            log::warn!("No backup found at {:?} to restore from.", backup_path);
            return Ok(false);
        }

        // Verify backup is valid before restoring
        let test_conn = SqliteConnection::open(backup_path)?;
        if !Self::check_integrity(&test_conn)? {
            log::error!("Cannot restore: Backup file at {:?} is also corrupt!", backup_path);
            return Ok(false);
        }
        drop(test_conn);

        // Quarantine corrupted database file if it exists
        if db_path.exists() {
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let quarantine = db_path.with_extension(format!("corrupt.{}.bak", timestamp));
            log::warn!("Quarantining corrupted database to {:?}", quarantine);
            fs::rename(db_path, &quarantine)?;

            for ext in ["db-wal", "db-shm"] {
                let sidecar = db_path.with_extension(ext);
                if sidecar.exists() { fs::rename(sidecar, quarantine.with_extension(ext))?; }
            }
        }

        // Copy backup to db_path
        fs::copy(backup_path, db_path)?;
        log::info!("Successfully restored database from backup {:?}", backup_path);
        Ok(true)
    }

    /// Verifies database integrity at startup and automatically repairs/restores if needed
    pub fn open_or_recover(db_path: &Path, backup_path: &Path) -> Result<Arc<SqliteConnection>> {
        if db_path.exists() {
            for attempt in 0..3 {
                let probe = SqliteConnection::open(db_path).and_then(|conn| {
                    Self::check_integrity(&conn).map(|ok| (conn, ok))
                });
                match probe {
                    Ok((conn, true)) => { conn.migrate()?; return Ok(Arc::new(conn)); }
                    Ok((conn, false)) => drop(conn),
                    Err(e) => {
                        let msg = e.to_string();
                        if attempt < 2 && (msg.contains("code 5)") || msg.contains("code 6)")) {
                            std::thread::sleep(std::time::Duration::from_millis(100 << attempt));
                            continue;
                        }
                        // SQLITE_CORRUPT or SQLITE_NOTADB only. Never replace a busy file.
                        if !msg.contains("code 11)") && !msg.contains("code 26)") { return Err(e); }
                    }
                }
                for candidate in [backup_path.to_owned(), backup_path.with_extension("previous.bak")] {
                    if Self::restore_from_backup(db_path, &candidate)? {
                        let conn = SqliteConnection::open(db_path)?;
                        conn.migrate()?;
                        return Ok(Arc::new(conn));
                    }
                }
                return Err(NexoraError::Storage("No verified database backup available".into()));
            }
            return Err(NexoraError::Storage("Database unavailable".into()));
        }

        // Fresh database initialization
        let conn = SqliteConnection::open(db_path)?;
        conn.migrate()?;
        let conn_arc = Arc::new(conn);

        // Create initial clean backup
        let _ = Self::create_backup(&conn_arc, db_path, backup_path);

        Ok(conn_arc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_profile_is_never_replaced() {
        let root = std::env::temp_dir().join(format!("nexora-lock-{}-{}", std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&root).unwrap();
        let db = root.join("profile.db");
        let bak = root.join("profile.db.bak");
        let c = DatabaseBackupManager::open_or_recover(&db, &bak).unwrap();
        c.execute("INSERT INTO history (url,title,visit_time) VALUES ('local','sentinel',1)").unwrap();
        c.execute("PRAGMA journal_mode=DELETE; PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE;").unwrap();
        assert!(DatabaseBackupManager::open_or_recover(&db, &bak).is_err());
        c.rollback().unwrap();
        drop(c);
        let c = DatabaseBackupManager::open_or_recover(&db, &bak).unwrap();
        assert_eq!(c.query("SELECT title FROM history", &[], |r| Ok(r.get_text(0))).unwrap(), ["sentinel"]);
        assert!(!fs::read_dir(&root).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("corrupt")));
    }

    #[test]
    fn test_database_integrity_check() {
        let conn = SqliteConnection::open_in_memory().expect("in memory db");
        conn.migrate().expect("migrate");

        let is_ok = DatabaseBackupManager::check_integrity(&conn).expect("integrity check");
        assert!(is_ok, "Clean migrated database must pass integrity check");
    }

    #[test]
    fn test_backup_and_recovery_flow() {
        let temp_dir = std::env::temp_dir().join(format!("nexora_backup_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&temp_dir);

        let db_path = temp_dir.join("test.db");
        let backup_path = temp_dir.join("test.db.bak");

        // 1. Create original database with data
        let conn = SqliteConnection::open(&db_path).expect("open db");
        conn.migrate().expect("migrate");
        conn.execute("INSERT INTO history (url, title, visit_time) VALUES ('https://example.com', 'Example', 12345);")
            .expect("insert");

        // 2. Create backup
        DatabaseBackupManager::create_backup(&conn, &db_path, &backup_path).expect("create backup");
        assert!(backup_path.exists());
        drop(conn);

        // 3. Intentionally corrupt the original database by overwriting header bytes
        fs::write(&db_path, b"CORRUPTED_DATABASE_GARBAGE_HEADER_DATA_1234567890").expect("corrupt");

        // 4. Run open_or_recover
        let recovered = DatabaseBackupManager::open_or_recover(&db_path, &backup_path);
        assert!(recovered.is_ok(), "Auto-recovery from backup must succeed");
        let conn = recovered.unwrap();

        // 5. Verify restored data
        let rows = conn.query("SELECT url FROM history WHERE url = 'https://example.com';", &[], |r| Ok(r.get_text(0)))
            .expect("query recovered db");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0], "https://example.com");

        // Cleanup
        drop(conn);
        let _ = fs::remove_dir_all(temp_dir);
    }
}

