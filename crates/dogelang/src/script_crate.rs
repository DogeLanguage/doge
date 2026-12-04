//! The tiny Cargo crate each script compiles as: its `Cargo.toml` and the pinned
//! `Cargo.lock` written beside it.

use std::path::{Path, PathBuf};

use doge_compiler::Program;

/// The `Cargo.lock` this compiler was tested with (embedded by `build.rs`), written into
/// every generated crate so scripts build with exactly those dependency versions.
pub const SCRIPT_LOCK: &str = include_str!(concat!(env!("OUT_DIR"), "/script.Cargo.lock"));

/// Stdlib modules whose runtime code sits behind a `doge-runtime` cargo feature,
/// enabled only for a program that imports the module.
const MODULE_FEATURES: &[(&str, &str)] = &[("howl", "http")];

/// The runtime features `program` needs: those of every stdlib module any of its
/// files imports.
pub fn runtime_features(program: &Program) -> Vec<&'static str> {
    MODULE_FEATURES
        .iter()
        .filter(|(module, _)| {
            program.files.iter().any(|file| {
                file.stdlib_imports
                    .iter()
                    .any(|(_, imported)| imported.name == *module)
            })
        })
        .map(|(_, feature)| *feature)
        .collect()
}

/// Where a script's `doge-runtime` comes from.
pub enum RuntimeSource {
    /// The source beside the compiler, unchanged since this binary was built.
    Checkout(PathBuf),
    /// The crates.io release of this version: the compiler is installed.
    Published,
    /// The crates.io release, because the source beside the compiler has changed
    /// since this binary was built (a `cargo install --path` of a checkout that
    /// moved on). Compiling against that source would mix two runtimes.
    PublishedForStaleCheckout,
}

impl RuntimeSource {
    pub fn path(&self) -> Option<&Path> {
        match self {
            RuntimeSource::Checkout(path) => Some(path),
            _ => None,
        }
    }
}

pub fn runtime_source() -> RuntimeSource {
    let raw = concat!(env!("CARGO_MANIFEST_DIR"), "/../doge-runtime");
    let Ok(path) = std::fs::canonicalize(raw) else {
        return RuntimeSource::Published;
    };
    if crate::runtime_hash::runtime_digest(&path) == env!("DOGE_RUNTIME_HASH") {
        RuntimeSource::Checkout(path)
    } else {
        RuntimeSource::PublishedForStaleCheckout
    }
}

/// The version-pinned crates.io release is what lets a `cargo install`ed compiler
/// build scripts without the source tree. Default features stay off, so a script
/// compiles only the runtime parts it uses.
fn runtime_dependency(runtime: Option<&Path>, features: &[&str]) -> String {
    let source = match runtime {
        Some(path) => format!("path = {:?}", path.to_string_lossy()),
        None => format!("version = \"={}\"", env!("CARGO_PKG_VERSION")),
    };
    let features: Vec<String> = features.iter().map(|f| format!("{f:?}")).collect();
    format!(
        "doge-runtime = {{ {source}, default-features = false, features = [{}] }}",
        features.join(", ")
    )
}

/// The empty `[workspace]` makes the generated crate its own workspace root, so it
/// never attaches to a repo workspace when the cache happens to live inside one.
/// The release profile matches the workspace's: overflow checks stay on, and the
/// binary is stripped. Codegen units are pinned at 16 (cargo's release default):
/// with each definition in its own module, rustc optimizes a large program on
/// every core. docs/ARCHITECTURE.md §5 has the measurements behind the profile.
pub fn cargo_manifest(package: &str, runtime: Option<&Path>, features: &[&str]) -> String {
    format!(
        "[package]\n\
         name = \"{package}\"\n\
         version = \"0.0.0\"\n\
         edition = \"2021\"\n\
         \n\
         [workspace]\n\
         \n\
         [dependencies]\n\
         {dependency}\n\
         \n\
         [profile.release]\n\
         strip = true\n\
         overflow-checks = true\n\
         codegen-units = 16\n\
         \n\
         [[bin]]\n\
         name = \"{package}\"\n\
         path = \"src/main.rs\"\n",
        dependency = runtime_dependency(runtime, features),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_build_uses_the_versioned_runtime() {
        let manifest = cargo_manifest("doge_script_abc", None, &[]);
        assert!(
            manifest.contains(&format!(
                "doge-runtime = {{ version = \"={}\", default-features = false, features = [] }}",
                env!("CARGO_PKG_VERSION")
            )),
            "expected a version-pinned runtime dep, got:\n{manifest}"
        );
        assert!(!manifest.contains("doge-runtime = { path"), "{manifest}");
    }

    #[test]
    fn dev_build_uses_the_path_runtime() {
        let runtime = PathBuf::from("/checkout/doge-runtime");
        let manifest = cargo_manifest("doge_script_abc", Some(&runtime), &["http"]);
        assert!(
            manifest.contains(
                "doge-runtime = { path = \"/checkout/doge-runtime\", default-features = false, \
                 features = [\"http\"] }"
            ),
            "expected a path runtime dep with http, got:\n{manifest}"
        );
    }

    #[test]
    fn the_release_profile_strips_checks_overflow_and_splits_codegen() {
        let manifest = cargo_manifest("doge_script_abc", None, &[]);
        assert!(
            manifest.contains(
                "[profile.release]\nstrip = true\noverflow-checks = true\ncodegen-units = 16\n"
            ),
            "{manifest}"
        );
    }

    #[test]
    fn the_checkout_runtime_is_used_while_it_matches_this_build() {
        assert!(
            matches!(runtime_source(), RuntimeSource::Checkout(_)),
            "a test build runs beside the runtime source it hashed"
        );
    }
}
