//! The UTC calendar conversion is hand-written integer math; only the zone rules
//! come from `jiff`'s tz database.

use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use jiff::tz::TimeZone;
use jiff::Timestamp;

use crate::args::{number_arg, seconds_arg, str_arg};
use crate::display::brief;
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

const SECS_PER_DAY: i64 = 86_400;

/// The span [`nap_parse`] reads: 0000-01-01T00:00:00 to 9999-12-31T23:59:59.
const FIRST_STAMP: i64 = -62_167_219_200;
const LAST_STAMP: i64 = 253_402_300_799;

/// Wider than any UTC offset, so a zoned stamp outside the span by more than this
/// is out of range in every zone.
const MAX_OFFSET_SECS: i64 = 2 * SECS_PER_DAY;

/// Captured on first use and shared process-wide, so `nap.mono()` on every
/// thread measures from the same instant.
static MONO_ORIGIN: OnceLock<Instant> = OnceLock::new();

/// Never fails: a system clock set before the epoch reads back as a negative
/// number.
pub fn nap_now() -> DogeResult {
    let secs = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    };
    Ok(Value::Float(secs))
}

pub fn nap_mono() -> DogeResult {
    let origin = MONO_ORIGIN.get_or_init(Instant::now);
    Ok(Value::Float(origin.elapsed().as_secs_f64()))
}

/// A negative, non-finite, or absurdly large duration is a catchable
/// `ValueError`.
pub fn nap_rest(seconds: &Value) -> DogeResult {
    crate::interrupt::rest(seconds_arg("nap.rest", seconds)?)?;
    Ok(Value::None)
}

/// `secs` is floored to a whole second. Without `zone` the result is
/// `"YYYY-MM-DDTHH:MM:SSZ"`; with one it is local time plus its offset,
/// `"YYYY-MM-DDTHH:MM:SS+HH:MM"`. A year outside 0000 to 9999, which
/// [`nap_parse`] could not read back, an instant the time zone rules do not
/// cover, or an unknown zone is a catchable `ValueError`.
pub fn nap_stamp(secs: &Value, zone: &Value) -> DogeResult {
    let utc = number_arg("nap.stamp", secs)?.floor();
    let zone = match zone {
        Value::None => None,
        _ => Some(time_zone("stamp", zone)?),
    };
    let slack = if zone.is_some() { MAX_OFFSET_SECS } else { 0 };
    if !((FIRST_STAMP - slack) as f64..=(LAST_STAMP + slack) as f64).contains(&utc) {
        return Err(stamp_out_of_range(secs, zone.map(|(name, _)| name)));
    }
    let Some((name, tz)) = zone else {
        return Ok(Value::str(format!("{}Z", civil_time(utc as i64))));
    };
    let instant = zone_instant("stamp", utc, secs)?;
    let offset = tz.to_offset(instant).seconds();
    let local = instant.as_second() + i64::from(offset);
    if !(FIRST_STAMP..=LAST_STAMP).contains(&local) {
        return Err(stamp_out_of_range(secs, Some(name)));
    }
    Ok(Value::str(format!(
        "{}{}",
        civil_time(local),
        offset_suffix(offset)
    )))
}

fn stamp_out_of_range(secs: &Value, zone: Option<&str>) -> DogeError {
    let span = match zone {
        None => format!(
            "from {FIRST_STAMP} to {LAST_STAMP} (the years 0000 to 9999, which nap.parse reads back)"
        ),
        Some(name) => format!("whose local time in \"{name}\" falls in the years 0000 to 9999"),
    };
    DogeError::value_error(format!(
        "nap.stamp needs a timestamp {span}, got {}",
        brief(secs)
    ))
}

/// Fractional seconds round down, as in [`nap_stamp`].
pub fn nap_offset(secs: &Value, zone: &Value) -> DogeResult {
    let instant = zone_instant("offset", number_arg("nap.offset", secs)?.floor(), secs)?;
    let (_, tz) = time_zone("offset", zone)?;
    Ok(Value::int(tz.to_offset(instant).seconds()))
}

