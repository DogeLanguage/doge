//! Turns a failed `cargo build` of a script into a Doge message. Only a rustc
//! rejection of the generated crate is a Doge bug; a missing linker, the network,
//! a full disk, or a broken toolchain is the machine's setup, with a fix to match.

use std::path::Path;

use crate::build::Failure;

const ISSUES_URL: &str = "https://github.com/DogeLanguage/doge/issues";

/// What went wrong, judged from cargo's captured output.
#[derive(Debug, PartialEq)]
enum Cause {
    LinkerMissing,
    LinkFailed,
    DiskFull,
    Network,
    RuntimeUnpublished,
    StaleCheckout,
    CorruptRegistry,
    BuildScript,
    TargetMissing(String),
    UnknownTarget(String),
    RustcBroken,
    GeneratedCode,
}

/// `log` is where the full cargo output was saved; `target` is the `--target`
/// triple, if any. With `stale_checkout`, the script was built against the
/// published runtime because the source this doge was built from has changed, so
/// a failure to compile against it is that mismatch, not a bug.
pub fn report(output: &str, log: &Path, target: Option<&str>, stale_checkout: bool) -> Failure {
    let log = log.display();
    let cause = match classify(output, target) {
        Cause::GeneratedCode | Cause::RuntimeUnpublished if stale_checkout => Cause::StaleCheckout,
        cause => cause,
    };
    let report = match cause {
        Cause::GeneratedCode => {
            return Failure {
                report: format!(
                    "very bug. much sorry.\n\n  \
                     the Rust that doge generated failed to build. this is a doge bug, not your script.\n  \
                     pls report it at {ISSUES_URL} and attach: {log}"
                ),
                code: crate::EXIT_BUG,
            }
        }
        Cause::LinkerMissing => setup(
            "very linker. much missing.",
            &format!("doge links scripts with your system's C linker, which was not found (cargo's output: {log})"),
            linker_hint(),
        ),
        Cause::LinkFailed => setup(
            "very linker. much fail.",
            &format!("the system linker could not link the script (cargo's output: {log})"),
            linker_hint(),
        ),
        Cause::DiskFull => setup(
            "very disk. much full.",
            "the disk filled up while building the script",
            "free some disk space (doge cache clean frees doge's own), then try again",
        ),
        Cause::Network => setup(
            "very network. much offline.",
            &format!("cargo could not download the crates the doge runtime needs (cargo's output: {log})"),
            "check your network connection; once one build has run online, scripts build offline",
        ),
        Cause::RuntimeUnpublished => setup(
            "very runtime. much missing.",
            &format!(
                "doge-runtime {} is not on crates.io, so this doge cannot build scripts (cargo's output: {log})",
                env!("CARGO_PKG_VERSION")
            ),
            "install a released doge: cargo install dogelang --locked",
        ),
        Cause::StaleCheckout => setup(
            "very runtime. much stale.",
            &format!(
                "this doge was built from a source checkout that has changed since, and the released doge-runtime {} does not match it (cargo's output: {log})",
                env!("CARGO_PKG_VERSION")
            ),
            "reinstall doge from the checkout: cargo install --path crates/dogelang",
        ),
        Cause::CorruptRegistry => setup(
            "very download. much broken.",
            &format!("a crate cargo downloaded earlier is damaged (cargo's output: {log})"),
            "remove ~/.cargo/registry/cache and ~/.cargo/registry/src so cargo downloads them again",
        ),
        Cause::BuildScript => setup(
            "very build. much fail.",
            &format!("a crate the doge runtime uses could not run its build step (cargo's output: {log})"),
            linker_hint(),
        ),
        Cause::TargetMissing(triple) => setup(
            "very target. much missing.",
            &format!("the Rust standard library for {triple} is not installed"),
            &format!("install it with rustup target add {triple}"),
        ),
        Cause::UnknownTarget(triple) => setup(
            "very target. much unknown.",
            &format!("Rust does not know the target {triple}"),
            "pick one from rustc --print target-list",
        ),
        Cause::RustcBroken => setup(
            "very rust. much broken.",
            &format!("cargo could not run the Rust compiler (cargo's output: {log})"),
            "check your Rust install with rustup show, and unset RUSTC if it points somewhere odd",
        ),
    };
    report.into()
}

fn setup(headline: &str, detail: &str, hint: &str) -> String {
    format!("{headline}\n\n  {detail}.\n\nsuch fix: {hint}")
}

fn linker_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "install the command line tools: xcode-select --install"
    } else if cfg!(windows) {
        "install the Visual Studio C++ build tools (rustup-init explains how)"
    } else {
        "install a C toolchain, e.g. sudo apt install build-essential or sudo dnf install gcc"
    }
}

