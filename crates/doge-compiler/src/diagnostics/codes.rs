//! The registry of diagnostic kinds: one stable code and meme headline per kind.
//! A code is never reused or renumbered; `doge explain <code>` and the error
//! index (`crates/doge-compiler/ERROR_INDEX.md`) describe each one.

use super::{Code, Severity};

macro_rules! codes {
    ($($name:ident = $id:literal, $headline:literal;)*) => {
        $(pub const $name: Code = Code {
            id: $id,
            severity: severity_of($id),
            headline: $headline,
        };)*

        /// Every registered code, in registry order.
        pub const ALL: &[Code] = &[$($name),*];
    };
}

/// Retired codes: doge does not raise them. Each keeps its error index entry so `doge
/// explain` still describes it, and is never reused.
pub const RETIRED: &[&str] = &["E0408"];

/// `E…` codes are errors and `W…` codes are warnings.
const fn severity_of(id: &str) -> Severity {
    match id.as_bytes() {
        [b'W', ..] => Severity::Warning,
        _ => Severity::Error,
    }
}

codes! {
    UNKNOWN_CHARACTER = "E0101", "very error. much confuse.";
    TAB_INDENT = "E0102", "very tab. much confuse.";
    INDENT_MISMATCH = "E0103", "very indent. much confuse.";
    UNCLOSED_BRACKET = "E0104", "very open. much bracket.";
    UNTERMINATED_STRING = "E0105", "very string. much unfinished.";
    UNKNOWN_ESCAPE = "E0106", "very escape. much confuse.";
    BAD_HEX_ESCAPE = "E0107", "very hex. much confuse.";
    BAD_UNICODE_ESCAPE = "E0108", "very unicode. much confuse.";
    EMPTY_HOLE = "E0109", "very empty. much hole.";
    UNCLOSED_HOLE = "E0110", "very hole. much open.";
    FLOAT_TOO_BIG = "E0111", "very float. much big.";
    MALFORMED_NUMBER = "E0112", "very number. much confuse.";
    EXPONENT_WITHOUT_DIGITS = "E0113", "very exponent. much empty.";
    LEADING_ZERO = "E0114", "very zero. much lead.";
    MULTILINE_CROWDED = "E0115", "very multiline. much crowded.";
    MULTILINE_DEDENT = "E0116", "very multiline. much dedent.";
    FORMAT_CONFUSED = "E0117", "very format. much confuse.";
    FORMAT_DYNAMIC = "E0118", "very format. much dynamic.";
    FORMAT_PRECISION = "E0119", "very format. much precision.";
    FORMAT_EMPTY = "E0120", "very format. much empty.";
    FORMAT_TOO_WIDE = "E0121", "very format. much wide.";

    UNEXPECTED_TOKEN = "E0201", "very error. much confuse.";
    MISSING_WOW = "E0202", "very incomplete. such missing wow.";
    AFTER_WOW = "E0203", "very extra. much after wow.";
    PYTHON_HABIT = "E0204", "very python. much habit.";
    CHAINED_COMPARISON = "E0205", "very chain. much compare.";
    HALF_TERNARY = "E0206", "very half. much ternary.";
    MISSING_BLOCK = "E0207", "very flat. much empty.";
    NOT_A_TARGET = "E0208", "very target. much confuse.";
    AUGMENTED_MULTI_TARGET = "E0209", "very many. much augment.";
    EXTRA_VALUES = "E0210", "very many. much value.";
    UNPACK_WITHOUT_VALUES = "E0211", "very unpack. much incomplete.";
    NESTED_TOO_DEEP = "E0212", "very deep. much nest.";
    FOREIGN_SYNTAX = "E0213", "very foreign. much syntax.";
    MIXED_BRACES = "E0214", "very braces. much mixed.";
    LAMBDA_STATEMENT = "E0215", "very inline. much statement.";
    LAMBDA_COLON = "E0216", "very much. much colon.";
    FILTER_MISPLACED = "E0217", "very filter. much misplaced.";
    SPREAD_LOST = "E0218", "very spread. much lost.";
    PLS_ALONE = "E0220", "very pls. much alone.";
    ANYWAY_LOST = "E0221", "very anyway. much lost.";
    ANYWAY_COLON = "E0222", "very anyway. much colon.";
    ALIAS_MISSING = "E0223", "very alias. much missing.";

    UNKNOWN_NAME = "E0301", "very unknown. much name.";
    DUPLICATE_NAME = "E0302", "very twice. much name.";
    UNDECLARED_ASSIGN = "E0303", "very undeclared. much assign.";
    CONST_REASSIGN = "E0304", "very const. much fixed.";
    FUNCTION_REASSIGN = "E0305", "very function. much fixed.";
    OBJECT_REASSIGN = "E0306", "very object. much fixed.";
    MODULE_REASSIGN = "E0307", "very module. much fixed.";
    RETURN_OUTSIDE_FUNCTION = "E0308", "very return. much lost.";
    BORK_OUTSIDE_LOOP = "E0309", "very bork. much nowhere.";
    CONTINUE_OUTSIDE_LOOP = "E0310", "very continue. much nowhere.";
    NOT_SET = "E0311", "very unset. much maybe.";
    ANYWAY_ESCAPE = "E0312", "very anyway. much escape.";
    UNREACHABLE_CODE = "W0301", "very unreachable. much skip.";
    UNUSED_VARIABLE = "W0302", "very unused. much lonely.";
    SHADOWS_BUILTIN = "W0303", "very shadow. much builtin.";

    ARITY = "E0401", "very args. much wrong.";
    DEFAULT_ORDER = "E0402", "very order. much default.";
    REST_NOT_LAST = "E0403", "very rest. much greedy.";
    DEFAULT_NOT_LITERAL = "E0404", "very default. much dynamic.";
    KEYWORD_ORDER = "E0405", "very order. much muddle.";
    KEYWORD_REPEAT = "E0406", "very keyword. much repeat.";
    KEYWORD_UNKNOWN = "E0407", "very keyword. much unknown.";
    ISA_NOT_A_CLASS = "E0409", "very isa. much class.";

    PARENT_UNKNOWN = "E0501", "very parent. much unknown.";
    INHERITANCE_CYCLE = "E0502", "very loop. much family.";
    SUPER_OUTSIDE_METHOD = "E0503", "very super. much lost.";
    SUPER_WITHOUT_PARENT = "E0504", "very super. much orphan.";
    SUPER_UNKNOWN_METHOD = "E0505", "very super. much unknown.";
    SUPER_AS_VALUE = "E0506", "very super. much confuse.";
    OBJECT_BODY = "E0507", "very object. much confuse.";
    NESTED_OBJECT = "E0508", "very nested. much object.";
    BONK_CLASS = "E0509", "very bonk. much class.";
    ERROR_READONLY = "E0510", "very error. much readonly.";
    SHOW_PARAMS = "E0511", "very show. much args.";
    EQUALS_PARAMS = "E0512", "very equals. much args.";
    CLASS_CONST_ASSIGN = "E0513", "very constant. much class.";
    CLASS_CONST_UNKNOWN = "E0514", "very constant. much unknown.";
    BONK_PLAIN = "W0501", "very bonk. much plain.";

    IMPORT_UNKNOWN = "E0601", "very import. much unknown.";
    IMPORT_ENTRY = "E0602", "very import. much self.";
    IMPORT_UNREADABLE = "E0603", "very import. much unreadable.";
    IMPORT_SHADOWS_STDLIB = "E0604", "very shadow. much confuse.";
    IMPORT_AMBIGUOUS = "E0605", "very ambiguous. much confuse.";
    IMPORT_CYCLE = "E0606", "very loop. much import.";
    MODULE_LOOSE_STATEMENT = "E0607", "very loose. much module.";
    NESTED_IMPORT = "E0608", "very nested. much import.";
    IMPORT_PATH = "E0609", "very path. much confuse.";
    IMPORT_INTERPOLATED = "E0610", "very import. much confuse.";
    MODULE_UNKNOWN_MEMBER = "E0611", "very module. much unknown.";
    MODULE_MISUSE = "E0612", "very module. much confuse.";
    ALIAS_RESERVED = "E0613", "very alias. much shadow.";
    IMPORT_TWICE = "E0614", "very import. much twice.";
    UNUSED_IMPORT = "W0601", "very import. much unused.";
    DEPRECATED_MEMBER = "W0602", "very old. much deprecated.";

    DICT_REMOVE_DEPRECATED = "W0801", "very old. much deprecated.";

    MANIFEST_INVALID = "E0701", "very manifest. much confuse.";
    DEPENDENCY_UNRESOLVED = "E0702", "very dependency. much missing.";
    DOGE_TOO_OLD = "E0703", "very doge. much old.";
    DOGE_TOO_NEW = "E0704", "very doge. much new.";
    LOCK_STALE = "E0705", "very lock. much stale.";
    GIT_MISSING = "E0706", "very git. much missing.";
    GIT_FAILED = "E0707", "very git. much fail.";
    DEPENDENCY_CACHE_UNWRITABLE = "E0708", "very disk. much sad.";
    DEPENDENCY_CACHE_UNAVAILABLE = "E0709", "very cache. much trouble.";

    FORMATTER_BUG = "E0901", "very bug. much sorry.";
}
