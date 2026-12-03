//! Every OS failure is a catchable `IOError`, and so is reading non-text bytes
//! through a Str operation.

use std::fs;
use std::io::Write;
use std::time::UNIX_EPOCH;

use crate::args::{bytes_arg, str_arg};
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

pub fn fetch_read(path: &Value) -> DogeResult {
    let path = str_arg("fetch.read", path)?;
    match fs::read_to_string(path) {
        Ok(text) => Ok(Value::str(text)),
        Err(err) => Err(DogeError::io_error(format!("cannot read {path}: {err}"))),
    }
}

pub fn fetch_write(path: &Value, text: &Value) -> DogeResult {
    let path = str_arg("fetch.write", path)?;
    let text = str_arg("fetch.write", text)?;
    match fs::write(path, text) {
        Ok(()) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!("cannot write {path}: {err}"))),
    }
}

pub fn fetch_append(path: &Value, text: &Value) -> DogeResult {
    let path = str_arg("fetch.append", path)?;
    let text = str_arg("fetch.append", text)?;
    let result = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()));
    match result {
        Ok(()) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot append to {path}: {err}"
        ))),
    }
}

pub fn fetch_read_bytes(path: &Value) -> DogeResult {
    let path = str_arg("fetch.read_bytes", path)?;
    match fs::read(path) {
        Ok(bytes) => Ok(Value::bytes(bytes)),
        Err(err) => Err(DogeError::io_error(format!("cannot read {path}: {err}"))),
    }
}

pub fn fetch_write_bytes(path: &Value, data: &Value) -> DogeResult {
    let path = str_arg("fetch.write_bytes", path)?;
    let data = bytes_arg("fetch.write_bytes", data)?;
    match fs::write(path, data) {
        Ok(()) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!("cannot write {path}: {err}"))),
    }
}

pub fn fetch_exists(path: &Value) -> DogeResult {
    let path = str_arg("fetch.exists", path)?;
    Ok(Value::Bool(fs::metadata(path).is_ok()))
}

pub fn fetch_delete(path: &Value) -> DogeResult {
    let path = str_arg("fetch.delete", path)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!("cannot delete {path}: {err}"))),
    }
}

/// Sorted, so the order is stable across runs.
pub fn fetch_list(path: &Value) -> DogeResult {
    let path = str_arg("fetch.list", path)?;
    let entries = fs::read_dir(path)
        .map_err(|err| DogeError::io_error(format!("cannot list {path}: {err}")))?;
    let mut names = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|err| DogeError::io_error(format!("cannot list {path}: {err}")))?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(Value::list(names.into_iter().map(Value::str).collect()))
}

/// Creates missing parents too; an existing directory is not an error.
pub fn fetch_make_dir(path: &Value) -> DogeResult {
    let path = str_arg("fetch.make_dir", path)?;
    match fs::create_dir_all(path) {
        Ok(()) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot make directory {path}: {err}"
        ))),
    }
}

/// Recursive.
pub fn fetch_remove_dir(path: &Value) -> DogeResult {
    let path = str_arg("fetch.remove_dir", path)?;
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot remove directory {path}: {err}"
        ))),
    }
}

/// Replaces `to` if it already exists.
pub fn fetch_rename(from: &Value, to: &Value) -> DogeResult {
    let from = str_arg("fetch.rename", from)?;
    let to = str_arg("fetch.rename", to)?;
    match fs::rename(from, to) {
        Ok(()) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot rename {from} to {to}: {err}"
        ))),
    }
}

pub fn fetch_copy(from: &Value, to: &Value) -> DogeResult {
    let from = str_arg("fetch.copy", from)?;
    let to = str_arg("fetch.copy", to)?;
    match fs::copy(from, to) {
        Ok(_) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot copy {from} to {to}: {err}"
        ))),
    }
}