/// Ordered so a setup problem wins over the rustc errors it causes (a missing
/// `std` for a target shows up as both). rustc's own wording changes case across
/// versions, so that check ignores case.
fn classify(output: &str, target: Option<&str>) -> Cause {
    let has = |needle: &str| output.contains(needle);
    let triple = || target.unwrap_or("the target").to_string();
    if has("No space left on device") || has("os error 28") {
        Cause::DiskFull
    } else if has("error: linker `") && has("` not found") {
        Cause::LinkerMissing
    } else if has("error: linking with `") {
        Cause::LinkFailed
    } else if output
        .to_lowercase()
        .contains("could not find specification for target")
    {
        Cause::UnknownTarget(triple())
    } else if has("target may not be installed") {
        Cause::TargetMissing(triple())
    } else if has("failed to select a version for the requirement `doge-runtime")
        || has("no matching package named `doge-runtime` found")
    {
        Cause::RuntimeUnpublished
    } else if has("failed to verify the checksum")
        || has("failed to unpack package")
        || has("checksum for `")
    {
        Cause::CorruptRegistry
    } else if [
        "failed to download",
        "failed to query replaced source registry",
        "Unable to update registry",
        "failed to get `",
        "Couldn't resolve host",
        "network failure",
        "spurious network error",
        "failed to fetch",
        "--offline",
    ]
    .iter()
    .any(|needle| has(needle))
    {
        Cause::Network
    } else if has("could not execute process `")
        || has("failed to run `rustc`")
        || (has("process didn't exit successfully: `") && has(" -vV`"))
    {
        Cause::RustcBroken
    } else if has("failed to run custom build command for `") {
        Cause::BuildScript
    } else {
        Cause::GeneratedCode
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rustc_error_in_the_generated_crate_is_a_doge_bug() {
        let output = "error[E0425]: cannot find value `v_x` in this scope\n\
                      error: could not compile `doge_script_0123` (bin) due to 1 previous error\n";
        assert_eq!(classify(output, None), Cause::GeneratedCode);
        let failure = report(output, Path::new("/c/build.log"), None, false);
        let message = failure.report;
        assert!(message.starts_with("very bug. much sorry."), "{message}");
        assert!(message.contains("/c/build.log"), "{message}");
        assert_eq!(failure.code, 101);
        let setup = report(
            "error: linker `cc` not found",
            Path::new("build.log"),
            None,
            false,
        );
        assert_eq!(setup.code, 1);
    }

    #[test]
    fn setup_problems_are_recognised() {
        let cases = [
            (
                "error: linker `cc` not found\n  |\n  = note: No such file or directory (os error 2)",
                Cause::LinkerMissing,
            ),
            (
                "error: linking with `cc` failed: exit status: 1\n  = note: /usr/bin/ld: cannot find -lc",
                Cause::LinkFailed,
            ),
            (
                "error: failed to write /c/target/release/deps/x.rlib: No space left on device (os error 28)",
                Cause::DiskFull,
            ),
            (
                "error: failed to get `doge-runtime` as a dependency of package `doge_script_1`\n\
                 Caused by: download of config.json failed\n  [6] Couldn't resolve host name",
                Cause::Network,
            ),
            (
                "error: failed to select a version for the requirement `doge-runtime = \"=9.9.9\"`\n\
                 candidate versions found which didn't match: 0.3.6",
                Cause::RuntimeUnpublished,
            ),
            (
                "error: failed to verify the checksum of `regex v1.11.1`",
                Cause::CorruptRegistry,
            ),
            (
                "error[E0463]: can't find crate for `std`\n  = note: the `riscv64gc-unknown-none-elf` target may not be installed",
                Cause::TargetMissing("riscv64gc-unknown-none-elf".to_string()),
            ),
            (
                "error: failed to run `rustc` to learn about target-specific information\n\
                 error: Error loading target specification: Could not find specification for target \"nope\"",
                Cause::UnknownTarget("riscv64gc-unknown-none-elf".to_string()),
            ),
            (
                "error: could not execute process `/bin/false -vV` (never executed)",
                Cause::RustcBroken,
            ),
            (
                "error: process didn't exit successfully: `/bin/false -vV` (exit status: 1)",
                Cause::RustcBroken,
            ),
            (
                "error: failed to run custom build command for `ring v0.17.8`
                 Caused by: process didn't exit successfully: `/c/build/ring/build-script-build`",
                Cause::BuildScript,
            ),
            (
                "error: process didn't exit successfully: `/bin/false -vV` (exit status: 1)\n\
                 error: failed to run `rustc` to learn about target-specific information",
                Cause::RustcBroken,
            ),
        ];
        for (output, cause) in cases {
            assert_eq!(
                classify(output, Some("riscv64gc-unknown-none-elf")),
                cause,
                "{output}"
            );
        }
    }

    #[test]
    fn a_failure_against_a_stale_checkout_names_the_reinstall() {
        let message = report(
            "error[E0425]: cannot find function `run_main` in this scope",
            Path::new("build.log"),
            None,
            true,
        )
        .report;
        assert!(
            message.starts_with("very runtime. much stale."),
            "{message}"
        );
        assert!(
            message.contains("cargo install --path crates/dogelang"),
            "{message}"
        );
    }

    #[test]
    fn a_missing_target_names_the_rustup_fix() {
        let message = report(
            "the `wasm32-wasip1` target may not be installed",
            Path::new("build.log"),
            Some("wasm32-wasip1"),
            false,
        )
        .report;
        assert_eq!(
            message,
            "very target. much missing.\n\n  \
             the Rust standard library for wasm32-wasip1 is not installed.\n\n\
             such fix: install it with rustup target add wasm32-wasip1"
        );
    }
}
