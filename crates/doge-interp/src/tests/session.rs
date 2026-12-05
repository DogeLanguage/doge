//! REPL sessions: what later entries see of earlier ones.

use super::*;

fn session(snippets: &'static [&'static str]) -> String {
    on_big_stack(move || {
        let mut interp = Interp::new();
        let mut echo = None;
        for source in snippets {
            let dc::ReplParse::Complete(script) = dc::parse_repl("repl.doge", source) else {
                panic!("snippet did not parse: {source:?}");
            };
            dc::check_snippet("repl.doge", source, &script, &interp.session_scope())
                .into_result()
                .expect("snippet checks");
            echo = interp
                .eval_snippet(snippet("repl.doge", source, script))
                .expect("runs");
        }
        echo.expect("the last snippet echoes").to_string()
    })
}

const DOG: &str = "many Dog:\n    such speak:\n        return \"woof\"\n    wow\nwow\n";
const SHIBE: &str =
    "many Shibe much Dog:\n    such speak:\n        return super.speak() + \"!\"\n    wow\nwow\n";

#[test]
fn repl_super_resolves_against_the_parent_the_class_was_defined_with() {
    const NEW_DOG: &str = "many Dog:\n    such sit:\n        return 1\n    wow\nwow\n";
    assert_eq!(session(&[DOG, SHIBE, "Shibe().speak()\n"]), "woof!");
    assert_eq!(
        session(&[DOG, SHIBE, NEW_DOG, "Shibe().speak()\n"]),
        "woof!"
    );
}

#[test]
fn repl_super_needs_a_parent_class_still_in_scope() {
    let err = check_after(&[DOG, "such Dog = 1\n"], SHIBE).unwrap_err();
    assert_eq!(err, "Shibe inherits from Dog, which is not a class here");
}

/// Each snippet's outcome in one session: its echo (empty for none), or the
/// first check or runtime error's message.
fn outcomes(snippets: &[&str]) -> Vec<Result<String, String>> {
    let snippets: Vec<String> = snippets.iter().map(|s| s.to_string()).collect();
    on_big_stack(move || {
        let mut interp = Interp::new();
        let mut out = Vec::new();
        for source in &snippets {
            let source = source.as_str();
            let dc::ReplParse::Complete(script) = dc::parse_repl("repl.doge", source) else {
                panic!("snippet did not parse: {source:?}");
            };
            let checked = dc::check_snippet("repl.doge", source, &script, &interp.session_scope())
                .into_result();
            out.push(match checked {
                Err(diags) => Err(diags[0].message.clone()),
                Ok(_) => interp
                    .eval_snippet(snippet("repl.doge", source, script))
                    .map(|echo| echo.map(|value| value.to_string()).unwrap_or_default())
                    .map_err(|err| err.message),
            });
        }
        out
    })
}

fn last_outcome(snippets: &[&str]) -> Result<String, String> {
    outcomes(snippets).pop().expect("at least one snippet")
}

const OLD_A: &str =
    "many A:\n    so K = \"old\"\n    such who:\n        return self.K\n    wow\nwow\n";
const NEW_A: &str = "many A:\n    so K = \"new\"\nwow\n";

#[test]
fn a_redefined_class_leaves_the_old_ones_constants_alone() {
    let a = "such a = A()\n";
    assert_eq!(last_outcome(&[OLD_A, a, NEW_A, "a.K\n"]), Ok("old".into()));
    assert_eq!(
        last_outcome(&[OLD_A, a, NEW_A, "a.who()\n"]),
        Ok("old".into())
    );
    assert_eq!(last_outcome(&[OLD_A, a, NEW_A, "A.K\n"]), Ok("new".into()));
    assert_eq!(
        last_outcome(&[OLD_A, a, NEW_A, "A().K\n"]),
        Ok("new".into())
    );
    let bare = "many A:\n    such x:\n        return 1\n    wow\nwow\n";
    assert_eq!(last_outcome(&[OLD_A, a, bare, "a.K\n"]), Ok("old".into()));
    let parent = "many P:\n    so T = \"p-old\"\nwow\n";
    let child = "many C much P:\nwow\n";
    let new_parent = "many P:\n    so T = \"p-new\"\nwow\n";
    assert_eq!(
        last_outcome(&[parent, child, new_parent, "C.T\n"]),
        Ok("p-old".into())
    );
}

#[test]
fn a_loop_variable_or_error_name_stays_inside_its_block_in_a_session() {
    let read = last_outcome(&["for i in range(3):\n    such y = i\n", "1\n", "i\n"]);
    assert!(read.is_err_and(|err| err.contains("does not know")));
    let write = last_outcome(&["for i in range(3):\n    such y = i\n", "1\n", "i = 7\n"]);
    assert!(write.is_err());
    let handler = last_outcome(&[
        "pls\n    bonk \"x\"\noh no e!\n    such y = 1\n",
        "1\n",
        "e\n",
    ]);
    assert!(handler.is_err());
    assert_eq!(
        last_outcome(&[
            "for i in range(3):\n    such y = i\n",
            "such i = 7\n",
            "1\n",
            "i\n"
        ]),
        Ok("7".into())
    );
}

#[test]
fn a_session_constant_is_one_wherever_and_until_it_is_declared() {
    let nested = last_outcome(&["if true:\n    so Z = 1\n", "Z = 2\n"]);
    assert!(nested.is_err_and(|err| err.contains("constant")));
    assert_eq!(
        last_outcome(&["so K = 1\n", "such K = 3\n", "K = 9\n", "K\n"]),
        Ok("9".into())
    );
    assert_eq!(
        last_outcome(&["so K = 1\n", "so K = 2\n", "K\n"]),
        Ok("2".into())
    );
    let still = last_outcome(&["so K = 1\n", "so K = 2\n", "K = 9\n"]);
    assert!(still.is_err_and(|err| err.contains("constant")));
    let function = last_outcome(&[
        "so K = 1\n",
        "such K:\n    return 1\nwow\n",
        "such K = 2\n",
        "K = 3\n",
    ]);
    assert_eq!(function, Ok(String::new()));
}

#[test]
fn a_class_whose_constants_never_ran_is_forgotten() {
    let failed = "if true:\n    such q = 1 / 0\nmany K:\n    so A = 5\nwow\n";
    let read = last_outcome(&[failed, "K.A\n"]);
    assert!(read.is_err_and(|err| err.contains("does not know")));
    let older = "many K:\n    so A = 1\nwow\n";
    assert_eq!(last_outcome(&[older, failed, "K.A\n"]), Ok("1".into()));
    let no_consts =
        "if true:\n    such q = 1 / 0\nmany J:\n    such f:\n        return 2\n    wow\nwow\n";
    assert_eq!(last_outcome(&[no_consts, "J().f()\n"]), Ok("2".into()));
}
