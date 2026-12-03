//! The user-facing members and the bowl channel; the copy-at-the-boundary model
//! lives in [`crate::pack`].

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use crate::args::{needs, seconds_arg};
use crate::display::brief;
use crate::error::{DogeError, DogeResult, BIG_STACK_BYTES};
use crate::pack::{pack_value, unpack_packed, PackMode, Packed, PackedError, PupEntry};
use crate::value::{BowlData, PupState, Value};

/// One end of a bowl. Every bowl value on every pup, and every bowl in transit
/// between pups, holds one handle; the channel counts them, so a `sniff` can tell
/// when no handle outside the ones waiting in `sniff` is left to drop a value.
#[derive(Debug)]
pub struct BowlHandle {
    channel: Arc<Channel>,
}

#[derive(Debug, Default)]
struct Channel {
    state: Mutex<ChannelState>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct ChannelState {
    queue: VecDeque<Packed>,
    handles: usize,
    sniffing: usize,
    closed: bool,
}

enum SniffFailure {
    Closed,
    NoWriters,
    TimedOut,
}

impl BowlHandle {
    pub fn new() -> BowlHandle {
        let channel = Arc::new(Channel::default());
        channel.lock().handles = 1;
        BowlHandle { channel }
    }

    /// `false` once the bowl is closed.
    fn put(&self, value: Packed) -> bool {
        let mut state = self.channel.lock();
        if state.closed {
            return false;
        }
        state.queue.push_back(value);
        self.channel.changed.notify_all();
        true
    }

    fn close(&self) {
        self.channel.lock().closed = true;
        self.channel.changed.notify_all();
    }

    /// Waits for a value until `deadline`, or forever without one. Each handle
    /// held by a sniffer is one that cannot drop while it waits, so when every
    /// other handle is waiting too, nothing can ever arrive.
    fn take(&self, deadline: Option<Instant>) -> Result<Packed, SniffFailure> {
        let mut state = self.channel.lock();
        loop {
            if let Some(value) = state.queue.pop_front() {
                return Ok(value);
            }
            if state.closed {
                return Err(SniffFailure::Closed);
            }
            if state.handles <= state.sniffing + 1 {
                return Err(SniffFailure::NoWriters);
            }
            let wait = match deadline {
                None => None,
                Some(deadline) => match deadline.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => Some(left),
                    _ => return Err(SniffFailure::TimedOut),
                },
            };
            state.sniffing += 1;
            self.channel.changed.notify_all();
            state = match wait {
                None => self
                    .channel
                    .changed
                    .wait(state)
                    .unwrap_or_else(|poison| poison.into_inner()),
                Some(left) => {
                    self.channel
                        .changed
                        .wait_timeout(state, left)
                        .unwrap_or_else(|poison| poison.into_inner())
                        .0
                }
            };
            state.sniffing -= 1;
        }
    }
}

