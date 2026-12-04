//! The user-facing members and the bowl channel; the copy-at-the-boundary model
//! lives in [`crate::pack`].

use std::collections::VecDeque;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;
use std::time::Instant;

use crate::args::{needs, seconds_arg};
use crate::display::brief;
use crate::error::{DogeError, DogeResult, BIG_STACK_BYTES};
use crate::interrupt::{self, check_interrupt, deadline_after, next_wait};
use crate::pack::{pack_value, unpack_packed, PackMode, Packed, PackedError, PupEntry};
use crate::value::{BowlData, PupState, Value};
use crate::zoom::{snapshot_globals, ZoomTable};

/// One end of a bowl. Every bowl value holds one, owned by the pup it lives on;
/// a handle packed for another pup is in transit until that pup unpacks it. The
/// channel counts handles per owner, so `sniff` can tell when every handle left
/// belongs to a pup waiting in `sniff` itself, and nothing can ever arrive.
#[derive(Debug)]
pub struct BowlHandle {
    channel: Arc<Channel>,
    owner: Option<ThreadId>,
}

#[derive(Debug, Default)]
struct Channel {
    state: Mutex<ChannelState>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct ChannelState {
    queue: VecDeque<Packed>,
    owners: Vec<(ThreadId, usize)>,
    in_transit: usize,
    sniffers: Vec<ThreadId>,
    closed: bool,
}

impl ChannelState {
    fn hold(&mut self, owner: Option<ThreadId>) {
        let Some(owner) = owner else {
            self.in_transit = self.in_transit.saturating_add(1);
            return;
        };
        match self.owners.iter_mut().find(|(id, _)| *id == owner) {
            Some((_, count)) => *count = count.saturating_add(1),
            None => self.owners.push((owner, 1)),
        }
    }

    fn release(&mut self, owner: Option<ThreadId>) {
        let Some(owner) = owner else {
            self.in_transit = self.in_transit.saturating_sub(1);
            return;
        };
        let Some(at) = self.owners.iter().position(|(id, _)| *id == owner) else {
            return;
        };
        let emptied = self.owners.get_mut(at).is_some_and(|(_, count)| {
            *count = count.saturating_sub(1);
            *count == 0
        });
        if emptied {
            self.owners.swap_remove(at);
        }
    }

    /// Whether a handle in transit, or on a pup other than `me` that is not
    /// itself waiting in `sniff`, could still drop a value.
    fn writers_left(&self, me: ThreadId) -> bool {
        self.in_transit > 0
            || self
                .owners
                .iter()
                .any(|(id, _)| *id != me && !self.sniffers.contains(id))
    }
}

enum SniffFailure {
    Closed,
    NoWriters,
    TimedOut,
    Interrupted(DogeError),
}

impl BowlHandle {
    pub fn new() -> BowlHandle {
        let channel = Arc::new(Channel::default());
        let owner = Some(std::thread::current().id());
        channel.lock().hold(owner);
        BowlHandle { channel, owner }
    }

