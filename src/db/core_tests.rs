use super::*;

#[test]
fn block_on_runs_a_future_to_completion() {
    match block_on(async { 21 + 21 }) {
        Ok(value) => assert_eq!(value, 42),
        Err(err) => panic!("runtime unavailable: {err}"),
    }
}

#[test]
fn with_write_lock_returns_the_operation_result() {
    let value = with_write_lock(|| "held");
    assert_eq!(value, "held");
}

#[test]
fn write_lock_is_reacquirable_after_release() {
    with_write_lock(|| ());
    with_write_lock(|| ());
}

// In-memory harness: proves the async plumbing round-trips a real turso
// connection without touching the on-disk data dir.
#[test]
fn in_memory_connection_answers_a_query() {
    let result = block_on(async {
        let database = Builder::new_local(":memory:").build().await?;
        let conn = database.connect()?;
        conn.execute("CREATE TABLE probe (id INTEGER)", ()).await?;
        conn.execute("INSERT INTO probe (id) VALUES (7)", ())
            .await?;
        let mut rows = conn.query("SELECT id FROM probe", ()).await?;
        let row = match rows.next().await? {
            Some(row) => row,
            None => return Err("probe row missing".into()),
        };
        let probe_id: i64 = row.get_value(0)?.as_integer().copied().unwrap_or_default();
        Ok::<i64, Box<dyn Error + Send + Sync>>(probe_id)
    });
    match result {
        Ok(Ok(probe_id)) => assert_eq!(probe_id, 7),
        Ok(Err(err)) => panic!("in-memory probe failed: {err}"),
        Err(err) => panic!("runtime unavailable: {err}"),
    }
}