/// The instant at the whole second `utc`. One the time zone rules do not cover
/// is a `ValueError` naming their span.
fn zone_instant(fname: &str, utc: f64, secs: &Value) -> DogeResult<Timestamp> {
    let (first, last) = (Timestamp::MIN.as_second(), Timestamp::MAX.as_second());
    if !(first as f64..=last as f64).contains(&utc) {
        return Err(DogeError::value_error(format!(
            "nap.{fname} needs a timestamp from {first} to {last} ({}Z to {}Z, the span the time zone rules cover), got {}",
            civil_time(first),
            civil_time(last),
            brief(secs)
        )));
    }
    Ok(Timestamp::from_second(utc as i64)
        .expect("compiler bug: a second inside the zone rules' span is a Timestamp"))
}

/// The zone's name and rules. An unknown zone is a `ValueError`.
fn time_zone<'a>(fname: &str, zone: &'a Value) -> DogeResult<(&'a str, TimeZone)> {
    let name = str_arg(format_args!("nap.{fname}"), zone)?;
    let tz = jiff::tz::db().get(name).map_err(|_| {
        DogeError::value_error(format!(
            "nap.{fname}: unknown time zone \"{name}\", expected an IANA name like \"Europe/Amsterdam\" or \"UTC\""
        ))
    })?;
    Ok((name, tz))
}

fn civil_time(secs: i64) -> String {
    let days = secs.div_euclid(SECS_PER_DAY);
    let time_of_day = secs.rem_euclid(SECS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    let hour = time_of_day / 3600;
    let minute = (time_of_day % 3600) / 60;
    let second = time_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")
}

/// Widened to `"+HH:MM:SS"` for historical local-mean-time offsets that are not
/// a whole minute, so the local time always reads back to the exact instant.
fn offset_suffix(offset: i32) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let abs = offset.unsigned_abs();
    let (hours, minutes, seconds) = (abs / 3600, (abs % 3600) / 60, abs % 60);
    if seconds == 0 {
        format!("{sign}{hours:02}:{minutes:02}")
    } else {
        format!("{sign}{hours:02}:{minutes:02}:{seconds:02}")
    }
}

/// RFC 3339: the offset is required, and a fraction of a second is kept. Anything
/// malformed is a catchable `ValueError`.
pub fn nap_parse(text: &Value) -> DogeResult {
    let text = str_arg("nap.parse", text)?;
    let secs = parse_rfc3339(text).map_err(|unreadable| {
        let err = DogeError::value_error(format!(
            "cannot read \"{text}\" as a timestamp, {}",
            unreadable.problem
        ));
        match unreadable.fix {
            Some(fix) => err.with_hint(fix),
            None => err,
        }
    })?;
    Ok(Value::Float(secs))
}

/// `d` marks a digit, `T` either case of the date-time separator; every other
/// byte must match exactly.
const DATE_TIME_LAYOUT: &[u8] = b"dddd-dd-ddTdd:dd:dd";

/// The numeric offset after the sign: `HH:MM`, or `HH:MM:SS` as [`nap_stamp`]
/// writes a historical offset that is not a whole minute.
const OFFSET_LAYOUTS: [&[u8]; 2] = [b"dd:dd", b"dd:dd:dd"];

const LAYOUT_HINT: &str =
    "expected RFC 3339 like \"2024-05-01T12:00:00Z\" or \"2024-05-01T14:00:00.25+02:00\"";

fn fits(text: &[u8], layout: &[u8]) -> bool {
    text.len() == layout.len()
        && text.iter().zip(layout).all(|(&c, &want)| match want {
            b'd' => c.is_ascii_digit(),
            b'T' => c.eq_ignore_ascii_case(&b'T'),
            _ => c == want,
        })
}

/// The decimal number in `text[at..at + width]`, all digits by [`fits`].
fn number(text: &[u8], at: usize, width: usize) -> i64 {
    text[at..at + width]
        .iter()
        .fold(0i64, |n, &d| n * 10 + i64::from(d - b'0'))
}

/// Unix seconds for an RFC 3339 `date-time`. `T` and `Z` may be lower case, as
/// RFC 3339 §5.6 allows.
/// Why a timestamp does not read, and the fix when one applies.
struct Unreadable {
    problem: String,
    fix: Option<&'static str>,
}

impl From<String> for Unreadable {
    fn from(problem: String) -> Self {
        Unreadable { problem, fix: None }
    }
}

