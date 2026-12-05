//! A unified diff (`diff -u`, three lines of context) between two texts, for
//! `doge fmt --diff`. Lines are matched with Myers' algorithm in its
//! linear-space form, so even a file whose every line changed (CRLF endings
//! turned into LF) diffs in memory proportional to its size.

use crate::style::Painter;

const CONTEXT: usize = 3;
const NO_NEWLINE: &str = "\\ No newline at end of file";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Equal,
    Delete,
    Insert,
}

/// The diff from `old` to `new` with `---`/`+++` headers naming `path`, or an
/// empty string when the texts are equal.
pub fn unified(path: &str, old: &str, new: &str, painter: Painter) -> String {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let ops = edit_script(&a, &b);
    if ops.iter().all(|op| *op == Op::Equal) {
        return String::new();
    }
    let mut out = painter.bold(&format!("--- {path}\n+++ {path}\n"));
    for (start, end) in hunks(&ops) {
        let (old_before, new_before) = consumed(&ops[..start]);
        let (old_count, new_count) = consumed(&ops[start..end]);
        let header = format!(
            "@@ -{} +{} @@",
            range(old_before, old_count),
            range(new_before, new_count)
        );
        out.push_str(&painter.cyan(&header));
        out.push('\n');
        let (mut i, mut j) = (old_before, new_before);
        for op in &ops[start..end] {
            let (sign, line) = match op {
                Op::Equal => {
                    i += 1;
                    j += 1;
                    (' ', a[i - 1])
                }
                Op::Delete => {
                    i += 1;
                    ('-', a[i - 1])
                }
                Op::Insert => {
                    j += 1;
                    ('+', b[j - 1])
                }
            };
            let text = format!("{sign}{}", line.strip_suffix('\n').unwrap_or(line));
            let text = match sign {
                '-' => painter.red(&text),
                '+' => painter.green(&text),
                _ => text,
            };
            out.push_str(&text);
            out.push('\n');
            if !line.ends_with('\n') {
                out.push_str(NO_NEWLINE);
                out.push('\n');
            }
        }
    }
    out
}

/// `start,count` in the 1-based form `diff -u` prints: the count left out when
/// it is 1, and an empty range named by the line before it.
fn range(before: usize, count: usize) -> String {
    match count {
        0 => format!("{before},0"),
        1 => format!("{}", before + 1),
        _ => format!("{},{count}", before + 1),
    }
}

/// How many old and new lines `ops` covers.
fn consumed(ops: &[Op]) -> (usize, usize) {
    ops.iter().fold((0, 0), |(old, new), op| match op {
        Op::Equal => (old + 1, new + 1),
        Op::Delete => (old + 1, new),
        Op::Insert => (old, new + 1),
    })
}

/// Op ranges of the hunks: every change with its context, changes closer than
/// twice the context sharing one hunk.
fn hunks(ops: &[Op]) -> Vec<(usize, usize)> {
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for (index, _) in ops.iter().enumerate().filter(|(_, op)| **op != Op::Equal) {
        let start = index.saturating_sub(CONTEXT);
        let end = (index + 1 + CONTEXT).min(ops.len());
        match hunks.last_mut() {
            Some(last) if start <= last.1 => last.1 = end,
            _ => hunks.push((start, end)),
        }
    }
    hunks
}

/// The shortest edit script from `a` to `b`, each run of changes written as all its deletions
/// before all its insertions, as `diff -u` and git show a replaced block.
fn edit_script(a: &[&str], b: &[&str]) -> Vec<Op> {
    let mut ops = Vec::with_capacity(a.len().max(b.len()));
    diff(a, b, &mut ops);
    for run in ops.split_mut(|op| *op == Op::Equal) {
        let deletes = run.iter().filter(|op| **op == Op::Delete).count();
        let (removed, added) = run.split_at_mut(deletes);
        removed.fill(Op::Delete);
        added.fill(Op::Insert);
    }
    ops
}

