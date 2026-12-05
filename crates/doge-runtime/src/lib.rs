//! The Doge runtime: the `Value` model, operators, builtins, objects, collection methods, the
//! standard library, concurrency, and the catchable errors every fallible operation returns.
//! Compiled Doge programs and the interpreter both run on it.
//!
//! This crate is an internal component of the `doge` CLI
//! ([`dogelang`](https://crates.io/crates/dogelang)), published so `cargo install dogelang` can
//! build it and the programs `doge` compiles can link it. It has no stable API: anything may
//! change in any release.

// Root rule 2, enforced: the guard `no_panic_lints` keeps this list complete.
#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::print_stderr,
        clippy::print_stdout,
        clippy::string_slice,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable,
        clippy::unwrap_used
    )
)]

mod args;
mod bind;
mod bug;
mod builtins;
mod codec;
mod color;
mod display;
mod entry;
mod error;
mod error_object;
mod format;
mod functions;
mod gather;
mod hooks;
pub use hooks::NoHooks;
mod interrupt;
mod methods;
pub mod natives;
mod objects;
mod ops;
mod ordered_map;
mod pack;
mod report;
mod sequences;
mod stdin;
mod stdlib;
mod stdout;
mod value;
mod zoom;

pub use bind::{Bound, CallArgs, Keyword, Signature};
pub use bug::{bug_report, report_panics_as_bugs};
pub use builtins::{
    bark, gib, interp, isa, len, range, to_bytes, to_char, to_decimal, to_float, to_int, to_set,
    to_str, type_of,
};
pub use color::{use_color, CLICOLOR_FORCE, NO_COLOR};
pub use display::{display, echo, Repr};
pub use entry::{on_big_stack, run_main, script_args};
pub use error::{
    assert_error, enter_call, exit_call, os_problem, site, AtSite, DogeError, DogeResult,
    ErrorDetail, ErrorKind, Frame, BIG_STACK_BYTES,
};
pub use error_object::{
    bonk_error, error_init, error_object, error_value, ErrorState, ERROR_ATTRIBUTES,
};
pub use format::{format_value, FormatSpec};
pub use functions::{
    bind_args, callee_function, cell_get, cell_set, function_arity_error, global_cell,
    global_cell_get, global_cell_set, global_get, global_ref, new_cell, not_set, spread_into,
    Dispatch, DispatchEngine, Engine, FunctionArm, Jump, Lineage, Method, MethodArm,
};
pub use gather::{GatherDict, GatherSet};
pub use interrupt::{
    catch_interrupts, check_interrupt, interrupt, interrupted, stopping, take_interrupt,
};
pub use methods::{builtin_method, has_builtin_method, BuiltinMethod, DEPRECATIONS, METHOD_TABLES};
pub use natives::{call_native, EngineFn, NativeFn};
pub use objects::{
    attr_get, attr_get_member, attr_get_or_bind, attr_set, attr_set_member, member_value,
    method_arity_error, no_such_method, object_class_id, ClassConsts,
};
#[cfg(test)]
pub(crate) use ops::values_equal;
pub use ops::{
    add, add_assign, bitand, bitnot, bitor, bitxor, div, eq, floordiv, ge, gt, in_, index_get,
    index_set, iter_value, le, lt, mul, ne, neg, not_, not_in, pow, rem, shl, shown_operands, shr,
    slice_get, sub, try_values_equal, unpack_value, Walk,
};
pub use ordered_map::{KeySet, OrderedMap};
pub use pack::{
    finish_pup, pack_value, unpack_globals, unpack_packed, BowlHandle, PackMode, Packed,
    PackedError, PackedKey, PupEntry,
};
pub use report::{
    early_exit_report, finish_run, finish_run_with_color, uncaught_report, warn_at, warning_waits,
    Deprecation, SourceMap, SourceTable, DEPRECATED_HEADLINE,
};
pub use sequences::{enumerate, max, min, sorted, sum, to_list, zip};
pub use stdin::{input_left, read_left_line, set_line_reader, LineReader};
pub use stdlib::chase::chase_run;
pub use stdlib::crypto::{
    crypto_hash_password, crypto_hmac_sha256, crypto_same, crypto_sha256, crypto_sha512,
    crypto_token, crypto_verify_password,
};
pub use stdlib::dson::{dson_emit, dson_parse};
pub use stdlib::env::{
    env_args, env_exit, env_get, env_slurp, env_whine, exiting, set_script_args, take_exit,
    trap_exit,
};
pub use stdlib::fetch::{
    fetch_append, fetch_basename, fetch_copy, fetch_delete, fetch_exists, fetch_ext, fetch_join,
    fetch_list, fetch_make_dir, fetch_read, fetch_read_bytes, fetch_remove_dir, fetch_rename,
    fetch_stat, fetch_write, fetch_write_bytes,
};
pub use stdlib::howl::{
    howl_accept, howl_close, howl_connect, howl_get, howl_listen, howl_peer, howl_port, howl_post,
    howl_recv, howl_recv_bytes, howl_recv_line, howl_request, howl_send, howl_send_bytes,
    howl_set_timeout,
};
pub use stdlib::hunt::{hunt_find, hunt_find_all, hunt_groups, hunt_replace, hunt_test};
pub use stdlib::json::{json_emit, json_parse};
pub use stdlib::nap::{nap_mono, nap_now, nap_offset, nap_parse, nap_rest, nap_stamp};
pub use stdlib::nerd::{
    nerd_abs, nerd_acos, nerd_asin, nerd_atan, nerd_atan2, nerd_ceil, nerd_cos, nerd_e, nerd_exp,
    nerd_floor, nerd_inf, nerd_isinf, nerd_isnan, nerd_log, nerd_max, nerd_min, nerd_nan, nerd_pi,
    nerd_pow, nerd_round, nerd_sin, nerd_sqrt, nerd_tan,
};
pub use stdlib::pack::{
    pack_bowl, pack_close, pack_drop, pack_fetch, pack_sniff, pack_zoom, spawn_pup,
};
pub use stdlib::roll::{roll_choice, roll_float, roll_int, roll_sample, roll_seed, roll_shuffle};
pub use stdlib::strings::{
    strings_beeg, strings_contains, strings_index, strings_join, strings_replace, strings_smoll,
    strings_split, strings_trim,
};
pub use stdout::{capture_stdout, flush_stdout, take_captured_stdout, BROKEN_PIPE_STATUS};
pub use value::{BoundMethodData, Cell, Decimal, FunctionData, Int, Key, Shared, Str, Value};
pub use zoom::{snapshot_globals, Reach, ZoomTable};

// Generated glue imports only `doge_runtime::*` when building capture cells.
pub use std::cell::RefCell;
pub use std::rc::Rc;