fn parse_rfc3339(text: &str) -> Result<f64, Unreadable> {
    let bytes = text.as_bytes();
    let layout_len = DATE_TIME_LAYOUT.len();
    if bytes.len() < layout_len || !fits(&bytes[..layout_len], DATE_TIME_LAYOUT) {
        return Err(LAYOUT_HINT.to_string().into());
    }
    let (year, month, day) = (
        number(bytes, 0, 4),
        number(bytes, 5, 2),
        number(bytes, 8, 2),
    );
    let (hour, minute, second) = (
        number(bytes, 11, 2),
        number(bytes, 14, 2),
        number(bytes, 17, 2),
    );
    if !(1..=12).contains(&month)
        || !(1..=days_in_month(year, month)).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err("that date or time does not exist".to_string().into());
    }

    let mut rest = &text[layout_len..];
    let mut fraction = 0.0;
    if let Some(after_point) = rest.strip_prefix('.') {
        let digits = after_point.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return Err(
                "the fraction after the seconds' \".\" needs at least one digit"
                    .to_string()
                    .into(),
            );
        }
        fraction = format!("0.{}", &after_point[..digits])
            .parse::<f64>()
            .map_err(|_| LAYOUT_HINT.to_string())?;
        rest = &after_point[digits..];
    }
    let offset = utc_offset(rest)?;

    let days = days_from_civil(year, month, day);
    let local = days * SECS_PER_DAY + hour * 3600 + minute * 60 + second;
    Ok((local - offset) as f64 + fraction)
}

