//! An OS advisory lock on a file, held while `work` runs. The kernel drops it when
//! its holder exits, so a crashed `doge` never leaves a stale lock behind.

use std::io::{ErrorKind, IsTerminal};
use std::path::Path;

/// `waiting` is printed (on a terminal) when another process holds the lock. The
/// error is about taking the lock; `work`'s own result is returned as is.
pub fn exclusive<T>(path: &Path, waiting: &str, work: impl FnOnce() -> T) -> std::io::Result<T> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    let mut lock = fd_lock::RwLock::new(file);
    let blocked = matches!(lock.try_write(), Err(err) if err.kind() == ErrorKind::WouldBlock);
    if blocked && std::io::stderr().is_terminal() {
        crate::style::eprint_block(&format!("{waiting}\n"));
    }
    let _held = lock.write()?;
    Ok(work())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_holder_waits_for_the_first() {
        let dir = std::env::temp_dir().join(format!("doge-file-lock-{}", std::process::id()));
        let path = dir.join("held.lock");
        let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (entered, wait_entered) = std::sync::mpsc::channel();
        let first = {
            let (path, order) = (path.clone(), order.clone());
            std::thread::spawn(move || {
                exclusive(&path, "", || {
                    entered.send(()).expect("signal the lock is held");
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    order.lock().expect("order").push("first");
                })
            })
        };
        wait_entered.recv().expect("the first holder starts");
        exclusive(&path, "", || order.lock().expect("order").push("second"))
            .expect("the second holder gets the lock");
        first.join().expect("first thread").expect("first holder");
        assert_eq!(*order.lock().expect("order"), ["first", "second"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
