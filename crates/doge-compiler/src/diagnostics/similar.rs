//! "Did you mean" lookups, the way rustc's `find_best_match_for_name` makes
//! them: a candidate equal but for letter case wins outright, else the closest
//! one within an edit distance of a third of the name's length (at least one).
//! As in Python's suggestions, a candidate must keep some of the name: `x` is
//! never offered for `y`.

/// The candidate `name` most likely misspells, or `None` when none is close.
/// Ties go to the alphabetically first candidate, so the answer never depends on
/// the order a caller collected them in.
pub(crate) fn best_match<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let mut candidates: Vec<&str> = candidates.into_iter().filter(|c| *c != name).collect();
    candidates.sort_unstable();
    candidates.dedup();
    let lower = name.to_lowercase();
    if let Some(same) = candidates.iter().find(|c| c.to_lowercase() == lower) {
        return Some(same);
    }
    let length = name.chars().count();
    let limit = (length.max(3) / 3).min(length.saturating_sub(1));
    let mut best: Option<(usize, &str)> = None;
    for candidate in candidates {
        let distance = edit_distance(name, candidate);
        if distance <= limit && best.is_none_or(|(closest, _)| distance < closest) {
            best = Some((distance, candidate));
        }
    }
    best.map(|(_, candidate)| candidate)
}

/// The optimal-string-alignment distance: insertions, deletions, substitutions,
/// and swaps of two adjacent characters each cost one.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let width = b.len() + 1;
    let mut table = vec![0usize; (a.len() + 1) * width];
    for (i, row) in table.chunks_mut(width).enumerate() {
        row[0] = i;
    }
    for (j, cell) in table.iter_mut().enumerate().take(width) {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (table[(i - 1) * width + j] + 1)
                .min(table[i * width + j - 1] + 1)
                .min(table[(i - 1) * width + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(table[(i - 2) * width + j - 2] + 1);
            }
            table[i * width + j] = best;
        }
    }
    table[a.len() * width + b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_counts_swaps_as_one_edit() {
        assert_eq!(edit_distance("coutn", "count"), 1);
        assert_eq!(edit_distance("lenn", "len"), 1);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
        assert_eq!(edit_distance("", "abc"), 3);
    }

    #[test]
    fn case_wins_then_the_closest_within_a_third() {
        assert_eq!(best_match("True", ["true", "tree"]), Some("true"));
        assert_eq!(best_match("coutn", ["count", "cout"]), Some("count"));
        assert_eq!(best_match("sqr", ["sqrt", "abs"]), Some("sqrt"));
        assert_eq!(best_match("xyz", ["count"]), None);
        assert_eq!(best_match("apend", ["append", "extend"]), Some("append"));
        assert_eq!(best_match("ab", ["bb", "ac"]), Some("ac"));
        assert_eq!(best_match("y", ["x"]), None);
    }

    #[test]
    fn the_name_itself_is_never_a_suggestion() {
        assert_eq!(best_match("count", ["count"]), None);
    }
}
