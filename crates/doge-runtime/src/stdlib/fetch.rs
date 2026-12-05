//! Every OS failure is a catchable `IOError`, and so is reading non-text bytes
//! through a Str operation. `write` and `write_bytes` replace a file atomically.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use crate::args::{bytes_arg, str_arg};
use crate::error::{os_problem, DogeError, DogeResult};
use crate::stdlib::{escaped_lossless, not_utf8, os_str_arg};
use crate::value::Value;

/// Bumped per temporary file, so two writes in one process never pick the same
/// name.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// How many taken temporary names to step past before giving up.
const TEMP_ATTEMPTS: u32 = 64;

fn path_arg<'a>(fname: &str, v: &'a Value) -> DogeResult<&'a str> {
    os_str_arg(&format!("fetch.{fname}"), "the path", v)
}

fn failed(action: &str, path: &str, err: &io::Error) -> DogeError {
    DogeError::io_error(format!("cannot {action} {path}: {}", os_problem(err)))
}

pub fn fetch_read(path: &Value) -> DogeResult {
    let path = path_arg("read", path)?;
    let bytes = fs::read(path).map_err(|err| failed("read", path, &err))?;
    String::from_utf8(bytes).map(Value::str).map_err(|err| {
        DogeError::io_error(format!(
            "cannot read {path}: it is {}",
            not_utf8(err.as_bytes())
        ))
        .with_hint("use fetch.read_bytes for binary data")
    })
}

pub fn fetch_write(path: &Value, text: &Value) -> DogeResult {
    let path = path_arg("write", path)?;
    let text = str_arg("fetch.write", text)?;
    write_atomically(path, text.as_bytes()).map_err(|err| failed("write", path, &err))?;
    Ok(Value::None)
}

pub fn fetch_append(path: &Value, text: &Value) -> DogeResult {
    let path = path_arg("append", path)?;
    let text = str_arg("fetch.append", text)?;
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|err| failed("append to", path, &err))?;
    Ok(Value::None)
}

pub fn fetch_read_bytes(path: &Value) -> DogeResult {
    let path = path_arg("read_bytes", path)?;
    let bytes = fs::read(path).map_err(|err| failed("read", path, &err))?;
    Ok(Value::bytes(bytes))
}

pub fn fetch_write_bytes(path: &Value, data: &Value) -> DogeResult {
    let path = path_arg("write_bytes", path)?;
    let data = bytes_arg("fetch.write_bytes", data)?;
    write_atomically(path, data).map_err(|err| failed("write", path, &err))?;
    Ok(Value::None)
}