/// Seconds east of UTC for the time-offset that must end the text.
fn utc_offset(rest: &str) -> Result<i64, Unreadable> {
    let bytes = rest.as_bytes();
    let sign = match bytes.first() {
        Some(b'Z' | b'z') if bytes.len() == 1 => return Ok(0),
        Some(b'+') => 1,
        Some(b'-') => -1,
        None => {
            return Err(
                "it needs a time zone at the end: Z for UTC, or an offset like +02:00"
                    .to_string()
                    .into(),
            )
        }
        Some(_) => return Err(LAYOUT_HINT.to_string().into()),
    };
    let numeric = &bytes[1..];
    if !OFFSET_LAYOUTS.iter().any(|layout| fits(numeric, layout)) {
        return Err(Unreadable {
            problem: format!("the offset \"{rest}\" is not one RFC 3339 knows"),
            fix: Some("write it as +HH:MM, like +02:00"),
        });
    }
    let (hours, minutes) = (number(numeric, 0, 2), number(numeric, 3, 2));
    let seconds = if numeric.len() > 5 {
        number(numeric, 6, 2)
    } else {
        0
    };
    if hours > 23 || minutes > 59 || seconds > 59 {
        return Err(format!("the offset \"{rest}\" does not exist").into());
    }
    Ok(sign * (hours * 3600 + minutes * 60 + seconds))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since the Unix epoch (1970-01-01) for a proleptic-Gregorian civil date.
/// Howard Hinnant's public-domain `days_from_civil`; exact integer math, valid far
/// beyond any range a script will use.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date `(year, month, day)` for a count of days since the Unix epoch.
/// The inverse of [`days_from_civil`] (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use bigdecimal::ToPrimitive;

    fn stamp(secs: i64) -> String {
        match nap_stamp(&Value::int(secs), &Value::None).unwrap() {
            Value::Str(s) => s.to_string(),
            other => panic!("expected a Str, got {other:?}"),
        }
    }

    fn parse(text: &str) -> f64 {
        match nap_parse(&Value::str(text)).unwrap() {
            Value::Float(f) => f,
            other => panic!("expected a Float, got {other:?}"),
        }
    }

    fn zoned(secs: i64, zone: &str) -> String {
        match nap_stamp(&Value::int(secs), &Value::str(zone)).unwrap() {
            Value::Str(s) => s.to_string(),
            other => panic!("expected a Str, got {other:?}"),
        }
    }

    fn offset(secs: i64, zone: &str) -> i64 {
        match nap_offset(&Value::int(secs), &Value::str(zone)).unwrap() {
            Value::Int(n) => n.to_i64().unwrap(),
            other => panic!("expected an Int, got {other:?}"),
        }
    }

    const JAN_15_2026_NOON_UTC: i64 = 1_768_478_400;
    const JUL_15_2026_NOON_UTC: i64 = 1_784_116_800;
    const EU_SPRING_FORWARD_2026: i64 = 1_774_746_000;
    const EU_FALL_BACK_2026: i64 = 1_792_890_000;

    #[test]
    fn amsterdam_winter_and_summer() {
        assert_eq!(
            zoned(JAN_15_2026_NOON_UTC, "Europe/Amsterdam"),
            "2026-01-15T13:00:00+01:00"
        );
        assert_eq!(offset(JAN_15_2026_NOON_UTC, "Europe/Amsterdam"), 3600);
        assert_eq!(
            zoned(JUL_15_2026_NOON_UTC, "Europe/Amsterdam"),
            "2026-07-15T14:00:00+02:00"
        );
        assert_eq!(offset(JUL_15_2026_NOON_UTC, "Europe/Amsterdam"), 7200);
    }

    #[test]
    fn amsterdam_dst_transition_instants() {
        let before = EU_SPRING_FORWARD_2026 - 1;
        assert_eq!(
            zoned(before, "Europe/Amsterdam"),
            "2026-03-29T01:59:59+01:00"
        );
        assert_eq!(offset(before, "Europe/Amsterdam"), 3600);
        assert_eq!(
            zoned(EU_SPRING_FORWARD_2026, "Europe/Amsterdam"),
            "2026-03-29T03:00:00+02:00"
        );
        assert_eq!(offset(EU_SPRING_FORWARD_2026, "Europe/Amsterdam"), 7200);

        let before = EU_FALL_BACK_2026 - 1;
        assert_eq!(
            zoned(before, "Europe/Amsterdam"),
            "2026-10-25T02:59:59+02:00"
        );
        assert_eq!(offset(before, "Europe/Amsterdam"), 7200);
        assert_eq!(
            zoned(EU_FALL_BACK_2026, "Europe/Amsterdam"),
            "2026-10-25T02:00:00+01:00"
        );
        assert_eq!(offset(EU_FALL_BACK_2026, "Europe/Amsterdam"), 3600);
    }

    #[test]
    fn negative_offset_zone() {
        assert_eq!(
            zoned(JAN_15_2026_NOON_UTC, "America/New_York"),
            "2026-01-15T07:00:00-05:00"
        );
        assert_eq!(offset(JAN_15_2026_NOON_UTC, "America/New_York"), -18_000);
        assert_eq!(
            zoned(JUL_15_2026_NOON_UTC, "America/New_York"),
            "2026-07-15T08:00:00-04:00"
        );
        assert_eq!(offset(JUL_15_2026_NOON_UTC, "America/New_York"), -14_400);
    }

    #[test]
    fn half_hour_zone() {
        assert_eq!(
            zoned(JAN_15_2026_NOON_UTC, "Asia/Kolkata"),
            "2026-01-15T17:30:00+05:30"
        );
        assert_eq!(offset(JAN_15_2026_NOON_UTC, "Asia/Kolkata"), 19_800);
    }

    #[test]
    fn utc_zone_uses_a_numeric_offset() {
        assert_eq!(
            zoned(JAN_15_2026_NOON_UTC, "UTC"),
            "2026-01-15T12:00:00+00:00"
        );
        assert_eq!(offset(JAN_15_2026_NOON_UTC, "UTC"), 0);
    }

    #[test]
    fn zoned_stamp_floors_fractional_seconds() {
        let secs = Value::Float(JAN_15_2026_NOON_UTC as f64 - 0.5);
        match nap_stamp(&secs, &Value::str("Europe/Amsterdam")).unwrap() {
            Value::Str(s) => assert_eq!(&*s, "2026-01-15T12:59:59+01:00"),
            other => panic!("expected a Str, got {other:?}"),
        }
    }

    #[test]
    fn offset_suffix_shows_seconds_only_when_present() {
        assert_eq!(offset_suffix(0), "+00:00");
        assert_eq!(offset_suffix(-12_600), "-03:30");
        assert_eq!(offset_suffix(1172), "+00:19:32");
        assert_eq!(offset_suffix(-1172), "-00:19:32");
    }

    #[test]
    fn bundled_tzdb_resolves_zones_without_an_os_copy() {
        let bundled = jiff::tz::TimeZoneDatabase::bundled();
        let tz = bundled.get("Europe/Amsterdam").unwrap();
        let summer = Timestamp::from_second(JUL_15_2026_NOON_UTC).unwrap();
        assert_eq!(tz.to_offset(summer).seconds(), 7200);
    }

    #[test]
    fn unknown_zone_is_value_error_naming_it() {
        for f in [nap_stamp, nap_offset] {
            let err = f(&Value::int(0), &Value::str("Europe/Amsterdm")).unwrap_err();
            assert_eq!(err.kind, ErrorKind::ValueError);
            assert!(
                err.message.contains("\"Europe/Amsterdm\""),
                "{}",
                err.message
            );
        }
        for bad in ["", "../../../etc/passwd", "/etc/localtime"] {
            assert_eq!(
                nap_offset(&Value::int(0), &Value::str(bad))
                    .unwrap_err()
                    .kind,
                ErrorKind::ValueError,
                "{bad:?} should be a ValueError"
            );
        }
    }

    #[test]
    fn a_zoned_timestamp_past_the_zone_rules_names_their_span() {
        let span = "from -377705023201 to 253402207200 (-9999-01-02T01:59:59Z to 9999-12-30T22:00:00Z, the span the time zone rules cover)";
        let zone = Value::str("UTC");
        for (name, f) in [
            ("stamp", nap_stamp as fn(&Value, &Value) -> DogeResult),
            ("offset", nap_offset),
        ] {
            for (secs, shown) in [
                (Value::int(253_402_207_201i64), "253402207201".to_string()),
                (
                    Value::Float(253_402_300_799.5),
                    "253402300799.5".to_string(),
                ),
                (
                    Value::int(num_bigint::BigInt::from(10).pow(300)),
                    "1000000000…0000000000 (301 digits)".to_string(),
                ),
            ] {
                if name == "stamp" && matches!(secs, Value::Int(ref n) if n.bits() > 64) {
                    continue;
                }
                let err = f(&secs, &zone).unwrap_err();
                assert_eq!(err.kind, ErrorKind::ValueError);
                assert_eq!(
                    err.message,
                    format!("nap.{name} needs a timestamp {span}, got {shown}")
                );
            }
        }
        assert_eq!(
            zoned(253_402_207_200, "Pacific/Kiritimati"),
            "9999-12-31T12:00:00+14:00"
        );
        assert!(matches!(
            nap_offset(&Value::int(-377_705_023_201i64), &zone).unwrap(),
            Value::Int(n) if n == 0.into()
        ));
        let err = nap_offset(&Value::int(-377_705_023_202i64), &zone).unwrap_err();
        assert_eq!(
            err.message,
            format!("nap.offset needs a timestamp {span}, got -377705023202")
        );
    }

    #[test]
    fn zoned_bad_arg_types_and_ranges() {
        let zone = Value::str("UTC");
        for f in [nap_stamp, nap_offset] {
            assert_eq!(
                f(&Value::int(0), &Value::int(1)).unwrap_err().kind,
                ErrorKind::TypeError
            );
            assert_eq!(
                f(&Value::str("soon"), &zone).unwrap_err().kind,
                ErrorKind::TypeError
            );
            assert_eq!(
                f(&Value::Float(f64::NAN), &zone).unwrap_err().kind,
                ErrorKind::ValueError
            );
            assert_eq!(
                f(&Value::int(i64::MAX / 2), &zone).unwrap_err().kind,
                ErrorKind::ValueError
            );
        }
        assert_eq!(
            nap_offset(&Value::int(0), &Value::None).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn stamp_formats_known_timestamps() {
        assert_eq!(stamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(stamp(946_684_800), "2000-01-01T00:00:00Z");
        assert_eq!(stamp(1_609_459_199), "2020-12-31T23:59:59Z");
    }

    #[test]
    fn stamp_handles_pre_epoch_dates() {
        assert_eq!(stamp(-1), "1969-12-31T23:59:59Z");
        assert_eq!(stamp(-SECS_PER_DAY), "1969-12-31T00:00:00Z");
    }

    #[test]
    fn parse_is_the_inverse_of_stamp() {
        for secs in [0, 946_684_800, 1_609_459_199, -1, -SECS_PER_DAY] {
            assert_eq!(parse(&stamp(secs)), secs as f64);
        }
    }

    #[test]
    fn parse_says_whether_the_layout_the_date_or_the_zone_is_wrong() {
        let message = |text: &str| nap_parse(&Value::str(text)).unwrap_err().message;
        assert_eq!(
            message("2024-1-5T1:2:3Z"),
            "cannot read \"2024-1-5T1:2:3Z\" as a timestamp, expected RFC 3339 like \"2024-05-01T12:00:00Z\" or \"2024-05-01T14:00:00.25+02:00\""
        );
        assert_eq!(
            message("2023-02-29T00:00:00Z"),
            "cannot read \"2023-02-29T00:00:00Z\" as a timestamp, that date or time does not exist"
        );
        assert_eq!(
            message("2000-01-01T00:00:00"),
            "cannot read \"2000-01-01T00:00:00\" as a timestamp, it needs a time zone at the end: Z for UTC, or an offset like +02:00"
        );
        assert_eq!(
            message("2000-01-01T00:00:00+0200"),
            "cannot read \"2000-01-01T00:00:00+0200\" as a timestamp, the offset \"+0200\" is not one RFC 3339 knows"
        );
        assert_eq!(
            nap_parse(&Value::str("2000-01-01T00:00:00+0200"))
                .unwrap_err()
                .hint(),
            Some("write it as +HH:MM, like +02:00")
        );
        assert_eq!(
            message("2000-01-01T00:00:00+24:00"),
            "cannot read \"2000-01-01T00:00:00+24:00\" as a timestamp, the offset \"+24:00\" does not exist"
        );
    }

    #[test]
    fn parse_knows_every_month_length_and_leap_year() {
        assert_eq!(
            stamp(parse("2024-02-29T00:00:00Z") as i64),
            "2024-02-29T00:00:00Z"
        );
        assert_eq!(
            stamp(parse("2000-02-29T00:00:00Z") as i64),
            "2000-02-29T00:00:00Z"
        );
        assert_eq!(
            stamp(parse("2024-04-30T23:59:59Z") as i64),
            "2024-04-30T23:59:59Z"
        );
        assert_eq!(
            stamp(parse("2024-12-31T00:00:00Z") as i64),
            "2024-12-31T00:00:00Z"
        );
        assert_eq!(parse("0000-01-01T00:00:00Z"), -62_167_219_200.0);
        assert_eq!(
            stamp(parse("9999-12-31T23:59:59Z") as i64),
            "9999-12-31T23:59:59Z"
        );
    }

    #[test]
    fn parse_reads_offsets_fractions_and_lower_case_separators() {
        assert_eq!(parse("2000-01-01T02:00:00+02:00"), 946_684_800.0);
        assert_eq!(parse("1999-12-31T19:00:00-05:00"), 946_684_800.0);
        assert_eq!(parse("2000-01-01T00:00:00-00:00"), 946_684_800.0);
        assert_eq!(parse("2000-01-01t00:00:00z"), 946_684_800.0);
        assert_eq!(parse("2000-01-01T00:00:00.5Z"), 946_684_800.5);
        assert_eq!(parse("2000-01-01T01:00:00.125+01:00"), 946_684_800.125);
        assert_eq!(parse("1970-01-01T00:00:00.000000001Z"), 1e-9);
        assert_eq!(parse("1970-01-01T00:19:32+00:19:32"), 0.0);
    }

    #[test]
    fn parse_reads_back_every_zoned_stamp() {
        for (secs, zone) in [
            (1_784_116_800, "Europe/Amsterdam"),
            (1_768_478_400, "America/New_York"),
            (1_700_000_000, "Asia/Kolkata"),
            (-2_000_000_000, "Europe/Amsterdam"),
            (0, "UTC"),
        ] {
            assert_eq!(parse(&zoned(secs, zone)), secs as f64, "{zone}");
        }
    }

    #[test]
    fn parse_rejects_malformed_input() {
        for bad in [
            "not a date",
            "2000-13-01T00:00:00Z",
            "2000-01-32T00:00:00Z",
            "2000-01-01T24:00:00Z",
            "2000-01-01 00:00:00Z",
            "2000/01/01T00:00:00Z",
            "2000-01-01T00:00:00",
            "2000-01-01T00:00:00.Z",
            "2000-01-01T00:00:00.5",
            "2000-01-01T00:00:00,5Z",
            "2000-01-01T00:00:00+2:00",
            "2000-01-01T00:00:00+02",
            "2000-01-01T00:00:00+02:60",
            "2000-01-01T00:00:00+02:00Z",
            "2000-01-01T00:00:00 +02:00",
            "",
            "2024-1-5T1:2:3",
            "2024-01-05T01:02:3Z",
            "02024-01-05T01:02:03Z",
            "824-01-05T01:02:03Z",
            "2024-001-05T01:02:03Z",
            "2024-01-05T001:02:03Z",
            "2024-02-30T00:00:00Z",
            "2024-02-31T00:00:00Z",
            "2023-02-29T00:00:00Z",
            "1900-02-29T00:00:00Z",
            "2024-04-31T00:00:00Z",
            "2024-00-10T00:00:00Z",
            "2024-01-00T00:00:00Z",
            "2024-01-01T00:60:00Z",
            "2024-01-01T00:00:60Z",
            "-001-01-01T00:00:00Z",
            "2024-01-01T00:00:00ZZ",
            "２０２４-01-01T00:00:00Z",
        ] {
            assert_eq!(
                nap_parse(&Value::str(bad)).unwrap_err().kind,
                ErrorKind::ValueError,
                "{bad:?} should be a ValueError"
            );
        }
    }

    #[test]
    fn rest_rejects_bad_durations() {
        assert_eq!(
            nap_rest(&Value::int(-1)).unwrap_err().kind,
            ErrorKind::ValueError
        );
        assert_eq!(
            nap_rest(&Value::Float(f64::NAN)).unwrap_err().kind,
            ErrorKind::ValueError
        );
        assert_eq!(
            nap_rest(&Value::Float(f64::INFINITY)).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn rest_zero_returns_none() {
        assert!(matches!(nap_rest(&Value::int(0)).unwrap(), Value::None));
    }

    #[test]
    fn mono_never_goes_backwards() {
        let a = match nap_mono().unwrap() {
            Value::Float(f) => f,
            other => panic!("expected a Float, got {other:?}"),
        };
        let b = match nap_mono().unwrap() {
            Value::Float(f) => f,
            other => panic!("expected a Float, got {other:?}"),
        };
        assert!(b >= a);
    }

    #[test]
    fn now_is_after_the_epoch() {
        match nap_now().unwrap() {
            Value::Float(f) => assert!(f > 0.0),
            other => panic!("expected a Float, got {other:?}"),
        }
    }

    #[test]
    fn every_stamp_parses_back_so_years_stay_within_0000_to_9999() {
        for secs in [-62_167_219_200, 253_402_300_799] {
            assert_eq!(parse(&stamp(secs)), secs as f64);
        }
        assert_eq!(stamp(-62_167_219_200), "0000-01-01T00:00:00Z");
        assert_eq!(stamp(253_402_300_799), "9999-12-31T23:59:59Z");
        let err = nap_stamp(&Value::int(253_402_300_800i64), &Value::None).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(
            err.message,
            "nap.stamp needs a timestamp from -62167219200 to 253402300799 (the years 0000 to 9999, which nap.parse reads back), got 253402300800"
        );
        for bad in [
            Value::int(-62_167_219_201i64),
            Value::Float(-62_167_219_200.5),
            Value::int(i64::MAX / 2),
            Value::Float(1e300),
            Value::Float(f64::NAN),
        ] {
            assert_eq!(
                nap_stamp(&bad, &Value::None).unwrap_err().kind,
                ErrorKind::ValueError,
                "{bad}"
            );
        }
    }

    #[test]
    fn a_zoned_stamp_keeps_its_local_year_within_0000_to_9999() {
        assert!(zoned(-62_167_219_200, "Asia/Tokyo").starts_with("0000-01-01T09:"));
        let err = nap_stamp(
            &Value::int(-62_167_219_200i64),
            &Value::str("America/New_York"),
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(
            err.message,
            "nap.stamp needs a timestamp whose local time in \"America/New_York\" falls in the years 0000 to 9999, got -62167219200"
        );
        assert_eq!(zoned(253_402_207_200, "UTC"), "9999-12-30T22:00:00+00:00");
        assert_eq!(
            nap_stamp(&Value::int(253_402_300_799i64), &Value::str("UTC"))
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn a_huge_timestamp_in_a_message_is_abbreviated() {
        let huge = Value::int(num_bigint::BigInt::from(10).pow(300));
        assert_eq!(
            nap_stamp(&huge, &Value::None).unwrap_err().message,
            "nap.stamp needs a timestamp from -62167219200 to 253402300799 (the years 0000 to 9999, which nap.parse reads back), got 1000000000…0000000000 (301 digits)"
        );
    }

    #[test]
    fn stamp_out_of_range_is_value_error() {
        assert_eq!(
            nap_stamp(&Value::Float(f64::INFINITY), &Value::None)
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn bad_arg_types_are_type_errors() {
        assert_eq!(
            nap_rest(&Value::str("soon")).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            nap_stamp(&Value::str("soon"), &Value::None)
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            nap_parse(&Value::int(0)).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }
}