    /// Makes the calling pup this handle's owner, as it arrives there.
    pub(crate) fn adopt(mut self) -> BowlHandle {
        let me = Some(std::thread::current().id());
        if self.owner != me {
            let mut state = self.channel.lock();
            state.release(self.owner);
            state.hold(me);
            self.owner = me;
            self.channel.changed.notify_all();
        }
        self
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

    /// Waits for a value until `deadline`, or forever without one; an interrupt
    /// wins over anything else. A pup that starts waiting wakes the others once to
    /// check again whether any writer is left.
    fn take(&self, deadline: Option<Instant>) -> Result<Packed, SniffFailure> {
        let me = std::thread::current().id();
        let mut state = self.channel.lock();
        let mut sniffing = false;
        let outcome = loop {
            if let Err(stop) = check_interrupt() {
                break Err(SniffFailure::Interrupted(stop));
            }
            if let Some(value) = state.queue.pop_front() {
                break Ok(value);
            }
            if state.closed {
                break Err(SniffFailure::Closed);
            }
            if !state.writers_left(me) {
                break Err(SniffFailure::NoWriters);
            }
            let slice = match next_wait(deadline) {
                Ok(Some(slice)) => slice,
                Ok(None) => break Err(SniffFailure::TimedOut),
                Err(stop) => break Err(SniffFailure::Interrupted(stop)),
            };
            if !sniffing {
                sniffing = true;
                state.sniffers.push(me);
                self.channel.changed.notify_all();
            }
            state = self
                .channel
                .changed
                .wait_timeout(state, slice)
                .unwrap_or_else(|poison| poison.into_inner())
                .0;
        };
        if let Some(at) = state.sniffers.iter().position(|id| *id == me) {
            state.sniffers.swap_remove(at);
        }
        outcome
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

/// Cloning is how a bowl is packed for another pup, so the copy starts in
/// transit.
impl Clone for BowlHandle {
    fn clone(&self) -> BowlHandle {
        self.channel.lock().hold(None);
        BowlHandle {
            channel: Arc::clone(&self.channel),
            owner: None,
        }
    }
}

impl Drop for BowlHandle {
    fn drop(&mut self) {
        self.channel.lock().release(self.owner);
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
/// to start is a catchable `IOError`. The pup stops on an interrupt its parent
/// has not taken.
pub fn spawn_pup<F>(job: F) -> DogeResult
where
    F: FnOnce() -> Result<Packed, PackedError> + Send + 'static,
{
    let (sender, result) = mpsc::sync_channel(1);
    let taken = interrupt::taken();
    std::thread::Builder::new()
        .stack_size(BIG_STACK_BYTES)
        .spawn(move || {
            interrupt::inherit(taken);
            let _ = sender.send(job());
        })
        .map(|_| Value::pup(result))
        .map_err(|err| DogeError::io_error(format!("cannot start a pup: {err}")))
}

/// The callee's captures and the globals its code can reach are snapshotted in
/// (see [`snapshot_globals`]); each argument is transferred in.
pub fn pack_zoom(
    entry: PupEntry,
    table: &ZoomTable,
    globals: &[Value],
    f: &Value,
    args: &Value,
) -> DogeResult {
    if !matches!(
        f,
        Value::Function(_) | Value::Class(_) | Value::BoundMethod(_)
    ) {
        return Err(needs("pack.zoom", "something callable to run", f));
    }
    if !matches!(args, Value::List(_)) {
        return Err(needs("pack.zoom", "a List of arguments", args));
    }
    let globals = snapshot_globals(table, globals, &[f, args])?;
    let globals = Packed::List(
        globals
            .into_iter()
            .map(|slot| slot.unwrap_or(Packed::None))
            .collect(),
    );
    let packed_f = pack_value(f, PackMode::Snapshot)?;
    let mut packed_args = Vec::new();
    if let Value::List(items) = args {
        for item in items.borrow().iter() {
            packed_args.push(pack_value(item, PackMode::Transfer)?);
        }
    }
    spawn_pup(move || entry(globals, packed_f, packed_args))
}

/// Re-raises the error the pup hit with its own file/line. A second fetch of the
/// same pup is a catchable error.
pub fn pack_fetch(pup: &Value) -> DogeResult {
    let pup = match pup {
        Value::Pup(pup) => pup,
        _ => return Err(needs("pack.fetch", "a Pup", pup)),
    };
    let result = match pup.state.replace(PupState::Fetched) {
        PupState::Running(result) => result,
        PupState::Fetched => {
            return Err(DogeError::value_error(
                "this pup was already fetched: a pup's result can only be taken once",
            ))
        }
    };
    match interrupt::receive(&result)? {
        Some(Ok(value)) => Ok(unpack_packed(value)),
        Some(Err(err)) => Err(err.into_error()),
        // Generated code and the interpreter are panic-free by construction, so a
        // pup that ends without a result unwound: a compiler bug, surfaced without
        // leaking Rust.
        None => Err(DogeError::io_error("a pup crashed unexpectedly")),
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
        _ => deadline_after(seconds_arg("pack.sniff", seconds)?),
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
        Err(SniffFailure::Interrupted(stop)) => Err(stop),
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
            pack_drop(&Value::bowl(handle.adopt()), &Value::str("treat")).ok();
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
            pack_drop(&Value::bowl(handle.adopt()), &Value::str("treat")).ok();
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
            let other = Value::bowl(handle.adopt());
            finish_pup(pack_sniff(&other, &Value::None))
        })
        .unwrap();
        assert_eq!(sniff_message(&bowl, Value::None), NO_WRITERS);
        assert_eq!(pack_fetch(&pup).unwrap_err().message, NO_WRITERS);
    }

    /// A pup holds the bowl twice (an argument and the globals snapshot), yet
    /// while it waits in `sniff` neither copy can drop.
    #[test]
    fn a_waiting_pup_holding_two_handles_counts_as_no_writer() {
        let bowl = pack_bowl().unwrap();
        let (first, second) = (handle_of(&bowl), handle_of(&bowl));
        let pup = spawn_pup(move || {
            let held = [Value::bowl(first.adopt()), Value::bowl(second.adopt())];
            finish_pup(pack_sniff(&held[0], &Value::None))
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

    const NO_PROGRAM: ZoomTable<'static> = ZoomTable {
        names: &[],
        functions: &[],
        classes: &[],
    };

    #[test]
    fn zoom_rejects_a_non_callable_and_non_list() {
        let zoom = |f: &Value, args: &Value| pack_zoom(stub_entry, &NO_PROGRAM, &[], f, args);
        assert_eq!(
            zoom(&Value::int(3), &Value::list(vec![])).unwrap_err().kind,
            ErrorKind::TypeError
        );
        let f = Value::function(0, "worker", vec![]);
        assert_eq!(
            zoom(&f, &Value::int(3)).unwrap_err().kind,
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