/// The data goes to a fresh file beside the target, flushed to disk, which then
/// replaces the target in one rename: a reader sees the old contents or the new,
/// never a torn mix, and a crash midway leaves the old file whole. A symlink is
/// followed, so the file it names is replaced, and an existing file keeps its
/// permissions; a read-only one is refused, as a plain write would be.
fn write_atomically(path: &str, data: &[u8]) -> io::Result<()> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return fs::write(&target, data);
    };
    let existing = fs::metadata(&target).ok().filter(|meta| meta.is_file());
    if existing
        .as_ref()
        .is_some_and(|meta| meta.permissions().readonly())
    {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let (mut file, temp) = create_temp(dir, &name.to_string_lossy())?;
    let written = file
        .write_all(data)
        .and_then(|()| match &existing {
            Some(meta) => file.set_permissions(meta.permissions()),
            None => Ok(()),
        })
        .and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temp, &target));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn create_temp(dir: &Path, name: &str) -> io::Result<(fs::File, PathBuf)> {
    let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
    for _ in 0..TEMP_ATTEMPTS {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!(".{name}.{}.{n}.doge-tmp", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(file) => return Ok((file, temp)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => last = err,
            Err(err) => return Err(err),
        }
    }
    Err(last)
}

pub fn fetch_exists(path: &Value) -> DogeResult {
    let path = path_arg("exists", path)?;
    Ok(Value::Bool(fs::metadata(path).is_ok()))
}

pub fn fetch_delete(path: &Value) -> DogeResult {
    let path = path_arg("delete", path)?;
    fs::remove_file(path).map_err(|err| failed("delete", path, &err))?;
    Ok(Value::None)
}

/// Sorted, so the order is stable across runs. An entry whose name is not
/// UTF-8 cannot be a Str, nor be opened by any other member, so it is an
/// `IOError` naming it rather than a lossy name that points nowhere.
pub fn fetch_list(path: &Value) -> DogeResult {
    let path = path_arg("list", path)?;
    let entries = fs::read_dir(path).map_err(|err| failed("list", path, &err))?;
    let mut names = Vec::new();
    for entry in entries {
        let name = entry.map_err(|err| failed("list", path, &err))?.file_name();
        let name = name.into_string().map_err(|name| {
            DogeError::io_error(format!(
                "cannot list {path}: the entry \"{}\" has a name that is not valid UTF-8, so no Str can name it",
                escaped_lossless(name.as_encoded_bytes())
            ))
            .with_hint("rename it to a UTF-8 name")
        })?;
        names.push(name);
    }
    names.sort();
    Ok(Value::list(names.into_iter().map(Value::str).collect()))
}

/// Creates missing parents too; an existing directory is not an error.
pub fn fetch_make_dir(path: &Value) -> DogeResult {
    let path = path_arg("make_dir", path)?;
    fs::create_dir_all(path).map_err(|err| failed("make directory", path, &err))?;
    Ok(Value::None)
}

/// Recursive.
pub fn fetch_remove_dir(path: &Value) -> DogeResult {
    let path = path_arg("remove_dir", path)?;
    fs::remove_dir_all(path).map_err(|err| failed("remove directory", path, &err))?;
    Ok(Value::None)
}

/// Replaces `to` if it already exists.
pub fn fetch_rename(from: &Value, to: &Value) -> DogeResult {
    let from = path_arg("rename", from)?;
    let to = path_arg("rename", to)?;
    fs::rename(from, to).map_err(|err| failed("rename", &format!("{from} to {to}"), &err))?;
    Ok(Value::None)
}

pub fn fetch_copy(from: &Value, to: &Value) -> DogeResult {
    let from = path_arg("copy", from)?;
    let to = path_arg("copy", to)?;
    let not_a_file =
        |what: &str| DogeError::io_error(format!("cannot copy {from} to {to}: {from} is {what}"));
    if Path::new(from).is_dir() {
        return Err(not_a_file("a directory, not a file"));
    }
    fs::copy(from, to).map_err(|err| match err.kind() {
        io::ErrorKind::InvalidInput => not_a_file("not a file"),
        _ => failed("copy", &format!("{from} to {to}"), &err),
    })?;
    Ok(Value::None)
}

/// `modified` is Float unix seconds, negative for a pre-epoch time. A platform
/// that cannot report the modified time is an `IOError`.
pub fn fetch_stat(path: &Value) -> DogeResult {
    let path = path_arg("stat", path)?;
    let meta = fs::metadata(path).map_err(|err| failed("stat", path, &err))?;
    let modified = meta.modified().map_err(|err| failed("stat", path, &err))?;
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

    /// A path salted with the process id and `tag` so parallel tests never collide; whatever a
    /// test leaves there is removed on drop, whether the test passes or fails.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Scratch {
            Scratch(std::env::temp_dir().join(format!("doge_fetch_{}_{tag}", std::process::id())))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0).or_else(|_| fs::remove_file(&self.0));
        }
    }

    #[test]
    fn write_append_read_round_trip() {
        let scratch = Scratch::new("round_trip");
        let p = Value::str(scratch.path().to_string_lossy());
        fetch_write(&p, &Value::str("much ")).unwrap();
        fetch_append(&p, &Value::str("wow")).unwrap();
        assert!(matches!(fetch_read(&p).unwrap(), Value::Str(s) if &*s == "much wow"));
        assert!(matches!(fetch_exists(&p).unwrap(), Value::Bool(true)));
        fetch_delete(&p).unwrap();
        assert!(matches!(fetch_exists(&p).unwrap(), Value::Bool(false)));
    }

    #[test]
    fn write_bytes_read_bytes_round_trip() {
        let scratch = Scratch::new("bytes_round_trip");
        let p = Value::str(scratch.path().to_string_lossy());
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
        let scratch = Scratch::new("bytes_bad_payload");
        let p = Value::str(scratch.path().to_string_lossy());
        assert_eq!(
            fetch_write_bytes(&p, &Value::str("not bytes"))
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn reading_a_missing_file_is_a_catchable_io_error() {
        let scratch = Scratch::new("missing");
        let err = fetch_read(&Value::str(scratch.path().to_string_lossy())).unwrap_err();
        assert_eq!(err.kind, ErrorKind::IOError);
    }

    #[test]
    fn reading_non_text_names_the_byte_and_the_binary_reader() {
        let scratch = Scratch::new("non_text");
        let p = Value::str(scratch.path().to_string_lossy());
        fetch_write_bytes(&p, &Value::bytes(b"ok\xffno")).unwrap();
        let err = fetch_read(&p).unwrap_err();
        assert_eq!(err.kind, ErrorKind::IOError);
        assert!(
            err.message
                .ends_with(": it is not valid UTF-8 text (byte 2 is not part of a character)"),
            "{}",
            err.message
        );
        assert_eq!(err.hint(), Some("use fetch.read_bytes for binary data"));
        fetch_delete(&p).unwrap();
    }

    #[test]
    fn an_os_error_keeps_the_os_words_but_not_the_rust_tag() {
        let err =
            fetch_read(&Value::str(Scratch::new("absent").path().to_string_lossy())).unwrap_err();
        assert!(!err.message.contains("os error"), "{}", err.message);
    }

    #[test]
    fn a_nul_in_a_path_is_a_value_error() {
        let err = fetch_write(&Value::str("a\0b"), &Value::str("x")).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert!(err
            .message
            .starts_with("fetch.write: the path contains a NUL"));
    }

    #[test]
    fn write_replaces_atomically_and_leaves_no_temporary_file() {
        let scratch = Scratch::new("atomic");
        let dir = scratch.path();
        fetch_make_dir(&Value::str(dir.to_string_lossy())).unwrap();
        let file = Value::str(dir.join("data.txt").to_string_lossy());
        fetch_write(&file, &Value::str("old")).unwrap();
        fetch_write(&file, &Value::str("new")).unwrap();
        assert_eq!(str_of(fetch_read(&file).unwrap()), "new");
        let listing = fetch_list(&Value::str(dir.to_string_lossy())).unwrap();
        assert_eq!(listing.to_string(), "[\"data.txt\"]");
        fetch_remove_dir(&Value::str(dir.to_string_lossy())).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn write_keeps_permissions_follows_symlinks_and_refuses_read_only_files() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let scratch = Scratch::new("perms");
        let dir = scratch.path();
        fs::create_dir_all(dir).unwrap();
        let real = dir.join("real.txt");
        fs::write(&real, "old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        let link = dir.join("link.txt");
        symlink(&real, &link).unwrap();
        fetch_write(&Value::str(link.to_string_lossy()), &Value::str("new")).unwrap();
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o640
        );
        fs::set_permissions(&real, fs::Permissions::from_mode(0o444)).unwrap();
        let err = fetch_write(&Value::str(real.to_string_lossy()), &Value::str("x")).unwrap_err();
        assert_eq!(err.kind, ErrorKind::IOError);
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn list_names_an_entry_that_is_not_utf8() {
        use std::os::unix::ffi::OsStrExt;
        let scratch = Scratch::new("non_utf8");
        let dir = scratch.path();
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(std::ffi::OsStr::from_bytes(b"caf\xe9.txt")), "").unwrap();
        let err = fetch_list(&Value::str(dir.to_string_lossy())).unwrap_err();
        assert_eq!(err.kind, ErrorKind::IOError);
        assert!(
            err.message
                .contains("the entry \"caf\\xe9.txt\" has a name that is not valid UTF-8"),
            "{}",
            err.message
        );
    }

    #[test]
    fn non_str_path_is_a_type_error() {
        assert_eq!(
            fetch_read(&Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    fn str_of(v: Value) -> String {
        match v {
            Value::Str(s) => s.to_string(),
            other => panic!("expected a Str, got {other:?}"),
        }
    }

    #[test]
    fn make_dir_list_stat_remove_round_trip() {
        let scratch = Scratch::new("tree");
        let dir = scratch.path();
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
            .get_str("size")
            .is_some_and(|v| crate::values_equal(v, &Value::int(3))));
        assert!(matches!(map.get_str("is_dir"), Some(Value::Bool(false))));
        assert!(matches!(map.get_str("modified"), Some(Value::Float(f)) if *f > 0.0));

        let dir_info = fetch_stat(&Value::str(dir.to_string_lossy())).unwrap();
        let Value::Dict(map) = &dir_info else {
            panic!("expected a Dict, got {dir_info:?}");
        };
        assert!(matches!(
            map.borrow().get_str("is_dir"),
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
        let scratch = Scratch::new("moves");
        let dir = scratch.path();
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
        let missing = Value::str(Scratch::new("nope").path().to_string_lossy());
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
