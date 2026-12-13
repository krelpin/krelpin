use crate::{Token, TokenKind};
use krelpin_span::{Diagnostic, Span};

pub fn lex(source: &str) -> Result<Vec<Token>, Vec<Diagnostic>> {
    Scanner::new(source).scan_all()
}

struct Scanner<'a> {
    source: &'a str,
    bytes: &'a [u8],
    pos: usize,
    tokens: Vec<Token>,
    errors: Vec<Diagnostic>,
}

impl<'a> Scanner<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            bytes: source.as_bytes(),
            pos: 0,
            tokens: Vec::new(),
            errors: Vec::new(),
        }
    }

    fn scan_all(mut self) -> Result<Vec<Token>, Vec<Diagnostic>> {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else if b == b'/' && self.peek_next() == Some(b'/') {
                self.skip_line_comment();
            } else if b == b'/' && self.peek_next() == Some(b'*') {
                self.skip_block_comment();
            } else if b == b'"' {
                self.scan_string();
            } else if b == b'\'' {
                self.scan_char();
            } else if b.is_ascii_digit() {
                self.scan_number();
            } else if b.is_ascii_alphabetic() || b == b'_' {
                self.scan_ident_or_keyword();
            } else {
                self.scan_operator();
            }
        }

        let len = self.bytes.len();
        self.tokens.push(Token {
            kind: TokenKind::Eof,
            span: Span::new(len, len),
        });

        if self.errors.is_empty() {
            Ok(self.tokens)
        } else {
            Err(self.errors)
        }
    }

    fn peek_next(&self) -> Option<u8> {
        self.bytes.get(self.pos + 1).copied()
    }

    fn skip_line_comment(&mut self) {
        self.pos += 2;
        while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
            self.pos += 1;
        }
    }

    fn skip_block_comment(&mut self) {
        let start = self.pos;
        self.pos += 2;
        while self.pos + 1 < self.bytes.len() {
            if self.bytes[self.pos] == b'*' && self.bytes[self.pos + 1] == b'/' {
                self.pos += 2;
                return;
            }
            self.pos += 1;
        }
        self.pos = self.bytes.len();
        self.errors.push(Diagnostic::error(
            "unterminated block comment",
            Span::new(start, self.pos),
        ));
    }

    fn scan_string(&mut self) {
        let start = self.pos;
        self.pos += 1;
        let mut val = String::new();
        let mut parts: Vec<crate::InterpPart> = Vec::new();
        let mut has_interp = false;
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            if c == b'"' {
                self.pos += 1;
                if has_interp {
                    if !val.is_empty() {
                        parts.push(crate::InterpPart::Text(val));
                    }
                    self.tokens.push(Token {
                        kind: TokenKind::InterpString(parts),
                        span: Span::new(start, self.pos),
                    });
                } else {
                    self.tokens.push(Token {
                        kind: TokenKind::StringLit(val),
                        span: Span::new(start, self.pos),
                    });
                }
                return;
            }
            if c == b'$' && self.pos + 1 < self.bytes.len() && self.bytes[self.pos + 1] == b'{' {
                has_interp = true;
                if !val.is_empty() {
                    parts.push(crate::InterpPart::Text(std::mem::take(&mut val)));
                }
                self.pos += 2;
                let expr_start = self.pos;
                let mut depth = 1usize;
                let mut in_str = false;
                while self.pos < self.bytes.len() && depth > 0 {
                    let b = self.bytes[self.pos];
                    if in_str {
                        if b == b'\\' && self.pos + 1 < self.bytes.len() {
                            self.pos += 2;
                            continue;
                        }
                        if b == b'"' {
                            in_str = false;
                        }
                        self.pos += 1;
                    } else if b == b'"' {
                        in_str = true;
                        self.pos += 1;
                    } else if b == b'{' {
                        depth += 1;
                        self.pos += 1;
                    } else if b == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                        self.pos += 1;
                    } else {
                        self.pos += 1;
                    }
                }
                if depth != 0 {
                    self.errors.push(Diagnostic::error(
                        "unterminated string interpolation '${...}'",
                        Span::new(expr_start.saturating_sub(2), self.bytes.len()),
                    ));
                    return;
                }
                let expr_end = self.pos;
                self.pos += 1;
                let expr_src = &self.source[expr_start..expr_end];
                match Scanner::new(expr_src).scan_all() {
                    Ok(mut sub_toks) => {
                        for t in &mut sub_toks {
                            t.span = Span::new(t.span.start + expr_start, t.span.end + expr_start);
                        }
                        parts.push(crate::InterpPart::Tokens(sub_toks));
                    }
                    Err(mut errs) => {
                        for e in &mut errs {
                            e.span = Span::new(e.span.start + expr_start, e.span.end + expr_start);
                        }
                        self.errors.extend(errs);
                    }
                }
            } else if c == b'\\' && self.pos + 1 < self.bytes.len() {
                self.pos += 1;
                match self.bytes[self.pos] {
                    b'n' => val.push('\n'),
                    b't' => val.push('\t'),
                    b'r' => val.push('\r'),
                    b'0' => val.push('\0'),
                    b'\'' => val.push('\''),
                    b'"' => val.push('"'),
                    b'\\' => val.push('\\'),
                    b'$' => val.push('$'),
                    b'x' if self.pos + 2 < self.bytes.len() => {
                        let hex = &self.source[self.pos + 1..self.pos + 3];
                        if let Ok(byte) = u8::from_str_radix(hex, 16) {
                            val.push(byte as char);
                            self.pos += 2;
                        } else {
                            self.errors.push(Diagnostic::error(
                                format!("invalid hex escape '\\x{}'", hex),
                                Span::new(self.pos - 1, self.pos + 3),
                            ));
                        }
                    }
                    other => self.errors.push(Diagnostic::error(
                        format!("unknown escape sequence '\\{}'", other as char),
                        Span::new(self.pos - 1, self.pos + 1),
                    )),
                }
                self.pos += 1;
            } else {
                let ch = self.source[self.pos..].chars().next().unwrap();
                val.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        self.errors.push(Diagnostic::error(
            "unterminated string literal",
            Span::new(start, self.bytes.len()),
        ));
    }

    fn scan_char(&mut self) {
        let start = self.pos;
        self.pos += 1;
        if self.pos >= self.bytes.len() {
            self.errors.push(Diagnostic::error(
                "unterminated character literal",
                Span::new(start, self.pos),
            ));
            return;
        }
        let ch_val: i64 = if self.bytes[self.pos] == b'\\' && self.pos + 1 < self.bytes.len() {
            self.pos += 1;
            let v = match self.bytes[self.pos] {
                b'n' => '\n' as i64,
                b't' => '\t' as i64,
                b'r' => '\r' as i64,
                b'0' => 0,
                b'\'' => '\'' as i64,
                b'"' => '"' as i64,
                b'\\' => '\\' as i64,
                other => {
                    self.errors.push(Diagnostic::error(
                        format!("unknown escape sequence '\\{}'", other as char),
                        Span::new(self.pos - 1, self.pos + 1),
                    ));
                    0
                }
            };
            self.pos += 1;
            v
        } else {
            let ch = self.source[self.pos..].chars().next().unwrap();
            self.pos += ch.len_utf8();
            ch as i64
        };
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'\'' {
            self.pos += 1;
            self.tokens.push(Token {
                kind: TokenKind::IntLit(ch_val),
                span: Span::new(start, self.pos),
            });
        } else {
            self.errors.push(Diagnostic::error(
                "unterminated character literal",
                Span::new(start, self.pos),
            ));
        }
    }

    fn scan_number(&mut self) {
        let start = self.pos;
        if self.bytes[self.pos] == b'0' && self.pos + 1 < self.bytes.len() {
            let prefix = self.bytes[self.pos + 1];
            if matches!(prefix, b'x' | b'X' | b'b' | b'B' | b'o' | b'O') {
                let radix = match prefix {
                    b'x' | b'X' => 16,
                    b'b' | b'B' => 2,
                    _ => 8,
                };
                self.pos += 2;
                let digits_start = self.pos;
                while self.pos < self.bytes.len()
                    && (self.bytes[self.pos].is_ascii_alphanumeric() || self.bytes[self.pos] == b'_')
                {
                    self.pos += 1;
                }
                let raw: String = self.source[digits_start..self.pos]
                    .chars()
                    .filter(|&c| c != '_')
                    .collect();
                match i64::from_str_radix(&raw, radix) {
                    Ok(v) => self.tokens.push(Token {
                        kind: TokenKind::IntLit(v),
                        span: Span::new(start, self.pos),
                    }),
                    Err(_) => self.errors.push(Diagnostic::error(
                        "invalid integer literal",
                        Span::new(start, self.pos),
                    )),
                }
                return;
            }
        }

        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'_')
        {
            self.pos += 1;
        }

        let mut is_float = false;
        if self.pos + 1 < self.bytes.len()
            && self.bytes[self.pos] == b'.'
            && self.bytes[self.pos + 1].is_ascii_digit()
        {
            is_float = true;
            self.pos += 1;
            while self.pos < self.bytes.len()
                && (self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'_')
            {
                self.pos += 1;
            }
        }

        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            let mut look = self.pos + 1;
            if look < self.bytes.len() && matches!(self.bytes[look], b'+' | b'-') {
                look += 1;
            }
            if look < self.bytes.len() && self.bytes[look].is_ascii_digit() {
                is_float = true;
                self.pos = look;
                while self.pos < self.bytes.len()
                    && (self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'_')
                {
                    self.pos += 1;
                }
            }
        }

        let raw: String = self.source[start..self.pos]
            .chars()
            .filter(|&c| c != '_')
            .collect();
        if is_float {
            match raw.parse::<f64>() {
                Ok(v) => self.tokens.push(Token {
                    kind: TokenKind::FloatLit(v.to_bits()),
                    span: Span::new(start, self.pos),
                }),
                Err(_) => self.errors.push(Diagnostic::error(
                    "invalid floating-point literal",
                    Span::new(start, self.pos),
                )),
            }
        } else {
            match raw.parse::<i64>() {
                Ok(v) => self.tokens.push(Token {
                    kind: TokenKind::IntLit(v),
                    span: Span::new(start, self.pos),
                }),
                Err(_) => self.errors.push(Diagnostic::error(
                    "invalid integer literal",
                    Span::new(start, self.pos),
                )),
            }
        }
    }

    fn scan_ident_or_keyword(&mut self) {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_alphanumeric() || self.bytes[self.pos] == b'_')
        {
            self.pos += 1;
        }
        let text = &self.source[start..self.pos];
        let kind = match text {
            "public" => TokenKind::Public,
            "private" => TokenKind::Private,
            "static" => TokenKind::Static,
            "class" => TokenKind::Class,
            "interface" => TokenKind::Interface,
            "implements" => TokenKind::Implements,
            "default" => TokenKind::Default,
            "dyn" => TokenKind::Dyn,
            "enum" => TokenKind::Enum,
            "macro" => TokenKind::Macro,
            "package" => TokenKind::Package,
            "import" => TokenKind::Import,
            "mut" => TokenKind::Mut,
            "move" => TokenKind::Move,
            "var" => TokenKind::Var,
            "new" => TokenKind::New,
            "this" => TokenKind::This,
            "return" => TokenKind::Return,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "switch" => TokenKind::Switch,
            "throws" => TokenKind::Throws,
            "throw" => TokenKind::Throw,
            "try" => TokenKind::Try,
            "catch" => TokenKind::Catch,
            "finally" => TokenKind::Finally,
            "unsafe" => TokenKind::Unsafe,
            "extern" => TokenKind::Extern,
            "async" => TokenKind::Async,
            "await" => TokenKind::Await,
            "const" => TokenKind::Const,
            "as" => TokenKind::As,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "null" => TokenKind::Null,
            "void" => TokenKind::Void,
            _ => TokenKind::Ident(text.to_string()),
        };
        self.tokens.push(Token {
            kind,
            span: Span::new(start, self.pos),
        });
    }

    fn scan_operator(&mut self) {
        let start = self.pos;
        let b = self.bytes[self.pos];

        if self.pos + 2 < self.bytes.len() {
            let three = match (b, self.bytes[self.pos + 1], self.bytes[self.pos + 2]) {
                (b'<', b'<', b'=') => Some(TokenKind::ShlEq),
                (b'>', b'>', b'=') => Some(TokenKind::ShrEq),
                _ => None,
            };
            if let Some(kind) = three {
                self.pos += 3;
                self.tokens.push(Token {
                    kind,
                    span: Span::new(start, self.pos),
                });
                return;
            }
        }

        if let Some(next) = self.peek_next() {
            let two = match (b, next) {
                (b'?', b':') => Some(TokenKind::Elvis),
                (b'?', b'.') => Some(TokenKind::SafeDot),
                (b'-', b'>') => Some(TokenKind::Arrow),
                (b'=', b'=') => Some(TokenKind::EqEq),
                (b'!', b'=') => Some(TokenKind::BangEq),
                (b'<', b'=') => Some(TokenKind::LtEq),
                (b'>', b'=') => Some(TokenKind::GtEq),
                (b'<', b'<') => Some(TokenKind::Shl),
                (b'+', b'=') => Some(TokenKind::PlusEq),
                (b'-', b'=') => Some(TokenKind::MinusEq),
                (b'+', b'+') => Some(TokenKind::PlusPlus),
                (b'-', b'-') => Some(TokenKind::MinusMinus),
                (b'*', b'=') => Some(TokenKind::StarEq),
                (b'/', b'=') => Some(TokenKind::SlashEq),
                (b'%', b'=') => Some(TokenKind::PercentEq),
                (b'&', b'=') => Some(TokenKind::AmpEq),
                (b'|', b'=') => Some(TokenKind::PipeEq),
                (b'^', b'=') => Some(TokenKind::CaretEq),
                (b'&', b'&') => Some(TokenKind::AmpAmp),
                (b'|', b'|') => Some(TokenKind::PipePipe),
                _ => None,
            };
            if let Some(kind) = two {
                self.pos += 2;
                self.tokens.push(Token {
                    kind,
                    span: Span::new(start, self.pos),
                });
                return;
            }
        }

        let single = match b {
            b'(' => Some(TokenKind::LParen),
            b')' => Some(TokenKind::RParen),
            b'{' => Some(TokenKind::LBrace),
            b'}' => Some(TokenKind::RBrace),
            b'[' => Some(TokenKind::LBracket),
            b']' => Some(TokenKind::RBracket),
            b',' => Some(TokenKind::Comma),
            b';' => Some(TokenKind::Semi),
            b':' => Some(TokenKind::Colon),
            b'.' => Some(TokenKind::Dot),
            b'@' => Some(TokenKind::At),
            b'?' => Some(TokenKind::Question),
            b'&' => Some(TokenKind::Amp),
            b'|' => Some(TokenKind::Pipe),
            b'^' => Some(TokenKind::Caret),
            b'~' => Some(TokenKind::Tilde),
            b'+' => Some(TokenKind::Plus),
            b'-' => Some(TokenKind::Minus),
            b'*' => Some(TokenKind::Star),
            b'/' => Some(TokenKind::Slash),
            b'%' => Some(TokenKind::Percent),
            b'!' => Some(TokenKind::Bang),
            b'=' => Some(TokenKind::Eq),
            b'<' => Some(TokenKind::Lt),
            b'>' => Some(TokenKind::Gt),
            _ => None,
        };

        if let Some(kind) = single {
            self.pos += 1;
            self.tokens.push(Token {
                kind,
                span: Span::new(start, self.pos),
            });
        } else {
            let ch = self.source[self.pos..].chars().next().unwrap();
            self.pos += ch.len_utf8();
            self.errors.push(Diagnostic::error(
                format!("unexpected character '{}'", ch),
                Span::new(start, self.pos),
            ));
        }
    }
}
