use crate::token::TokenKind;

/// Every bare word that lexes to a keyword token, with the token it produces.
/// [`lookup`] and [`keyword_spelling`] both read this, so a keyword's spelling
/// lives in one place. The fused `oh no` is not a bare word, so it is not here.
///
/// Reserved words (`def`/`class`) are lexed as keywords so the parser can answer
/// them with a friendly hint instead of a vague "unexpected identifier".
pub const KEYWORDS: &[(&str, TokenKind)] = &[
    ("pls", TokenKind::Pls),
    ("anyway", TokenKind::Anyway),
    ("bork", TokenKind::Bork),
    ("bonk", TokenKind::Bonk),
    ("bark", TokenKind::Bark),
    ("wow", TokenKind::Wow),
    ("such", TokenKind::Such),
    ("much", TokenKind::Much),
    ("many", TokenKind::Many),
    ("so", TokenKind::So),
    ("aka", TokenKind::Aka),
    ("very", TokenKind::Very),
    ("super", TokenKind::Super),
    ("if", TokenKind::If),
    ("elif", TokenKind::Elif),
    ("else", TokenKind::Else),
    ("for", TokenKind::For),
    ("while", TokenKind::While),
    ("in", TokenKind::In),
    ("return", TokenKind::Return),
    ("continue", TokenKind::Continue),
    ("and", TokenKind::And),
    ("or", TokenKind::Or),
    ("not", TokenKind::Not),
    ("true", TokenKind::True),
    ("false", TokenKind::False),
    ("none", TokenKind::None),
    ("def", TokenKind::Def),
    ("class", TokenKind::Class),
    ("amaze", TokenKind::Amaze),
];

/// Every keyword's bare-word spelling, in table order: the list tools outside the
/// compiler (the repo guards, editor checks) compare against instead of keeping their own.
pub fn keyword_names() -> impl Iterator<Item = &'static str> {
    KEYWORDS.iter().map(|(spelling, _)| *spelling)
}

pub fn lookup(word: &str) -> Option<TokenKind> {
    KEYWORDS
        .iter()
        .find(|(spelling, _)| *spelling == word)
        .map(|(_, kind)| kind.clone())
}

/// The bare-word spelling of a keyword token, for diagnostics. `None` for any
/// token that is not a keyword (operators, literals, the fused `oh no`).
pub fn keyword_spelling(kind: &TokenKind) -> Option<&'static str> {
    KEYWORDS
        .iter()
        .find(|(_, k)| k == kind)
        .map(|(spelling, _)| *spelling)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_words_map_to_keywords() {
        assert!(matches!(lookup("such"), Some(TokenKind::Such)));
        assert!(matches!(lookup("wow"), Some(TokenKind::Wow)));
        assert!(matches!(lookup("bonk"), Some(TokenKind::Bonk)));
        assert!(matches!(lookup("if"), Some(TokenKind::If)));
        assert!(matches!(lookup("def"), Some(TokenKind::Def)));
    }

    #[test]
    fn unknown_words_are_identifiers() {
        assert!(lookup("kabosu").is_none());
        assert!(lookup("greet").is_none());
        // `oh` and `no` are not keywords on their own; the lexer fuses them.
        assert!(lookup("oh").is_none());
        assert!(lookup("no").is_none());
    }
}
