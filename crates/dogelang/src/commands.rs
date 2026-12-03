//! The `doge` command line as data: every command with its operands and options.
//! The argument parser, `doge help`, and the docs guards all read this one table;
//! `crates/doge-guards` includes the file by path, so it depends on nothing.

/// An option such as `--format <text|json>` or `-o <path>`.
pub struct Flag {
    pub long: &'static str,
    pub short: Option<char>,
    /// The value's name in help (`path`); `None` for a switch.
    pub value: Option<&'static str>,
    /// The only values accepted, when the set is closed.
    pub choices: &'static [&'static str],
    pub help: &'static str,
    /// Accepted but left out of help: a debugging aid, documented in CLI.md only.
    pub hidden: bool,
}

/// How many values an operand takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Arity {
    Required,
    Optional,
    Many,
    /// Everything after the operand before it belongs to the script.
    Forwarded,
}

pub struct Operand {
    pub name: &'static str,
    pub arity: Arity,
    pub help: &'static str,
}

/// A word a command takes as its first operand, such as `doge cache clean`.
pub struct Action {
    pub name: &'static str,
    pub help: &'static str,
}

pub struct Command {
    pub name: &'static str,
    pub summary: &'static str,
    pub operands: &'static [Operand],
    pub actions: &'static [Action],
    pub flags: &'static [Flag],
}

const fn switch(long: &'static str, help: &'static str) -> Flag {
    Flag {
        long,
        short: None,
        value: None,
        choices: &[],
        help,
        hidden: false,
    }
}

const fn valued(long: &'static str, value: &'static str, help: &'static str) -> Flag {
    Flag {
        long,
        short: None,
        value: Some(value),
        choices: &[],
        help,
        hidden: false,
    }
}

pub const HELP: Flag = Flag {
    short: Some('h'),
    ..switch("--help", "print help")
};
pub const VERSION: Flag = Flag {
    short: Some('V'),
    ..switch("--version", "print the doge version")
};
pub const COLOR: Flag = Flag {
    choices: &["auto", "always", "never"],
    ..valued(
        "--color",
        "when",
        "when to colour output (default auto: on a terminal, unless NO_COLOR, CLICOLOR=0 or TERM=dumb)",
    )
};
pub const LOCKED: Flag = switch("--locked", "fail instead of changing doge.lock (for CI)");
pub const OUTPUT: Flag = Flag {
    short: Some('o'),
    ..valued(
        "--output",
        "path",
        "write the binary here, or into this directory",
    )
};
pub const TARGET: Flag = valued(
    "--target",
    "triple",
    "build for an installed Rust target (rustup target add <triple>)",
);
pub const FORMAT: Flag = Flag {
    choices: &["text", "json"],
    ..valued(
        "--format",
        "format",
        "how diagnostics print: text on stderr, or json lines on stdout",
    )
};
pub const DENY_WARNINGS: Flag = switch("--deny-warnings", "fail on a warning as on an error");
pub const AST: Flag = Flag {
    hidden: true,
    ..switch("--ast", "print the parsed syntax tree of a clean script")
};
pub const CHECK: Flag = switch(
    "--check",
    "write nothing; exit 1 and list the files that need formatting",
);
pub const DIFF: Flag = switch(
    "--diff",
    "write nothing; print a unified diff and exit 1 if any file needs formatting",
);
pub const FILTER: Flag = valued(
    "--filter",
    "text",
    "run only the tests whose name contains this text",
);
pub const NOCAPTURE: Flag = switch(
    "--nocapture",
    "show every test's output, not only a failing one's",
);
pub const JUNIT: Flag = valued(
    "--junit",
    "file",
    "also write the results as JUnit XML, for CI",
);
pub const NAME: Flag = valued(
    "--name",
    "name",
    "the package name (default: the directory's name)",
);
pub const STDIO: Flag = switch("--stdio", "speak LSP over stdin and stdout (the default)");