/// `modified` is Float unix seconds, negative for a pre-epoch time. A platform
/// that cannot report the modified time is an `IOError`.
pub fn fetch_stat(path: &Value) -> DogeResult {
    let path = str_arg("fetch.stat", path)?;
    let meta = fs::metadata(path)
        .map_err(|err| DogeError::io_error(format!("cannot stat {path}: {err}")))?;
    let modified = meta
        .modified()
        .map_err(|err| DogeError::io_error(format!("cannot stat {path}: {err}")))?;
    let modified = match modified.duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    };
    Value::dict_from_pairs(vec![
        (Value::str("size"), Value::int(meta.len())),
        (Value::str("modified"), Value::Float(modified)),
        (Value::str("is_dir"), Value::Bool(meta.is_dir())),
    ])
}

/// Always `/`, on every platform. An absolute `b` replaces `a` entirely.
pub fn fetch_join(a: &Value, b: &Value) -> DogeResult {
    let a = str_arg("fetch.join", a)?;
    let b = str_arg("fetch.join", b)?;
    let joined = if a.is_empty() || b.starts_with('/') {
        b.to_string()
    } else if a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    };
    Ok(Value::str(joined))
}

/// `""` when the path ends in `/`.
pub fn fetch_basename(path: &Value) -> DogeResult {
    let path = str_arg("fetch.basename", path)?;
    let name = path.rsplit('/').next().unwrap_or_default();
    Ok(Value::str(name))
}