impl Channel {
    /// A pup that panicked holding the lock is a compiler bug already reported;
    /// the queue itself is still sound.
    fn lock(&self) -> MutexGuard<'_, ChannelState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

/// Cloning a handle is how both sides of a pup boundary reach one channel.
impl Clone for BowlHandle {
    fn clone(&self) -> BowlHandle {
        self.channel.lock().handles += 1;
        BowlHandle {
            channel: Arc::clone(&self.channel),
        }
    }
}

impl Drop for BowlHandle {
    fn drop(&mut self) {
        self.channel.lock().handles -= 1;
        self.channel.changed.notify_all();
    }
}

impl Default for BowlHandle {
    fn default() -> Self {
        BowlHandle::new()
    }
}

/// Shared by both engines: the compiler passes a generated trampoline, the
/// interpreter a closure that runs a fresh interpreter. A thread the OS refuses
/// to start is a catchable `IOError`.
pub fn spawn_pup<F>(job: F) -> DogeResult
where
    F: FnOnce() -> Result<Packed, PackedError> + Send + 'static,
{
    std::thread::Builder::new()
        .stack_size(BIG_STACK_BYTES)
        .spawn(job)
        .map(Value::pup)
        .map_err(|err| DogeError::io_error(format!("cannot start a pup: {err}")))
}

/// The callee's captures and the caller's globals are snapshotted in; each
/// argument is transferred in.
pub fn pack_zoom(entry: PupEntry, globals: Packed, f: &Value, args: &Value) -> DogeResult {
    if !matches!(
        f,
        Value::Function(_) | Value::Class(_) | Value::BoundMethod(_)
    ) {
        return Err(needs("pack.zoom", "something callable to run", f));
    }
    let items = match args {
        Value::List(items) => items.borrow(),
        _ => return Err(needs("pack.zoom", "a List of arguments", args)),
    };
    let packed_f = pack_value(f, PackMode::Snapshot)?;
    let mut packed_args = Vec::with_capacity(items.len());
    for item in items.iter() {
        packed_args.push(pack_value(item, PackMode::Transfer)?);
    }
    drop(items);
    spawn_pup(move || entry(globals, packed_f, packed_args))
}

/// Re-raises the error the pup hit with its own file/line. A second fetch of the
/// same pup is a catchable error.
pub fn pack_fetch(pup: &Value) -> DogeResult {
    let pup = match pup {
        Value::Pup(pup) => pup,
        _ => return Err(needs("pack.fetch", "a Pup", pup)),
    };
    let handle = match pup.state.replace(PupState::Fetched) {
        PupState::Running(handle) => handle,
        PupState::Fetched => {
            return Err(DogeError::value_error(
                "this pup was already fetched: a pup's result can only be taken once",
            ))
        }
    };
    match handle.join() {
        Ok(Ok(value)) => Ok(unpack_packed(value)),
        Ok(Err(err)) => Err(err.into_error()),
        // Generated code and the interpreter are panic-free by construction, so an
        // unwound pup thread is a compiler bug, surfaced without leaking Rust.
        Err(_) => Err(DogeError::io_error("a pup crashed unexpectedly")),
    }
}

pub fn pack_bowl() -> DogeResult {
    Ok(Value::bowl(BowlHandle::new()))
}

/// Transfers `value`, so a socket moves along. A closed bowl is a catchable
/// `IOError`.
pub fn pack_drop(bowl: &Value, value: &Value) -> DogeResult {
    let bowl = bowl_arg("drop", bowl)?;
    let packed = pack_value(value, PackMode::Transfer)?;
    if bowl.handle.put(packed) {
        Ok(Value::None)
    } else {
        Err(DogeError::io_error(
            "this bowl is closed, so nothing more can be dropped in",
        ))
    }
}

/// Values already in the bowl can still be sniffed; idempotent.
pub fn pack_close(bowl: &Value) -> DogeResult {
    bowl_arg("close", bowl)?.handle.close();
    Ok(Value::None)
}

/// Waits for a value, or at most `seconds` (`0` only looks; one past the
/// clock's range waits forever). An empty bowl that
/// is closed, or that no one left could drop into, or a wait past `seconds`, is a
/// catchable `IOError` rather than a forever-block.
pub fn pack_sniff(bowl: &Value, seconds: &Value) -> DogeResult {
    let bowl = bowl_arg("sniff", bowl)?;
    let deadline = match seconds {
        Value::None => None,
        _ => Instant::now().checked_add(seconds_arg("pack.sniff", seconds)?),
    };
    match bowl.handle.take(deadline) {
        Ok(value) => Ok(unpack_packed(value)),
        Err(SniffFailure::Closed) => Err(DogeError::io_error(
            "this bowl is closed and empty, so there is nothing left to sniff",
        )),
        Err(SniffFailure::NoWriters) => Err(DogeError::io_error(
            "this bowl is empty and every writer is gone, so there is nothing left to sniff",
        )),
        Err(SniffFailure::TimedOut) => Err(DogeError::io_error(format!(
            "pack.sniff timed out: nothing arrived in the bowl within {} seconds",
            brief(seconds)
        ))),
    }
}

fn bowl_arg<'a>(fname: &str, value: &'a Value) -> DogeResult<&'a BowlData> {
    match value {
        Value::Bowl(bowl) => Ok(bowl),
        _ => Err(needs(format_args!("pack.{fname}"), "a Bowl", value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::pack::finish_pup;

    /// zoom's argument checks fire before the trampoline is ever invoked.
    fn stub_entry(_globals: Packed, _f: Packed, _args: Vec<Packed>) -> Result<Packed, PackedError> {
        finish_pup(Ok(Value::None))
    }

    #[test]
    fn a_pup_returns_its_value_through_fetch() {
        let pup = spawn_pup(|| finish_pup(Ok(Value::int(49)))).unwrap();
        assert!(crate::values_equal(
            &pack_fetch(&pup).unwrap(),
            &Value::int(49)
        ));
    }

    #[test]
    fn a_pups_error_is_re_raised_by_fetch() {
        let pup = spawn_pup(|| finish_pup(Err(DogeError::value_error("pup went bad")))).unwrap();
        let err = pack_fetch(&pup).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(err.message, "pup went bad");
    }

    #[test]
    fn fetching_twice_is_a_catchable_error() {
        let pup = spawn_pup(|| finish_pup(Ok(Value::None))).unwrap();
        pack_fetch(&pup).unwrap();
        assert_eq!(pack_fetch(&pup).unwrap_err().kind, ErrorKind::ValueError);
    }

    #[test]
    fn fetch_and_bowl_ops_reject_wrong_handles() {
        assert_eq!(
            pack_fetch(&Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            pack_drop(&Value::int(1), &Value::None).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            pack_sniff(&Value::int(1), &Value::None).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn a_bowl_carries_a_value_between_threads() {
        let bowl = pack_bowl().unwrap();
        // Only the Send channel handle crosses, as with a real zoomed bowl.
        let handle = match &bowl {
            Value::Bowl(bowl) => bowl.handle.clone(),
            _ => unreachable!(),
        };
        let pup = spawn_pup(move || {
            pack_drop(&Value::bowl(handle), &Value::str("treat")).ok();
            finish_pup(Ok(Value::None))
        })
        .unwrap();
        assert!(
            matches!(pack_sniff(&bowl, &Value::None).unwrap(), Value::Str(s) if &*s == "treat")
        );
        pack_fetch(&pup).unwrap();
    }

    fn handle_of(bowl: &Value) -> BowlHandle {
        match bowl {
            Value::Bowl(bowl) => bowl.handle.clone(),
            _ => unreachable!(),
        }
    }

    fn sniff_message(bowl: &Value, seconds: Value) -> String {
        let err = pack_sniff(bowl, &seconds).unwrap_err();
        assert_eq!(err.kind, ErrorKind::IOError);
        err.message
    }

    const NO_WRITERS: &str =
        "this bowl is empty and every writer is gone, so there is nothing left to sniff";

    #[test]
    fn a_bowl_no_one_else_holds_raises_once_empty() {
        let bowl = pack_bowl().unwrap();
        pack_drop(&bowl, &Value::int(1)).unwrap();
        assert!(crate::values_equal(
            &pack_sniff(&bowl, &Value::None).unwrap(),
            &Value::int(1)
        ));
        assert_eq!(sniff_message(&bowl, Value::None), NO_WRITERS);
    }

    #[test]
    fn sniff_raises_when_the_last_writer_pup_ends() {
        let bowl = pack_bowl().unwrap();
        let handle = handle_of(&bowl);
        let pup = spawn_pup(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            pack_drop(&Value::bowl(handle), &Value::str("treat")).ok();
            finish_pup(Ok(Value::None))
        })
        .unwrap();
        assert!(
            matches!(pack_sniff(&bowl, &Value::None).unwrap(), Value::Str(s) if &*s == "treat")
        );
        assert_eq!(sniff_message(&bowl, Value::None), NO_WRITERS);
        pack_fetch(&pup).unwrap();
    }

    #[test]
    fn sniffers_waiting_on_each_other_both_raise() {
        let bowl = pack_bowl().unwrap();
        let handle = handle_of(&bowl);
        let pup = spawn_pup(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            let other = Value::bowl(handle);
            finish_pup(pack_sniff(&other, &Value::None))
        })
        .unwrap();
        assert_eq!(sniff_message(&bowl, Value::None), NO_WRITERS);
        assert_eq!(pack_fetch(&pup).unwrap_err().message, NO_WRITERS);
    }

    #[test]
    fn a_closed_bowl_drains_then_raises_and_refuses_drops() {
        let bowl = pack_bowl().unwrap();
        let _writer = handle_of(&bowl);
        pack_drop(&bowl, &Value::int(7)).unwrap();
        pack_close(&bowl).unwrap();
        pack_close(&bowl).unwrap();
        assert_eq!(
            pack_drop(&bowl, &Value::int(8)).unwrap_err().message,
            "this bowl is closed, so nothing more can be dropped in"
        );
        assert!(crate::values_equal(
            &pack_sniff(&bowl, &Value::None).unwrap(),
            &Value::int(7)
        ));
        assert_eq!(
            sniff_message(&bowl, Value::None),
            "this bowl is closed and empty, so there is nothing left to sniff"
        );
        assert_eq!(
            pack_close(&Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn sniff_with_seconds_gives_up_in_time() {
        let bowl = pack_bowl().unwrap();
        let _writer = handle_of(&bowl);
        let started = std::time::Instant::now();
        assert_eq!(
            sniff_message(&bowl, Value::Float(0.05)),
            "pack.sniff timed out: nothing arrived in the bowl within 0.05 seconds"
        );
        assert!(started.elapsed() >= std::time::Duration::from_millis(45));
        assert_eq!(
            sniff_message(&bowl, Value::int(0)),
            "pack.sniff timed out: nothing arrived in the bowl within 0 seconds"
        );
        pack_drop(&bowl, &Value::int(3)).unwrap();
        assert!(crate::values_equal(
            &pack_sniff(&bowl, &Value::int(0)).unwrap(),
            &Value::int(3)
        ));
        assert_eq!(
            pack_sniff(&bowl, &Value::int(-1)).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn zoom_rejects_a_non_callable_and_non_list() {
        assert_eq!(
            pack_zoom(
                stub_entry,
                Packed::None,
                &Value::int(3),
                &Value::list(vec![])
            )
            .unwrap_err()
            .kind,
            ErrorKind::TypeError
        );
        let f = Value::function(0, "worker", vec![]);
        assert_eq!(
            pack_zoom(stub_entry, Packed::None, &f, &Value::int(3))
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn sending_a_pup_across_a_boundary_is_rejected() {
        let inner = spawn_pup(|| finish_pup(Ok(Value::None))).unwrap();
        let bowl = pack_bowl().unwrap();
        assert_eq!(
            pack_drop(&bowl, &inner).unwrap_err().kind,
            ErrorKind::TypeError
        );
        pack_fetch(&inner).unwrap();
    }
}