/// Accepted by `doge` itself and by every command.
pub const GLOBAL_FLAGS: &[Flag] = &[HELP, COLOR];
/// Accepted by `doge` itself only.
pub const TOP_FLAGS: &[Flag] = &[VERSION];

const SCRIPT: Operand = Operand {
    name: "script.doge",
    arity: Arity::Optional,
    help: "the script, or - for stdin (default: the project's entry)",
};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "new",
        summary: "create a project in a new directory",
        operands: &[Operand {
            name: "name",
            arity: Arity::Required,
            help: "the project and directory name: a letter, then letters, digits, - and _",
        }],
        actions: &[],
        flags: &[],
    },
    Command {
        name: "init",
        summary: "make an existing directory a project, keeping its files",
        operands: &[Operand {
            name: "path",
            arity: Arity::Optional,
            help: "the directory (default: the current one)",
        }],
        actions: &[],
        flags: &[NAME],
    },
    Command {
        name: "bark",
        summary: "compile (cached) and run a script",
        operands: &[
            SCRIPT,
            Operand {
                name: "args",
                arity: Arity::Forwarded,
                help: "passed to the script (env.args()); options go before the script",
            },
        ],
        actions: &[],
        flags: &[LOCKED],
    },
    Command {
        name: "build",
        summary: "compile a script to a native binary",
        operands: &[SCRIPT],
        actions: &[],
        flags: &[LOCKED, OUTPUT, TARGET],
    },
    Command {
        name: "check",
        summary: "check scripts for errors without building them",
        operands: &[Operand {
            name: "paths",
            arity: Arity::Many,
            help: "scripts and directories, or - for stdin (default: the project's entry)",
        }],
        actions: &[],
        flags: &[LOCKED, FORMAT, DENY_WARNINGS, AST],
    },
    Command {
        name: "fmt",
        summary: "format scripts in place",
        operands: &[Operand {
            name: "paths",
            arity: Arity::Many,
            help: "files and directories, or - for stdin (default: the project, else .)",
        }],
        actions: &[],
        flags: &[CHECK, DIFF],
    },
    Command {
        name: "test",
        summary: "run the test functions in test_*.doge files",
        operands: &[Operand {
            name: "paths",
            arity: Arity::Many,
            help: "test files and directories (default: the project, else .)",
        }],
        actions: &[],
        flags: &[LOCKED, FILTER, NOCAPTURE, JUNIT],
    },
    Command {
        name: "update",
        summary: "resolve git dependencies again and rewrite doge.lock",
        operands: &[Operand {
            name: "dependency",
            arity: Arity::Optional,
            help: "only this dependency (default: all of them)",
        }],
        actions: &[],
        flags: &[],
    },
    Command {
        name: "cache",
        summary: "manage the build cache",
        operands: &[Operand {
            name: "action",
            arity: Arity::Required,
            help: "what to do",
        }],
        actions: &[
            Action {
                name: "clean",
                help: "empty the build cache",
            },
            Action {
                name: "dir",
                help: "print where the build cache is",
            },
        ],
        flags: &[],
    },
    Command {
        name: "explain",
        summary: "explain an error code or a runtime error kind",
        operands: &[Operand {
            name: "code",
            arity: Arity::Required,
            help: "a code such as E0301, or a kind such as ValueError",
        }],
        actions: &[],
        flags: &[],
    },
    Command {
        name: "lsp",
        summary: "start the language server for editors",
        operands: &[],
        actions: &[],
        flags: &[STDIO],
    },
    Command {
        name: "repl",
        summary: "start the interactive interpreter",
        operands: &[],
        actions: &[],
        flags: &[],
    },
    Command {
        name: "help",
        summary: "print help for doge or one command",
        operands: &[Operand {
            name: "command",
            arity: Arity::Optional,
            help: "the command to explain",
        }],
        actions: &[],
        flags: &[],
    },
];

/// The command named `name`.
pub fn command(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|command| command.name == name)
}
