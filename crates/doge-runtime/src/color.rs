//! Whether output to a stream is coloured: the one rule for compile diagnostics,
//! runtime error reports, and `doge`'s own output, in `doge` and in every
//! compiled program. It follows the `NO_COLOR` (no-color.org) and
//! `CLICOLOR`/`CLICOLOR_FORCE` (bixense.com/clicolors) conventions, and treats
//! `TERM=dumb` as a terminal that shows no colour.

use std::ffi::OsString;

pub const NO_COLOR: &str = "NO_COLOR";
pub const CLICOLOR_FORCE: &str = "CLICOLOR_FORCE";
const CLICOLOR: &str = "CLICOLOR";
const TERM: &str = "TERM";
const DUMB_TERMINAL: &str = "dumb";

/// Whether a stream is coloured when nothing (such as `doge --color`) decides
/// for it: never when `NO_COLOR` is set to anything non-empty; always when
/// `CLICOLOR_FORCE` is set to anything but empty or `0`; never when `CLICOLOR`
/// is `0` or `TERM` is `dumb`; otherwise only when the stream is a terminal.
pub fn use_color(stream_is_terminal: bool) -> bool {
    color_choice(stream_is_terminal, |name| std::env::var_os(name))
}

fn color_choice(terminal: bool, var: impl Fn(&str) -> Option<OsString>) -> bool {
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    if set(NO_COLOR).is_some() {
        return false;
    }
    if set(CLICOLOR_FORCE).is_some_and(|value| value != "0") {
        return true;
    }
    if set(CLICOLOR).is_some_and(|value| value == "0")
        || set(TERM).is_some_and(|value| value == DUMB_TERMINAL)
    {
        return false;
    }
    terminal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(terminal: bool, vars: &[(&str, &str)]) -> bool {
        color_choice(terminal, |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        })
    }

    #[test]
    fn a_terminal_is_coloured_unless_a_variable_decides() {
        assert!(choice(true, &[]));
        assert!(!choice(false, &[]));
        assert!(choice(true, &[(TERM, "xterm-256color"), (CLICOLOR, "1")]));
    }

    #[test]
    fn no_color_wins_over_everything() {
        assert!(!choice(true, &[(NO_COLOR, "1")]));
        assert!(!choice(true, &[(NO_COLOR, "1"), (CLICOLOR_FORCE, "1")]));
        assert!(choice(true, &[(NO_COLOR, "")]));
    }

    #[test]
    fn clicolor_force_colours_even_a_pipe_or_a_dumb_terminal() {
        assert!(choice(false, &[(CLICOLOR_FORCE, "1")]));
        assert!(choice(
            true,
            &[(CLICOLOR_FORCE, "1"), (TERM, DUMB_TERMINAL)]
        ));
        assert!(choice(false, &[(CLICOLOR_FORCE, "1"), (CLICOLOR, "0")]));
        assert!(!choice(false, &[(CLICOLOR_FORCE, "0")]));
        assert!(!choice(false, &[(CLICOLOR_FORCE, "")]));
    }

    #[test]
    fn clicolor_zero_and_a_dumb_terminal_turn_colour_off() {
        assert!(!choice(true, &[(CLICOLOR, "0")]));
        assert!(!choice(true, &[(TERM, DUMB_TERMINAL)]));
        assert!(choice(true, &[(CLICOLOR, "")]));
        assert!(!choice(false, &[(CLICOLOR, "1")]));
    }
}
