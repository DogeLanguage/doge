//! `dson` — parse and emit DSON, Doge Serialized Object Notation
//! (<https://dogeon.xyz/>): JSON's shape wearing doge-speak. Objects are
//! `such … wow` with `is` between key and value, arrays are `so … many`, the
//! literals are `yes`/`no`/`empty`, and every number is written in octal. The
//! value mapping and catchable-error contract match the [`json`](super::json)
//! codec — object → Dict, array → List, the rest → Str/Int/Float/Bool/none — so
//! the two are interchangeable but for their surface syntax.

use std::fmt::Write;

use num_bigint::BigInt;

use crate::args::str_arg;
use crate::error::{DogeError, DogeResult};
use crate::stdlib::serialize::{escape_str, too_deep, unsupported, MAX_DEPTH};
use crate::value::Value;

mod parse;

use parse::document;

/// The longest exact base-8 fraction a finite `f64` can have: a subnormal's
/// fraction is a dyadic rational with up to 1074 bits, and each octal digit
/// carries three bits, so the expansion terminates within `ceil(1074 / 3)`
/// digits. Used only as a safety bound — a correct expansion always stops sooner.
const OCTAL_FRACTION_LIMIT: usize = 358;

/// `dson.parse(text)` — the value a DSON document denotes. Leading and trailing
/// whitespace is ignored; anything after the top-level value is an error.
pub fn dson_parse(text: &Value) -> DogeResult {
    document(str_arg("dson.parse", text)?)
}

/// `dson.emit(value)` — a DSON document for `value`. Dict/List/Str/Int/Float/Bool/
/// none serialize; any other type, or a non-finite Float, is a catchable error.
pub fn dson_emit(value: &Value) -> DogeResult {
    let mut out = String::new();
    emit(value, &mut out, 0)?;
    Ok(Value::str(out))
}

fn dson_unicode(out: &mut String, cp: u32) {
    let _ = write!(out, "\\u{cp:06o}");
}

fn emit(value: &Value, out: &mut String, depth: usize) -> Result<(), DogeError> {
    if depth >= MAX_DEPTH {
        return Err(too_deep("dson", "emit"));
    }
    match value {
        Value::None => out.push_str("empty"),
        Value::Bool(b) => out.push_str(if *b { "yes" } else { "no" }),
        Value::Int(n) => emit_int(n, out),
        Value::Float(x) => emit_float(*x, out)?,
        // DSON numbers are octal; an exact base-10 Decimal has no faithful octal
        // form, so it joins objects/functions as an unserializable value (below).
        Value::Str(s) => escape_str(s, out, dson_unicode),
        Value::List(items) => {
            let items = items.borrow();
            if items.is_empty() {
                out.push_str("so many");
            } else {
                out.push_str("so ");
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(" and ");
                    }
                    emit(item, out, depth + 1)?;
                }
                out.push_str(" many");
            }
        }
        Value::Dict(entries) => {
            let entries = entries.borrow();
            if entries.is_empty() {
                out.push_str("such wow");
            } else {
                out.push_str("such ");
                for (i, (key, val)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    escape_str(key, out, dson_unicode);
                    out.push_str(" is ");
                    emit(val, out, depth + 1)?;
                }
                out.push_str(" wow");
            }
        }
        other => return Err(unsupported("dson", other)),
    }
    Ok(())
}

/// An Int as signed octal. `to_str_radix` already carries a leading `-` for a
/// negative value, and it handles arbitrary precision.
fn emit_int(n: &BigInt, out: &mut String) {
    out.push_str(&n.to_str_radix(8));
}

/// A finite Float as its exact octal expansion, always with a fractional part
/// (`0.4` for 0.5) so it re-parses as a Float rather than an Int. NaN/±infinity
/// have no DSON form and are a catchable error.
fn emit_float(x: f64, out: &mut String) -> Result<(), DogeError> {
    if !x.is_finite() {
        return Err(DogeError::value_error(
            "dson.emit cannot serialize a Float that is not finite",
        ));
    }
    if x.is_sign_negative() && x != 0.0 {
        out.push('-');
    }
    let mut v = x.abs();
    let int_part = v.trunc();
    v -= int_part;

    // Integer part in octal, most-significant digit first.
    if int_part < 1.0 {
        out.push('0');
    } else {
        let mut digits = Vec::new();
        let mut ip = int_part;
        while ip >= 1.0 {
            digits.push(octal_digit((ip % 8.0) as u32));
            ip = (ip / 8.0).floor();
        }
        out.extend(digits.iter().rev());
    }

    // Fractional part: multiply by 8 and take the whole part each step. Every
    // finite f64 fraction is a dyadic rational and 8 = 2^3, so this terminates.
    out.push('.');
    if v == 0.0 {
        out.push('0');
        return Ok(());
    }
    let mut produced = 0;
    while v != 0.0 && produced < OCTAL_FRACTION_LIMIT {
        v *= 8.0;
        let digit = v.floor();
        out.push(octal_digit(digit as u32));
        v -= digit;
        produced += 1;
    }
    Ok(())
}

fn octal_digit(d: u32) -> char {
    char::from_digit(d, 8).unwrap_or('0')
}

#[cfg(test)]
mod tests;
