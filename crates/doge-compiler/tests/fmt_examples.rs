mod common;

/// Every checked-in example is already in canonical form, so formatting it must
/// be a no-op. This pins the formatter's output to the style the examples define.
#[test]
fn examples_are_already_formatted() {
    for path in common::example_files() {
        let source = std::fs::read_to_string(&path).expect("readable example");
        let formatted = doge_compiler::format(path.to_str().unwrap(), &source)
            .unwrap_or_else(|d| panic!("{} should format:\n{}", path.display(), d.render()));
        assert_eq!(
            formatted,
            source,
            "{} is not in canonical form",
            path.display()
        );
    }
}
