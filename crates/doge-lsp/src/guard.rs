//! Every message is handled on a thread with the stack the front end needs, and
//! that thread's boundary catches a panic: a compiler bug answers one request
//! with an internal error instead of taking the server down. This relies on the
//! release profile unwinding on panic, which is Rust's default.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, PoisonError};

/// Runs `work` on a big-stack thread (the current one when no thread can be
/// started), returning the panic message if it panicked.
pub fn guarded<T: Send>(work: impl FnOnce() -> T + Send) -> Result<T, String> {
    let slot = Mutex::new(Some(work));
    let outcome = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(doge_compiler::FRONT_END_STACK_BYTES)
            .spawn_scoped(scope, || {
                let run = slot.lock().ok().and_then(|mut slot| slot.take());
                run.map(|run| run())
            })
            .map(|worker| worker.join())
    });
    match outcome {
        Ok(Ok(Some(result))) => Ok(result),
        Ok(Err(panic)) => Err(panic_message(panic.as_ref())),
        Ok(Ok(None)) | Err(_) => {
            let run = slot
                .into_inner()
                .unwrap_or_else(PoisonError::into_inner)
                .expect("compiler bug: the work neither ran nor stayed behind");
            catch_unwind(AssertUnwindSafe(run)).map_err(|panic| panic_message(panic.as_ref()))
        }
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|message| message.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no panic message)".to_string())
}

/// What the client is told when handling `method` panicked. The full report,
/// with the bug-report link, is already in the server's log (stderr).
pub fn bug_message(method: &str, panic: &str) -> String {
    format!(
        "very bug. much sorry. doge crashed while handling {method} ({panic}). this is a doge \
         bug, not your script: the Doge language server log has the report to file"
    )
}
