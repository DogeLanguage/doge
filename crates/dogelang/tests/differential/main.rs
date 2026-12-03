//! Differential testing: random programs from `gen` must behave identically
//! compiled and interpreted. Cases run in batches (one rustc build per batch);
//! on a mismatch the first diverging case is rerun alone and saved as a repro.
//!
//! CI runs a fixed set of seeds. A long run picks its own:
//! `DOGE_DIFF_SEEDS=1000..5000 DOGE_DIFF_BATCH=50 cargo test -p dogelang --test differential`
//! (`scripts/differential.sh` wraps that).

#[path = "../engines/mod.rs"]
mod engines;
mod gen;

use std::ops::Range;
use std::path::{Path, PathBuf};

use engines::{first_difference, run, scratch_dir, Engine, Invocation, Outcome};

const CI_SEEDS: Range<u64> = 1..41;
const DEFAULT_BATCH: usize = 40;

fn seeds() -> Range<u64> {
    let Ok(spec) = std::env::var("DOGE_DIFF_SEEDS") else {
        return CI_SEEDS;
    };
    let (start, end) = spec
        .split_once("..")
        .expect("DOGE_DIFF_SEEDS is a range like 100..200");
    start.trim().parse().expect("a numeric range start")..end.trim().parse().expect("a numeric end")
}

fn batch_size() -> usize {
    std::env::var("DOGE_DIFF_BATCH")
        .ok()
        .map_or(DEFAULT_BATCH, |size| {
            size.parse().expect("a numeric batch size")
        })
        .max(1)
}

fn checked(path: &Path, source: &str) {
    let name = path.display().to_string();
    let program = doge_compiler::load(&name, source)
        .unwrap_or_else(|diags| panic!("generator bug: {name} does not parse\n{}", diags.render()));
    let diags = doge_compiler::check_program(&program);
    if diags.has_errors() {
        panic!("generator bug: {name} does not check\n{}", diags.render());
    }
}

fn run_both(dir: &Path, source: &str) -> (Outcome, Outcome) {
    let script = dir.join("diff.doge");
    std::fs::write(&script, source).expect("the generated program is writable");
    checked(&script, source);
    let invocation = Invocation {
        script: Some(Path::new("diff.doge")),
        ..Invocation::default()
    };
    let outcome = |engine| {
        run(engine, dir, &invocation).unwrap_or_else(|err| panic!("{}: {err}", script.display()))
    };
    (outcome(Engine::Compiled), outcome(Engine::Interpreted))
}

/// The seed of the first case whose output differs, split on the header line
/// `gen` prints at the start of every case. When only stderr differs (a crash),
/// it is the case that was running last.
fn first_diverging_seed(seeds: &[u64], compiled: &str, interpreted: &str) -> u64 {
    let per_case = |text: &str| -> Vec<String> {
        let mut cases: Vec<String> = Vec::new();
        for line in text.lines() {
            if seeds
                .get(cases.len())
                .map(|seed| gen::case_header(*seed))
                .as_deref()
                == Some(line)
            {
                cases.push(String::new());
            }
            if let Some(case) = cases.last_mut() {
                case.push_str(line);
                case.push('\n');
            }
        }
        cases
    };
    let (left, right) = (per_case(compiled), per_case(interpreted));
    let last_started = left.len().max(right.len()).saturating_sub(1);
    let at = (0..seeds.len())
        .find(|&at| left.get(at) != right.get(at))
        .unwrap_or(last_started);
    seeds[at.min(seeds.len() - 1)]
}

fn repro(seed: u64, compiled: &Outcome, interpreted: &Outcome) -> String {
    let dir = scratch_dir(&["differential", &format!("seed-{seed}")]);
    let source = gen::batch(&[seed]);
    let (alone_compiled, alone_interpreted) = run_both(&dir, &source);
    let (left, right) = if alone_compiled == alone_interpreted {
        (compiled, interpreted)
    } else {
        (&alone_compiled, &alone_interpreted)
    };
    let saved: PathBuf = dir.join("diff.doge");
    let differences: Vec<String> = [
        ("stdout", &left.stdout, &right.stdout),
        ("stderr", &left.stderr, &right.stderr),
    ]
    .into_iter()
    .filter_map(|(stream, l, r)| {
        first_difference(("compiled", l), ("interp", r)).map(|d| format!("{stream}: {d}"))
    })
    .collect();
    format!(
        "the engines disagree on seed {seed} (repro saved at {})\n{}\n\n=== program ===\n\
         {source}\n=== compiled ===\n{}\n=== interp ===\n{}",
        saved.display(),
        differences.join("\n"),
        left.render(),
        right.render(),
    )
}

#[test]
fn generated_programs_agree_on_both_engines() {
    let all: Vec<u64> = seeds().collect();
    for (at, chunk) in all.chunks(batch_size()).enumerate() {
        let dir = scratch_dir(&["differential", &format!("batch-{at}")]);
        let (compiled, interpreted) = run_both(&dir, &gen::batch(chunk));
        if compiled != interpreted {
            let seed = first_diverging_seed(chunk, &compiled.stdout, &interpreted.stdout);
            panic!("{}", repro(seed, &compiled, &interpreted));
        }
    }
}

#[test]
fn the_generator_is_deterministic_and_varied() {
    assert_eq!(gen::case(7), gen::case(7));
    assert_ne!(gen::case(7), gen::case(8));
}
