// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use crate::span::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Keywords
    Boundary,
    Compose,
    For,
    In,
    NotIn,
    Port,
    State,
    Secret,
    Assume,
    Guarantee,
    Always,
    Noninterference,
    Objective,
    Minimize,
    Maximize,
    And,
    Or,
    Not,
    True,
    False,
    Forall,
    Exists,
    /// `eventually` or `eventually_<bound>` (bound stored in Option<String>)
    Eventually(Option<String>),

    // Identifiers & literals
    Ident(String),
    Number(f64, String),
    Str(String),

    // Punctuation & operators
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Dot,
    Pipe,
    Arrow,    // ->
    FatArrow, // =>
    Iff,      // <=>
    EqEq,     // ==
    Eq,       // =
    BangEq,   // !=
    Bang,     // !
    Lt,       // <
    Le,       // <=
    Gt,       // >
    Ge,       // >=
    Plus,     // +
    Minus,    // -
    Star,     // *
    Slash,    // /

    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    pub byte_start: usize,
    pub byte_end: usize,
}

pub fn lex(file: &str, src: &str) -> Result<Vec<Token>, Diagnostic> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut tokens = Vec::new();

    while i < len {
        let b = bytes[i];
        // Whitespace
        if b.is_ascii_whitespace() {
            if b == b'\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
            i += 1;
            continue;
        }

        // Line comment //
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
                col += 1;
            }
            continue;
        }

        // Block comment /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start_span = Span::point(file, line, col);
            i += 2;
            col += 2;
            let mut closed = false;
            while i + 1 < len {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    col += 2;
                    closed = true;
                    break;
                }
                if bytes[i] == b'\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                i += 1;
            }
            if !closed {
                return Err(Diagnostic::error(
                    "E_LEX_UNTERMINATED_COMMENT",
                    "unterminated block comment",
                    start_span,
                ));
            }
            continue;
        }

        let start_i = i;
        let start_line = line;
        let start_col = col;

        // String literal
        if b == b'"' {
            i += 1;
            col += 1;
            let mut val = String::new();
            let mut closed = false;
            while i < len {
                let ch = src[i..].chars().next().unwrap();
                let ch_len = ch.len_utf8();
                if ch == '"' {
                    i += ch_len;
                    col += 1;
                    closed = true;
                    break;
                } else if ch == '\\' && i + 1 < len {
                    i += 1;
                    col += 1;
                    let esc = src[i..].chars().next().unwrap();
                    let esc_len = esc.len_utf8();
                    match esc {
                        'n' => val.push('\n'),
                        't' => val.push('\t'),
                        'r' => val.push('\r'),
                        '"' => val.push('"'),
                        '\\' => val.push('\\'),
                        other => val.push(other),
                    }
                    i += esc_len;
                    col += 1;
                } else if ch == '\n' {
                    return Err(Diagnostic::error(
                        "E_LEX_UNTERMINATED_STRING",
                        "unterminated string literal",
                        Span::point(file, start_line, start_col),
                    ));
                } else {
                    val.push(ch);
                    i += ch_len;
                    col += 1;
                }
            }
            if !closed {
                return Err(Diagnostic::error(
                    "E_LEX_UNTERMINATED_STRING",
                    "unterminated string literal",
                    Span::point(file, start_line, start_col),
                ));
            }
            tokens.push(Token {
                kind: TokenKind::Str(val),
                span: Span::new(file, start_line, start_col, line, col),
                byte_start: start_i,
                byte_end: i,
            });
            continue;
        }

        // Number literal
        if b.is_ascii_digit() {
            while i < len && bytes[i].is_ascii_digit() {
                i += 1;
                col += 1;
            }
            if i + 1 < len && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                i += 1;
                col += 1;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                    col += 1;
                }
            }
            if i < len && (bytes[i] == b'e' || bytes[i] == b'E') {
                let save_i = i;
                let save_col = col;
                i += 1;
                col += 1;
                if i < len && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                    col += 1;
                }
                if i < len && bytes[i].is_ascii_digit() {
                    while i < len && bytes[i].is_ascii_digit() {
                        i += 1;
                        col += 1;
                    }
                } else {
                    i = save_i;
                    col = save_col;
                }
            }
            let raw = &src[start_i..i];
            let num = raw.parse::<f64>().map_err(|_| {
                Diagnostic::error(
                    "E_LEX_NUMBER",
                    format!("invalid number literal `{}`", raw),
                    Span::new(file, start_line, start_col, line, col),
                )
            })?;
            tokens.push(Token {
                kind: TokenKind::Number(num, raw.to_string()),
                span: Span::new(file, start_line, start_col, line, col),
                byte_start: start_i,
                byte_end: i,
            });
            continue;
        }

        // Identifier / keyword
        if b.is_ascii_alphabetic() || b == b'_' {
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'\'')
            {
                i += 1;
                col += 1;
            }
            let word = &src[start_i..i];
            let kind = match word {
                "boundary" => TokenKind::Boundary,
                "compose" => TokenKind::Compose,
                "for" => TokenKind::For,
                "in" => TokenKind::In,
                "not_in" => TokenKind::NotIn,
                "port" => TokenKind::Port,
                "state" => TokenKind::State,
                "secret" => TokenKind::Secret,
                "assume" => TokenKind::Assume,
                "guarantee" => TokenKind::Guarantee,
                "always" => TokenKind::Always,
                "noninterference" => TokenKind::Noninterference,
                "objective" => TokenKind::Objective,
                "minimize" => TokenKind::Minimize,
                "maximize" => TokenKind::Maximize,
                "and" => TokenKind::And,
                "or" => TokenKind::Or,
                "not" => TokenKind::Not,
                "true" => TokenKind::True,
                "false" => TokenKind::False,
                "forall" => TokenKind::Forall,
                "exists" => TokenKind::Exists,
                "eventually" => TokenKind::Eventually(None),
                other => {
                    if let Some(rest) = other.strip_prefix("eventually_") {
                        TokenKind::Eventually(Some(rest.to_string()))
                    } else {
                        TokenKind::Ident(other.to_string())
                    }
                }
            };
            tokens.push(Token {
                kind,
                span: Span::new(file, start_line, start_col, line, col),
                byte_start: start_i,
                byte_end: i,
            });
            continue;
        }

        // Multi-char operators
        let remaining = &src[i..];
        let matched = if remaining.starts_with("<=>") {
            Some((TokenKind::Iff, 3))
        } else if remaining.starts_with("->") {
            Some((TokenKind::Arrow, 2))
        } else if remaining.starts_with("=>") {
            Some((TokenKind::FatArrow, 2))
        } else if remaining.starts_with("==") {
            Some((TokenKind::EqEq, 2))
        } else if remaining.starts_with("!=") {
            Some((TokenKind::BangEq, 2))
        } else if remaining.starts_with("<=") {
            Some((TokenKind::Le, 2))
        } else if remaining.starts_with(">=") {
            Some((TokenKind::Ge, 2))
        } else {
            match b {
                b'{' => Some((TokenKind::LBrace, 1)),
                b'}' => Some((TokenKind::RBrace, 1)),
                b'(' => Some((TokenKind::LParen, 1)),
                b')' => Some((TokenKind::RParen, 1)),
                b'[' => Some((TokenKind::LBracket, 1)),
                b']' => Some((TokenKind::RBracket, 1)),
                b',' => Some((TokenKind::Comma, 1)),
                b':' => Some((TokenKind::Colon, 1)),
                b'.' => Some((TokenKind::Dot, 1)),
                b'|' => Some((TokenKind::Pipe, 1)),
                b'=' => Some((TokenKind::Eq, 1)),
                b'!' => Some((TokenKind::Bang, 1)),
                b'<' => Some((TokenKind::Lt, 1)),
                b'>' => Some((TokenKind::Gt, 1)),
                b'+' => Some((TokenKind::Plus, 1)),
                b'-' => Some((TokenKind::Minus, 1)),
                b'*' => Some((TokenKind::Star, 1)),
                b'/' => Some((TokenKind::Slash, 1)),
                _ => None,
            }
        };

        if let Some((kind, advance)) = matched {
            i += advance;
            col += advance;
            tokens.push(Token {
                kind,
                span: Span::new(file, start_line, start_col, line, col),
                byte_start: start_i,
                byte_end: i,
            });
            continue;
        }

        let ch = src[i..].chars().next().unwrap();
        return Err(Diagnostic::error(
            "E_LEX_CHAR",
            format!("unexpected character `{}`", ch),
            Span::point(file, start_line, start_col),
        ));
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span::point(file, line, col),
        byte_start: len,
        byte_end: len,
    });
    Ok(tokens)
}
