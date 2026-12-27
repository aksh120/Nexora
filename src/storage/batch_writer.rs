//! One ordered history queue. Clear and flush are barriers between transactions.
use std::sync::{Arc, mpsc::{channel, Sender, Receiver}};
use crate::core::error::{NexoraError, Result};
use crate::storage::db::{SqliteConnection, SqliteValue};

pub enum DbWriteTask {
    AddVisit { url: String, title: String, timestamp: i64 },
    Barrier { clear: bool, ack: Sender<Result<()>> },
    Stop,
}

pub struct BatchDatabaseWriter {
    sender: Sender<DbWriteTask>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl BatchDatabaseWriter {
    pub fn new(conn: Arc<SqliteConnection>) -> Self {
        let (sender, rx) = channel();
        let worker = std::thread::spawn(move || Self::worker_loop(conn, rx));
        Self { sender, worker: Some(worker) }
    }

    pub fn push(&self, task: DbWriteTask) -> bool { self.sender.send(task).is_ok() }

    fn barrier(&self, clear: bool) -> Result<()> {
        let (ack, receipt) = channel();
        self.sender.send(DbWriteTask::Barrier { clear, ack }).map_err(|e| NexoraError::Storage(e.to_string()))?;
        receipt.recv().map_err(|e| NexoraError::Storage(e.to_string()))?
    }

    pub fn clear_sync(&self) -> Result<()> { self.barrier(true) }
    pub fn flush_sync(&self) -> Result<()> { self.barrier(false) }

    fn worker_loop(conn: Arc<SqliteConnection>, rx: Receiver<DbWriteTask>) {
        let mut pending = Ok(());
        while let Ok(first) = rx.recv() {
            let mut visits = Vec::new();
            let mut barrier = None;
            for task in std::iter::once(first).chain(rx.try_iter()).take(128) {
                match task {
                    DbWriteTask::AddVisit { url, title, timestamp } => visits.push((url,title,timestamp)),
                    other => { barrier = Some(other); break; }
                }
            }
            if !visits.is_empty() {
                let result = conn.transaction(|run| {
                    for (url,title,time) in visits {
                        if url.trim().is_empty() { continue; }
                        let params = [SqliteValue::Text(title),SqliteValue::Integer(time),SqliteValue::Text(url)];
                        if run("UPDATE history SET title=?,visit_time=?,visit_count=visit_count+1 WHERE id=(SELECT id FROM history WHERE url=? LIMIT 1)", &params)? == 0 {
                            run("INSERT INTO history(title,visit_time,url,visit_count,typed_count) VALUES(?,?,?,1,0)", &params)?;
                        }
                    }
                    Ok(())
                });
                if let Err(e) = result { log::error!("History batch rolled back: {e}"); pending = Err(e); }
            }
            match barrier {
                Some(DbWriteTask::Stop) => break,
                Some(DbWriteTask::Barrier {clear,ack}) => {
                    let status = std::mem::replace(&mut pending, Ok(()));
                    let _ = ack.send(if clear { conn.execute("DELETE FROM history").map(|_| ()) } else { status });
                }
                _ => {}
            }
        }
    }
}

impl Drop for BatchDatabaseWriter {
    fn drop(&mut self) {
        self.push(DbWriteTask::Stop);
        if let Some(thread) = self.worker.take() { let _ = thread.join(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_batch_database_writer_lifecycle() {
        let conn = Arc::new(SqliteConnection::open_in_memory().unwrap());
        conn.migrate().unwrap();

        let writer = BatchDatabaseWriter::new(conn.clone());

        for i in 0..100 {
            writer.push(DbWriteTask::AddVisit {
                url: format!("https://benchmark-site-{}.com", i),
                title: format!("Benchmark Visit #{}", i),
                timestamp: 1700000000 + i,
            });
        }

        writer.flush_sync().unwrap();

        let count: i64 = conn
            .query("SELECT COUNT(*) FROM history;", &[], |r| Ok(r.get_i64(0)))
            .unwrap()
            .first()
            .copied()
            .unwrap_or(0);

        assert_eq!(count, 100);
        let visit = || DbWriteTask::AddVisit { url:"https://example.org".into(), title:"test".into(), timestamp:1 };
        writer.push(visit());
        writer.clear_sync().unwrap();
        assert_eq!(conn.query("SELECT count(*) FROM history",&[],|r| Ok(r.get_i64(0))).unwrap(),vec![0]);
        conn.execute("CREATE TRIGGER fail BEFORE INSERT ON history BEGIN SELECT RAISE(ABORT,'fail'); END;").unwrap();
        writer.push(visit());
        assert!(writer.flush_sync().is_err());
        conn.execute("DROP TRIGGER fail").unwrap();
        writer.push(visit());
        writer.flush_sync().unwrap();
        assert_eq!(conn.query("SELECT count(*) FROM history",&[],|r| Ok(r.get_i64(0))).unwrap(),vec![1]);
    }
}