fn diff(a: &[&str], b: &[&str], ops: &mut Vec<Op>) {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[prefix..], &b[prefix..]);
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[..a.len() - suffix], &b[..b.len() - suffix]);
    ops.extend(std::iter::repeat_n(Op::Equal, prefix));
    if a.is_empty() || b.is_empty() {
        ops.extend(std::iter::repeat_n(Op::Delete, a.len()));
        ops.extend(std::iter::repeat_n(Op::Insert, b.len()));
    } else {
        match middle(a, b) {
            Some((x, y)) => {
                diff(&a[..x], &b[..y], ops);
                diff(&a[x..], &b[y..], ops);
            }
            None => {
                ops.extend(std::iter::repeat_n(Op::Delete, a.len()));
                ops.extend(std::iter::repeat_n(Op::Insert, b.len()));
            }
        }
    }
    ops.extend(std::iter::repeat_n(Op::Equal, suffix));
}

/// A point on a shortest edit path from `(0, 0)` to the end, found by searching
/// forward from the start and backward from the end until the two meet; `None`
/// when they never do (no line in common).
fn middle(a: &[&str], b: &[&str]) -> Option<(usize, usize)> {
    let grid = Grid::new(a, b);
    let mut forward = grid.frontier();
    let mut backward = grid.frontier();
    for d in 0..grid.max_d {
        if let Some(split) = grid.extend(d, &mut forward, &backward, false) {
            return Some(split);
        }
        if let Some(split) = grid.extend(d, &mut backward, &forward, true) {
            return Some(split);
        }
    }
    None
}

/// The edit graph of `a` against `b`. A frontier holds, per diagonal `k = x - y`,
/// the furthest `x` reached (`-1` when none); the backward search measures `x`
/// and `y` from the end.
struct Grid<'a> {
    a: &'a [&'a str],
    b: &'a [&'a str],
    n: isize,
    m: isize,
    max_d: isize,
    offset: isize,
    width: isize,
}