/// Includes the dot (`".txt"`). A leading dot on the component itself
/// (`".gitignore"`) is not an extension.
pub fn fetch_ext(path: &Value) -> DogeResult {
    let path = str_arg("fetch.ext", path)?;
    let name = path.rsplit('/').next().unwrap_or_default();
    let ext = name
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map(|(_, e)| format!(".{e}"))
        .unwrap_or_default();
    Ok(Value::str(ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use std::path::PathBuf;

    /// Salted with the process id and `tag` so parallel tests never collide.
    fn scratch(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("doge_fetch_{}_{tag}", std::process::id()))
    }

    #[test]
    fn write_append_read_round_trip() {
        let path = scratch("round_trip");
        let p = Value::str(path.to_string_lossy());
        fetch_write(&p, &Value::str("much ")).unwrap();
        fetch_append(&p, &Value::str("wow")).unwrap();
        assert!(matches!(fetch_read(&p).unwrap(), Value::Str(s) if &*s == "much wow"));
        assert!(matches!(fetch_exists(&p).unwrap(), Value::Bool(true)));
        fetch_delete(&p).unwrap();
        assert!(matches!(fetch_exists(&p).unwrap(), Value::Bool(false)));
    }

    #[test]
    fn write_bytes_read_bytes_round_trip() {
        let path = scratch("bytes_round_trip");
        let p = Value::str(path.to_string_lossy());
        let data = Value::bytes([0x00, 0xff, 0x68, 0x69]);
        fetch_write_bytes(&p, &data).unwrap();
        assert!(matches!(
            fetch_read_bytes(&p).unwrap(),
            Value::Bytes(b) if b[..] == [0x00, 0xff, 0x68, 0x69]
        ));
        fetch_delete(&p).unwrap();
    }

    #[test]
    fn write_bytes_rejects_a_non_bytes_payload() {
        let path = scratch("bytes_bad_payload");
        let p = Value::str(path.to_string_lossy());
        assert_eq!(
            fetch_write_bytes(&p, &Value::str("not bytes"))
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn reading_a_missing_file_is_a_catchable_io_error() {
        let path = scratch("missing");
        let err = fetch_read(&Value::str(path.to_string_lossy())).unwrap_err();
        assert_eq!(err.kind, ErrorKind::IOError);
    }

    #[test]
    fn non_str_path_is_a_type_error() {
        assert_eq!(
            fetch_read(&Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    fn scratch_dir(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("doge_fetch_dir_{}_{tag}", std::process::id()))
    }

    fn str_of(v: Value) -> String {
        match v {
            Value::Str(s) => s.to_string(),
            other => panic!("expected a Str, got {other:?}"),
        }
    }

    #[test]
    fn make_dir_list_stat_remove_round_trip() {
        let dir = scratch_dir("tree");
        let nested = dir.join("sub");
        let d = Value::str(nested.to_string_lossy());
        fetch_make_dir(&d).unwrap();
        fetch_make_dir(&d).unwrap();

        let file = Value::str(nested.join("a.txt").to_string_lossy());
        fetch_write(&file, &Value::str("wow")).unwrap();

        let listing = fetch_list(&d).unwrap();
        assert!(matches!(&listing, Value::List(items)
            if items.borrow().len() == 1
                && matches!(&items.borrow()[0], Value::Str(s) if &**s == "a.txt")));

        let info = fetch_stat(&file).unwrap();
        let Value::Dict(map) = &info else {
            panic!("expected a Dict, got {info:?}");
        };
        let map = map.borrow();
        assert!(map
            .get("size")
            .is_some_and(|v| crate::values_equal(v, &Value::int(3))));
        assert!(matches!(map.get("is_dir"), Some(Value::Bool(false))));
        assert!(matches!(map.get("modified"), Some(Value::Float(f)) if *f > 0.0));

        let dir_info = fetch_stat(&Value::str(dir.to_string_lossy())).unwrap();
        let Value::Dict(map) = &dir_info else {
            panic!("expected a Dict, got {dir_info:?}");
        };
        assert!(matches!(
            map.borrow().get("is_dir"),
            Some(Value::Bool(true))
        ));

        fetch_remove_dir(&Value::str(dir.to_string_lossy())).unwrap();
        assert!(matches!(
            fetch_exists(&Value::str(dir.to_string_lossy())).unwrap(),
            Value::Bool(false)
        ));
    }

    #[test]
    fn rename_and_copy_move_file_contents() {
        let dir = scratch_dir("moves");
        fetch_make_dir(&Value::str(dir.to_string_lossy())).unwrap();
        let src = Value::str(dir.join("src.txt").to_string_lossy());
        let renamed = Value::str(dir.join("renamed.txt").to_string_lossy());
        let copied = Value::str(dir.join("copied.txt").to_string_lossy());

        fetch_write(&src, &Value::str("much wow")).unwrap();
        fetch_rename(&src, &renamed).unwrap();
        assert!(matches!(fetch_exists(&src).unwrap(), Value::Bool(false)));
        assert!(matches!(fetch_read(&renamed).unwrap(), Value::Str(s) if &*s == "much wow"));

        fetch_copy(&renamed, &copied).unwrap();
        assert!(matches!(fetch_read(&copied).unwrap(), Value::Str(s) if &*s == "much wow"));
        assert!(matches!(fetch_exists(&renamed).unwrap(), Value::Bool(true)));

        fetch_remove_dir(&Value::str(dir.to_string_lossy())).unwrap();
    }

    #[test]
    fn path_helpers_are_pure_string_ops() {
        // Must hold on Windows too, where std::path::Path would emit a backslash.
        let join = |a, b| str_of(fetch_join(&Value::str(a), &Value::str(b)).unwrap());
        assert_eq!(join("src", "main.doge"), "src/main.doge");
        assert_eq!(join("src/", "main.doge"), "src/main.doge");
        assert_eq!(join("", "main.doge"), "main.doge");
        assert_eq!(join("src", "/etc/passwd"), "/etc/passwd");

        let basename = |p| str_of(fetch_basename(&Value::str(p)).unwrap());
        assert_eq!(basename("a/b/c.txt"), "c.txt");
        assert_eq!(basename("c.txt"), "c.txt");
        assert_eq!(basename("a/b/"), "");

        let ext = |p| str_of(fetch_ext(&Value::str(p)).unwrap());
        assert_eq!(ext("a/b/c.txt"), ".txt");
        assert_eq!(ext("a/b/c"), "");
        assert_eq!(ext("a.b/c"), "");
        assert_eq!(ext(".gitignore"), "");
    }

    #[test]
    fn stat_and_list_on_missing_paths_are_catchable_io_errors() {
        let missing = Value::str(scratch_dir("nope").to_string_lossy());
        assert_eq!(fetch_stat(&missing).unwrap_err().kind, ErrorKind::IOError);
        assert_eq!(fetch_list(&missing).unwrap_err().kind, ErrorKind::IOError);
    }

    #[test]
    fn new_members_reject_non_str_paths() {
        assert_eq!(
            fetch_list(&Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            fetch_join(&Value::str("ok"), &Value::int(1))
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
    }
}
