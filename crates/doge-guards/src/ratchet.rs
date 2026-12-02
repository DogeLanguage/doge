//! Ratchets: allowlists and counters that may only shrink. Every comparison is two-way — a new
//! offender fails, and so does a stale entry — and every failure prints the regenerated constant,
//! ready to paste once the offenders are fixed (or a raise is approved by the owner).

use std::collections::BTreeMap;
use std::fmt::Write;

pub struct Ratchet<'a> {
    /// The constant's name, e.g. `OVERSIZED`.
    pub constant: &'a str,
    /// The repo-relative file the constant lives in.
    pub home: &'a str,
    /// What a fresh offender must do instead of being listed, e.g. "split it by concern".
    pub fix: &'a str,
}

impl Ratchet<'_> {
    /// Compares `(key, ceiling)` entries with the measured offenders (`key → value`). An entry
    /// whose value fell must be lowered to it; one no longer offending must be removed.
    pub fn ceilings(
        &self,
        unit: &str,
        allowed: &[(&str, usize)],
        measured: &BTreeMap<String, usize>,
    ) -> Result<(), String> {
        let mut problems = self.order_problems(allowed.iter().map(|(key, _)| *key));
        let allowed_map: BTreeMap<&str, usize> = allowed.iter().copied().collect();
        for (key, &value) in measured {
            match allowed_map.get(key.as_str()) {
                None => problems.push(format!("{key}: {value} {unit} — {}", self.fix)),
                Some(&ceiling) if value > ceiling => problems.push(format!(
                    "{key}: grew from {ceiling} to {value} {unit} — {}; listed files may only shrink",
                    self.fix
                )),
                Some(&ceiling) if value < ceiling => problems.push(format!(
                    "{key}: shrank to {value} {unit} — lower its {} ceiling from {ceiling} to {value}",
                    self.constant
                )),
                Some(_) => {}
            }
        }
        for (key, _) in allowed {
            if !measured.contains_key(*key) {
                problems.push(format!(
                    "{key}: no longer an offender — remove its {} entry",
                    self.constant
                ));
            }
        }
        let mut literal = format!("const {}: &[(&str, usize)] = &[\n", self.constant);
        for (key, value) in measured {
            let _ = writeln!(literal, "    ({key:?}, {value}),");
        }
        literal.push_str("];");
        self.verdict(problems, &literal)
    }

    /// Compares an allowlist with the measured offenders as multisets: an offender listed twice
    /// must occur twice.
    pub fn entries(&self, allowed: &[&str], measured: &[String]) -> Result<(), String> {
        let mut problems = self.order_problems(allowed.iter().copied());
        let mut remaining: BTreeMap<&str, isize> = BTreeMap::new();
        for entry in allowed {
            *remaining.entry(entry).or_default() += 1;
        }
        for entry in measured {
            *remaining.entry(entry.as_str()).or_default() -= 1;
        }
        for (entry, count) in remaining {
            if count < 0 {
                problems.push(format!("{entry:?} — {}", self.fix));
            } else if count > 0 {
                problems.push(format!(
                    "{entry:?} no longer occurs — remove it from {}",
                    self.constant
                ));
            }
        }
        let mut sorted: Vec<&String> = measured.iter().collect();
        sorted.sort();
        let mut literal = format!("const {}: &[&str] = &[\n", self.constant);
        for entry in sorted {
            let _ = writeln!(literal, "    {entry:?},");
        }
        literal.push_str("];");
        self.verdict(problems, &literal)
    }

    /// A counter that may only go down: higher fails with the fix, lower asks to lower the constant.
    pub fn counter(&self, what: &str, allowed: usize, measured: usize) -> Result<(), String> {
        let problems = match measured.cmp(&allowed) {
            std::cmp::Ordering::Greater => {
                vec![format!(
                    "{what} rose from {allowed} to {measured} — {}",
                    self.fix
                )]
            }
            std::cmp::Ordering::Less => vec![format!(
                "{what} fell from {allowed} to {measured} — lower {} to {measured}",
                self.constant
            )],
            std::cmp::Ordering::Equal => Vec::new(),
        };
        self.verdict(
            problems,
            &format!("const {}: usize = {measured};", self.constant),
        )
    }

    fn order_problems<'k>(&self, keys: impl Iterator<Item = &'k str>) -> Vec<String> {
        let keys: Vec<&str> = keys.collect();
        let mut problems = Vec::new();
        if keys.windows(2).any(|pair| pair[0] > pair[1]) {
            problems.push(format!(
                "{} is not sorted — keep it sorted, one entry per line",
                self.constant
            ));
        }
        problems
    }

    fn verdict(&self, problems: Vec<String>, literal: &str) -> Result<(), String> {
        if problems.is_empty() {
            return Ok(());
        }
        let mut message = format!("{} ratchet in {} failed:\n", self.constant, self.home);
        for problem in problems {
            let _ = writeln!(message, "  - {problem}");
        }
        let _ = write!(
            message,
            "\nRegenerated {} (paste it once the offenders above are fixed; adding or raising an \
             entry needs the owner's approval):\n\n{literal}\n",
            self.constant
        );
        Err(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATCHET: Ratchet<'static> = Ratchet {
        constant: "LIST",
        home: "here.rs",
        fix: "fix it",
    };

    fn measured(pairs: &[(&str, usize)]) -> BTreeMap<String, usize> {
        pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn ceilings_pass_when_exact() {
        assert!(RATCHET
            .ceilings("lines", &[("a", 5)], &measured(&[("a", 5)]))
            .is_ok());
    }

    #[test]
    fn ceilings_fail_both_ways_and_print_the_regenerated_constant() {
        let error = RATCHET
            .ceilings(
                "lines",
                &[("b", 9), ("a", 5), ("c", 4)],
                &measured(&[("a", 6), ("b", 8), ("d", 1)]),
            )
            .expect_err("drift must fail");
        assert!(error.contains("not sorted"));
        assert!(error.contains("a: grew from 5 to 6 lines — fix it"));
        assert!(error.contains("b: shrank to 8 lines — lower its LIST ceiling from 9 to 8"));
        assert!(error.contains("c: no longer an offender — remove its LIST entry"));
        assert!(error.contains("d: 1 lines — fix it"));
        assert!(error.contains("const LIST: &[(&str, usize)] = &[\n    (\"a\", 6),\n    (\"b\", 8),\n    (\"d\", 1),\n];"));
    }

    #[test]
    fn entries_compare_as_multisets() {
        let found = vec!["x".to_string(), "x".to_string()];
        assert!(RATCHET.entries(&["x", "x"], &found).is_ok());
        let error = RATCHET
            .entries(&["x", "y"], &found)
            .expect_err("drift must fail");
        assert!(error.contains("\"x\" — fix it"));
        assert!(error.contains("\"y\" no longer occurs — remove it from LIST"));
    }

    #[test]
    fn counters_only_go_down() {
        assert!(RATCHET.counter("calls", 3, 3).is_ok());
        assert!(RATCHET
            .counter("calls", 3, 4)
            .expect_err("rise")
            .contains("rose from 3 to 4"));
        assert!(RATCHET
            .counter("calls", 3, 2)
            .expect_err("fall")
            .contains("lower LIST to 2"));
    }
}
