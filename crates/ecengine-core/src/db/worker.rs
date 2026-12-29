use crate::db::migrations::{open_database, open_in_memory};
use crate::error::{CoreError, Result};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use tokio::sync::oneshot;

type DbJob = Box<dyn FnOnce(&mut Connection) + Send + 'static>;

/// Owns a dedicated OS thread holding the SQLite connection so all database
/// reads/writes run off the async Tokio runtime and UI threads.
#[derive(Clone)]
pub struct DbWorker {
    tx: mpsc::Sender<DbJob>,
    path: Option<PathBuf>,
}

impl DbWorker {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path_buf = path.as_ref().to_path_buf();
        let (init_tx, init_rx) = mpsc::channel::<Result<()>>();
        let (tx, rx) = mpsc::channel::<DbJob>();
        let worker_path = path_buf.clone();

        std::thread::Builder::new()
            .name("ecengine-sqlite".into())
            .spawn(move || {
                let mut conn = match open_database(&worker_path) {
                    Ok(c) => {
                        let _ = init_tx.send(Ok(()));
                        c
                    }
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };
                while let Ok(job) = rx.recv() {
                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        job(&mut conn);
                    }));
                    if res.is_err() {
                        eprintln!("[ecengine-sqlite] recovered from panic inside DB job");
                    }
                    if !conn.is_autocommit() {
                        let _ = conn.execute_batch("ROLLBACK");
                    }
                }
            })
            .map_err(CoreError::Io)?;

        init_rx
            .recv()
            .map_err(|_| CoreError::Other("SQLite worker exited during initialization".into()))??;

        Ok(Self {
            tx,
            path: Some(path_buf),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let (init_tx, init_rx) = mpsc::channel::<Result<()>>();
        let (tx, rx) = mpsc::channel::<DbJob>();

        std::thread::Builder::new()
            .name("ecengine-sqlite-mem".into())
            .spawn(move || {
                let mut conn = match open_in_memory() {
                    Ok(c) => {
                        let _ = init_tx.send(Ok(()));
                        c
                    }
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };
                while let Ok(job) = rx.recv() {
                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        job(&mut conn);
                    }));
                    if res.is_err() {
                        eprintln!("[ecengine-sqlite] recovered from panic inside DB job");
                    }
                    if !conn.is_autocommit() {
                        let _ = conn.execute_batch("ROLLBACK");
                    }
                }
            })
            .map_err(CoreError::Io)?;

        init_rx
            .recv()
            .map_err(|_| CoreError::Other("In-memory SQLite worker failed to start".into()))??;

        Ok(Self { tx, path: None })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub async fn call<F, T>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let (resp_tx, resp_rx) = oneshot::channel();
        let job: DbJob = Box::new(move |conn| {
            let res = f(conn);
            let _ = resp_tx.send(res);
        });
        self.tx
            .send(job)
            .map_err(|_| CoreError::Other("SQLite worker thread has shut down".into()))?;
        resp_rx
            .await
            .map_err(|_| CoreError::Other("SQLite worker dropped response channel".into()))?
    }

    /// Synchronous call variant for non-async callers (e.g., CLI/FFI/cleanup hooks).
    pub fn call_blocking<F, T>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let (resp_tx, resp_rx) = mpsc::channel();
        let job: DbJob = Box::new(move |conn| {
            let res = f(conn);
            let _ = resp_tx.send(res);
        });
        self.tx
            .send(job)
            .map_err(|_| CoreError::Other("SQLite worker thread has shut down".into()))?;
        resp_rx
            .recv()
            .map_err(|_| CoreError::Other("SQLite worker dropped blocking channel".into()))?
    }
}
