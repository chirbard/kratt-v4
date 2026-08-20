use std::error::Error;
use std::future::Future;
use std::sync::{Mutex, MutexGuard, OnceLock};

use tokio::runtime::Runtime;
use turso::{Builder, Connection, Database};

use crate::paths;

// One process-wide tokio runtime: turso is async, the rest of the app is
// plain blocking code, so every DB call funnels through block_on.
fn runtime() -> Result<&'static Runtime, Box<dyn Error + Send + Sync>> {
    static RUNTIME: OnceLock<std::io::Result<Runtime>> = OnceLock::new();
    match RUNTIME.get_or_init(Runtime::new) {
        Ok(runtime) => Ok(runtime),
        Err(err) => Err(format!("tokio runtime: {err}").into()),
    }
}

pub fn block_on<F>(future: F) -> Result<F::Output, Box<dyn Error + Send + Sync>>
where
    F: Future,
{
    Ok(runtime()?.block_on(future))
}

// Turso sync and checkpoint operations mutate database-wide state and can
// dissolve a transaction on another connection. Every write pass and every
// sync operation must serialize on this lock.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn acquire_write_lock() -> MutexGuard<'static, ()> {
    match WRITE_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub fn with_write_lock<Output>(operation: impl FnOnce() -> Output) -> Output {
    let _write_guard = acquire_write_lock();
    operation()
}

static DATABASE: OnceLock<Database> = OnceLock::new();

pub fn open_connection() -> Result<Connection, Box<dyn Error + Send + Sync>> {
    if let Some(database) = DATABASE.get() {
        return Ok(database.connect()?);
    }
    std::fs::create_dir_all(paths::data_dir())?;
    let database = block_on(open_local())??;
    // A concurrent opener winning the race is fine — both handles point at
    // the same file; keep whichever landed in the cell.
    let _ = DATABASE.set(database);
    match DATABASE.get() {
        Some(database) => Ok(database.connect()?),
        None => Err("database cell empty after initialization".into()),
    }
}

async fn open_local() -> Result<Database, Box<dyn Error + Send + Sync>> {
    let database = Builder::new_local(&paths::data_file("kratt.db"))
        .experimental_index_method(true)
        .build()
        .await?;
    Ok(database)
}

#[cfg(test)]
#[path = "core_tests.rs"]
mod tests;
