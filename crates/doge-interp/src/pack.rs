//! Mirrors the compiled `pack.zoom` trampoline: the callee, its arguments, and a
//! snapshot of every file's globals are deep-copied to the pup's thread, and the
//! result (or error) is packed back. The pup rebuilds the session by replaying
//! its units, so no module initializer runs twice, in a script or the REPL.

use std::sync::Arc;

use doge_runtime::{
    finish_pup, pack_snapshot, pack_value, spawn_pup, unpack_packed, DogeError, DogeResult,
    PackMode, Packed, PackedError, PackedKey, Value,
};

use crate::{cell, Interp, Unit};

const NONE: &Value = &Value::None;

impl Interp {
    /// The argument count is already checked against the `MODULES` table.
    pub(crate) fn interp_zoom(&mut self, args: &[Value]) -> DogeResult<Value> {
        let callee = args.first().unwrap_or(NONE);
        let job = args.get(1).unwrap_or(NONE);
        if !matches!(
            callee,
            Value::Function(_) | Value::Class(_) | Value::BoundMethod(_)
        ) {
            return Err(DogeError::type_error(format!(
                "pack.zoom needs something callable to run, got {}",
                callee.describe()
            )));
        }
        let items = match job {
            Value::List(items) => items.borrow().clone(),
            _ => {
                return Err(DogeError::type_error(format!(
                    "pack.zoom needs a List of arguments, got {}",
                    job.describe()
                )))
            }
        };
        let packed_callee = pack_value(callee, PackMode::Snapshot)?;
        let mut packed_args = Vec::with_capacity(items.len());
        for item in &items {
            packed_args.push(pack_value(item, PackMode::Transfer)?);
        }
        let globals = self.snapshot_globals();
        let units = self.units.clone();

        spawn_pup(move || run_pup(units, globals, packed_callee, packed_args))
    }

    /// Each file that owns a top level, in file order: the same on both sides of a
    /// zoom, since the pup replays the same units.
    fn homes(&self) -> Vec<u32> {
        (0..self.next_fid())
            .filter(|&fid| self.home_of[fid as usize] == fid)
            .collect()
    }

    /// A binding that cannot be snapshotted (a live pup, say) arrives as `none`,
    /// exactly as the compiled snapshot does.
    fn snapshot_globals(&self) -> Packed {
        let homes = self.homes().into_iter().map(|fid| {
            let globals = self.globals(fid);
            let globals = globals.borrow();
            let pairs = globals
                .iter()
                .map(|(name, value)| (PackedKey::Str(name.clone()), pack_snapshot(&value.borrow())))
                .collect();
            Packed::Dict(pairs)
        });
        Packed::List(homes.collect())
    }

    fn restore_globals(&mut self, globals: Packed) {
        let Packed::List(homes) = globals else {
            return;
        };
        for (fid, packed) in self.homes().into_iter().zip(homes) {
            let Packed::Dict(pairs) = packed else {
                continue;
            };
            let scope = self.globals(fid);
            let mut scope = scope.borrow_mut();
            for (key, packed) in pairs {
                let PackedKey::Str(name) = key else {
                    continue;
                };
                let value = unpack_packed(packed);
                match scope.get(&name) {
                    Some(existing) => *existing.borrow_mut() = value,
                    None => {
                        scope.insert(name, cell(value));
                    }
                }
            }
        }
    }
}

fn run_pup(
    units: Vec<Arc<Unit>>,
    globals: Packed,
    callee: Packed,
    args: Vec<Packed>,
) -> Result<Packed, PackedError> {
    let mut interp = Interp::new();
    for unit in &units {
        interp.replay(unit);
    }
    interp.units = units;
    interp.restore_globals(globals);

    let callee = unpack_packed(callee);
    let args: Vec<Value> = args.into_iter().map(unpack_packed).collect();
    finish_pup(interp.call_value(callee, args, Vec::new()))
}