impl<'a> Grid<'a> {
    fn new(a: &'a [&'a str], b: &'a [&'a str]) -> Grid<'a> {
        let (n, m) = (a.len() as isize, b.len() as isize);
        let max_d = (n + m + 1) / 2;
        Grid {
            a,
            b,
            n,
            m,
            max_d,
            offset: max_d + 1,
            width: 2 * max_d + 3,
        }
    }

    fn frontier(&self) -> Vec<isize> {
        let mut frontier = vec![-1; self.width as usize];
        frontier[(self.offset + 1) as usize] = 0;
        frontier
    }

    fn slot(&self, k: isize) -> Option<usize> {
        (0..self.width)
            .contains(&(self.offset + k))
            .then(|| (self.offset + k) as usize)
    }

    fn on_grid(&self, x: isize, k: isize) -> bool {
        (0..=self.n).contains(&x) && (0..=self.m).contains(&(x - k))
    }

    fn same(&self, x: isize, y: isize, reverse: bool) -> bool {
        let (i, j) = if reverse {
            (self.n - x - 1, self.m - y - 1)
        } else {
            (x, y)
        };
        self.a[i as usize] == self.b[j as usize]
    }

    /// Takes every diagonal of `v` one edit further; returns the split point
    /// once a path meets one in `other`. A forward path can meet only when the
    /// difference in lengths is odd, a backward one only when it is even.
    fn extend(
        &self,
        d: isize,
        v: &mut [isize],
        other: &[isize],
        reverse: bool,
    ) -> Option<(usize, usize)> {
        let delta = self.n - self.m;
        let may_meet = (delta % 2 != 0) != reverse;
        for k in (-d..=d).step_by(2) {
            let (Some(here), Some(up), Some(down)) =
                (self.slot(k), self.slot(k + 1), self.slot(k - 1))
            else {
                continue;
            };
            let mut x = if k == -d || (k != d && v[down] < v[up]) {
                v[up]
            } else {
                v[down] + 1
            };
            let mut y = x - k;
            while x < self.n && y < self.m && self.same(x, y, reverse) {
                x += 1;
                y += 1;
            }
            v[here] = x;
            if !may_meet || !self.on_grid(x, k) {
                continue;
            }
            let mirrored = delta - k;
            let Some(there) = self.slot(mirrored).filter(|&there| other[there] != -1) else {
                continue;
            };
            let x_other = other[there];
            if !self.on_grid(x_other, mirrored) || x + x_other < self.n {
                continue;
            }
            let (split_x, split_y) = if reverse {
                (x_other, x_other - mirrored)
            } else {
                (x, y)
            };
            if (split_x, split_y) != (0, 0) && (split_x, split_y) != (self.n, self.m) {
                return Some((split_x as usize, split_y as usize));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(old: &str, new: &str) -> String {
        unified("a.doge", old, new, Painter::new_plain())
    }

    /// Applies the edit script, proving it turns `a` into `b`.
    fn replay(a: &[&str], b: &[&str]) -> (Vec<String>, usize) {
        let ops = edit_script(a, b);
        assert!(
            !ops.windows(2).any(|pair| pair == [Op::Insert, Op::Delete]),
            "a change run lists its deletions first: {ops:?}"
        );
        let (mut i, mut j, mut out, mut edits) = (0, 0, Vec::new(), 0);
        for op in ops {
            match op {
                Op::Equal => {
                    assert_eq!(a[i], b[j]);
                    out.push(a[i].to_string());
                    i += 1;
                    j += 1;
                }
                Op::Delete => {
                    i += 1;
                    edits += 1;
                }
                Op::Insert => {
                    out.push(b[j].to_string());
                    j += 1;
                    edits += 1;
                }
            }
        }
        assert_eq!((i, j), (a.len(), b.len()));
        (out, edits)
    }

    #[test]
    fn edit_scripts_are_correct_and_minimal() {
        let cases: &[(&str, &str, usize)] = &[
            ("abcabba", "cbabac", 5),
            ("abc", "abc", 0),
            ("", "abc", 3),
            ("abc", "", 3),
            ("a", "b", 2),
            ("abcdef", "azcdyf", 4),
            ("xaxbxc", "abc", 3),
            ("acba", "cdd", 5),
        ];
        for (old, new, minimal) in cases {
            let a: Vec<String> = old.chars().map(String::from).collect();
            let b: Vec<String> = new.chars().map(String::from).collect();
            let a: Vec<&str> = a.iter().map(String::as_str).collect();
            let b: Vec<&str> = b.iter().map(String::as_str).collect();
            let (out, edits) = replay(&a, &b);
            assert_eq!(out, b, "{old} -> {new}");
            assert_eq!(edits, *minimal, "{old} -> {new}");
        }
    }

    #[test]
    fn a_change_shows_with_three_lines_of_context() {
        let old = "1\n2\n3\n4\nx = 1\n6\n7\n8\n9\n";
        let new = "1\n2\n3\n4\nx=1\n6\n7\n8\n9\n";
        assert_eq!(
            plain(new, old),
            "--- a.doge\n+++ a.doge\n@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-x=1\n+x = 1\n 6\n 7\n 8\n"
        );
        assert_eq!(plain(old, old), "");
    }

    #[test]
    fn distant_changes_get_their_own_hunks_and_a_missing_newline_is_marked() {
        let old = "a\n1\n2\n3\n4\n5\n6\n7\nb";
        let new = "A\n1\n2\n3\n4\n5\n6\n7\nB\n";
        assert_eq!(
            plain(old, new),
            "--- a.doge\n+++ a.doge\n@@ -1,4 +1,4 @@\n-a\n+A\n 1\n 2\n 3\n\
             @@ -6,4 +6,4 @@\n 5\n 6\n 7\n-b\n\\ No newline at end of file\n+B\n"
        );
    }

    #[test]
    fn an_insertion_into_an_empty_file_names_line_zero() {
        assert_eq!(
            plain("", "wow\n"),
            "--- a.doge\n+++ a.doge\n@@ -0,0 +1 @@\n+wow\n"
        );
    }

    #[test]
    fn every_line_changed_still_diffs() {
        let old: String = (0..2000).map(|i| format!("line {i}\r\n")).collect();
        let new: String = (0..2000).map(|i| format!("line {i}\n")).collect();
        let text = plain(&old, &new);
        assert_eq!(
            text.lines().filter(|line| line.starts_with('-')).count(),
            2001
        );
        assert_eq!(
            text.lines().filter(|line| line.starts_with('+')).count(),
            2001
        );
    }
}
