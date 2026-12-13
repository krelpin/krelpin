mod decl;
mod expr;
mod stmt;

use krelpin_ast::Program;
use krelpin_lexer::{Token, TokenKind};
use krelpin_span::{Diagnostic, Span};

pub fn parse(tokens: &[Token]) -> Result<Program, Vec<Diagnostic>> {
    let mut parser = Parser {
        tokens,
        pos: 0,
        errors: Vec::new(),
    };
    let prog = parser.parse_program();
    if parser.errors.is_empty() {
        Ok(prog)
    } else {
        Err(parser.errors)
    }
}

pub(crate) struct Parser<'a> {
    pub(crate) tokens: &'a [Token],
    pub(crate) pos: usize,
    pub(crate) errors: Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    pub(crate) fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    pub(crate) fn peek_at(&self, offset: usize) -> &Token {
        self.tokens
            .get(self.pos + offset)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    pub(crate) fn advance(&mut self) -> &'a Token {
        let idx = self.pos;
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        self.tokens
            .get(idx)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    pub(crate) fn at(&self, kind: &TokenKind) -> bool {
        &self.peek().kind == kind
    }

    pub(crate) fn eat(&mut self, kind: &TokenKind) -> Option<Span> {
        if self.at(kind) {
            Some(self.advance().span)
        } else {
            None
        }
    }

    pub(crate) fn expect(&mut self, kind: &TokenKind, desc: &str) -> Result<Span, ()> {
        if self.at(kind) {
            Ok(self.advance().span)
        } else {
            let tok = self.peek();
            self.errors.push(Diagnostic::error(
                format!("expected {}, found {}", desc, describe_token(&tok.kind)),
                tok.span,
            ));
            Err(())
        }
    }

    pub(crate) fn expect_semi(&mut self, prev_span: Span) -> Span {
        if let Some(s) = self.eat(&TokenKind::Semi) {
            s
        } else {
            let tok = self.peek();
            let err_span = Span::new(prev_span.end, prev_span.end);
            self.errors.push(
                Diagnostic::error(
                    format!("expected ';', found {}", describe_token(&tok.kind)),
                    err_span,
                )
                .with_note("add ';' at the end of this statement"),
            );
            prev_span
        }
    }

    pub(crate) fn synchronize_stmt(&mut self) {
        while !self.at(&TokenKind::Eof) {
            match self.peek().kind {
                TokenKind::Semi => {
                    self.advance();
                    return;
                }
                TokenKind::RBrace
                | TokenKind::Return
                | TokenKind::If
                | TokenKind::While
                | TokenKind::For
                | TokenKind::Try
                | TokenKind::Throw
                | TokenKind::Break
                | TokenKind::Continue
                | TokenKind::Var
                | TokenKind::Mut => return,
                _ => {
                    self.advance();
                }
            }
        }
    }

    pub(crate) fn synchronize_class_member(&mut self) {
        let mut brace_depth = 0usize;
        while !self.at(&TokenKind::Eof) {
            match self.peek().kind {
                TokenKind::LBrace => {
                    brace_depth += 1;
                    self.advance();
                }
                TokenKind::RBrace => {
                    if brace_depth == 0 {
                        return;
                    }
                    brace_depth -= 1;
                    self.advance();
                    if brace_depth == 0 {
                        return;
                    }
                }
                TokenKind::Semi if brace_depth == 0 => {
                    self.advance();
                    return;
                }
                TokenKind::Public | TokenKind::Private | TokenKind::At if brace_depth == 0 => {
                    return;
                }
                _ => {
                    self.advance();
                }
            }
        }
    }

    fn synchronize_item(&mut self) {
        self.advance();
        while !self.at(&TokenKind::Eof) {
            match self.peek().kind {
                TokenKind::Public
                | TokenKind::Private
                | TokenKind::Class
                | TokenKind::Interface
                | TokenKind::Enum
                | TokenKind::Macro
                | TokenKind::At => return,
                _ => {
                    self.advance();
                }
            }
        }
    }

    pub(crate) fn expect_ident(&mut self, desc: &str) -> Result<(String, Span), ()> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(s) => {
                self.advance();
                Ok((s, tok.span))
            }
            _ => {
                self.errors.push(Diagnostic::error(
                    format!("expected {}, found {}", desc, describe_token(&tok.kind)),
                    tok.span,
                ));
                Err(())
            }
        }
    }

    fn parse_program(&mut self) -> Program {

        let package = if let Some(pkg_span) = self.eat(&TokenKind::Package) {
            let mut segments = Vec::new();
            let mut end = pkg_span;
            if let Ok((first, s)) = self.expect_ident("package name") {
                segments.push(first);
                end = s;
                while self.eat(&TokenKind::Dot).is_some() {
                    if let Ok((seg, s2)) = self.expect_ident("package segment") {
                        segments.push(seg);
                        end = s2;
                    } else {
                        break;
                    }
                }
            }
            let semi = self.expect_semi(end);
            Some(krelpin_ast::PackageDecl {
                segments,
                span: pkg_span.merge(semi),
            })
        } else {
            None
        };

        let mut imports = Vec::new();
        while let Some(imp_span) = self.eat(&TokenKind::Import) {
            let tok = self.peek().clone();
            match tok.kind {
                TokenKind::StringLit(path) => {
                    self.advance();
                    let end = self.expect_semi(tok.span);
                    imports.push(krelpin_ast::ImportDecl {
                        kind: krelpin_ast::ImportKind::File(path),
                        span: imp_span.merge(end),
                    });
                }
                TokenKind::Ident(first) => {
                    self.advance();
                    let mut segments = vec![first];
                    let mut wildcard = false;
                    let mut end = tok.span;
                    while self.eat(&TokenKind::Dot).is_some() {
                        if let Some(star_span) = self.eat(&TokenKind::Star) {
                            wildcard = true;
                            end = star_span;
                            break;
                        }
                        if let Ok((seg, s2)) = self.expect_ident("import path segment") {
                            segments.push(seg);
                            end = s2;
                        } else {
                            break;
                        }
                    }
                    let semi = self.expect_semi(end);
                    imports.push(krelpin_ast::ImportDecl {
                        kind: krelpin_ast::ImportKind::Package { segments, wildcard },
                        span: imp_span.merge(semi),
                    });
                }
                _ => {
                    self.errors.push(Diagnostic::error(
                        "expected package path (e.g. import std.collections.Stack;) or file path (import \"utils.krp\";)",
                        tok.span,
                    ));
                    self.advance();
                }
            }
        }

        let mut items = Vec::new();
        while !self.at(&TokenKind::Eof) {
            match self.parse_item() {
                Ok(item) => items.push(item),
                Err(()) => {
                    self.synchronize_item();
                }
            }
        }
        Program {
            package,
            imports,
            items,
        }
    }
}

pub(crate) fn describe_token(kind: &TokenKind) -> String {
    match kind {
        TokenKind::Public => "'public'".into(),
        TokenKind::Private => "'private'".into(),
        TokenKind::Static => "'static'".into(),
        TokenKind::Class => "'class'".into(),
        TokenKind::Interface => "'interface'".into(),
        TokenKind::Implements => "'implements'".into(),
        TokenKind::Default => "'default'".into(),
        TokenKind::Dyn => "'dyn'".into(),
        TokenKind::Enum => "'enum'".into(),
        TokenKind::Macro => "'macro'".into(),
        TokenKind::Package => "'package'".into(),
        TokenKind::Import => "'import'".into(),
        TokenKind::Mut => "'mut'".into(),
        TokenKind::Move => "'move'".into(),
        TokenKind::Var => "'var'".into(),
        TokenKind::New => "'new'".into(),
        TokenKind::This => "'this'".into(),
        TokenKind::Return => "'return'".into(),
        TokenKind::If => "'if'".into(),
        TokenKind::Else => "'else'".into(),
        TokenKind::While => "'while'".into(),
        TokenKind::For => "'for'".into(),
        TokenKind::Break => "'break'".into(),
        TokenKind::Continue => "'continue'".into(),
        TokenKind::Switch => "'switch'".into(),
        TokenKind::Throws => "'throws'".into(),
        TokenKind::Throw => "'throw'".into(),
        TokenKind::Try => "'try'".into(),
        TokenKind::Catch => "'catch'".into(),
        TokenKind::Finally => "'finally'".into(),
        TokenKind::Unsafe => "'unsafe'".into(),
        TokenKind::Extern => "'extern'".into(),
        TokenKind::Async => "'async'".into(),
        TokenKind::Await => "'await'".into(),
        TokenKind::Const => "'const'".into(),
        TokenKind::As => "'as'".into(),
        TokenKind::True => "'true'".into(),
        TokenKind::False => "'false'".into(),
        TokenKind::Null => "'null'".into(),
        TokenKind::Void => "'void'".into(),
        TokenKind::Ident(s) => format!("'{}'", s),
        TokenKind::IntLit(v) => format!("integer '{}'", v),
        TokenKind::FloatLit(b) => format!("float '{}'", f64::from_bits(*b)),
        TokenKind::StringLit(_) | TokenKind::InterpString(_) => "string literal".into(),
        TokenKind::LParen => "'('".into(),
        TokenKind::RParen => "')'".into(),
        TokenKind::LBrace => "'{'".into(),
        TokenKind::RBrace => "'}'".into(),
        TokenKind::LBracket => "'['".into(),
        TokenKind::RBracket => "']'".into(),
        TokenKind::Comma => "','".into(),
        TokenKind::Semi => "';'".into(),
        TokenKind::Colon => "':'".into(),
        TokenKind::Dot => "'.'".into(),
        TokenKind::At => "'@'".into(),
        TokenKind::SafeDot => "'?.'".into(),
        TokenKind::Question => "'?'".into(),
        TokenKind::Elvis => "'?:'".into(),
        TokenKind::Arrow => "'->'".into(),
        TokenKind::Amp => "'&'".into(),
        TokenKind::Pipe => "'|'".into(),
        TokenKind::Caret => "'^'".into(),
        TokenKind::Tilde => "'~'".into(),
        TokenKind::Shl => "'<<'".into(),
        TokenKind::Plus => "'+'".into(),
        TokenKind::Minus => "'-'".into(),
        TokenKind::Star => "'*'".into(),
        TokenKind::Slash => "'/'".into(),
        TokenKind::Percent => "'%'".into(),
        TokenKind::Bang => "'!'".into(),
        TokenKind::Eq => "'='".into(),
        TokenKind::EqEq => "'=='".into(),
        TokenKind::BangEq => "'!='".into(),
        TokenKind::Lt => "'<'".into(),
        TokenKind::LtEq => "'<='".into(),
        TokenKind::Gt => "'>'".into(),
        TokenKind::GtEq => "'>='".into(),
        TokenKind::PlusEq => "'+='".into(),
        TokenKind::MinusEq => "'-='".into(),
        TokenKind::StarEq => "'*='".into(),
        TokenKind::SlashEq => "'/='".into(),
        TokenKind::PercentEq => "'%='".into(),
        TokenKind::AmpEq => "'&='".into(),
        TokenKind::PipeEq => "'|='".into(),
        TokenKind::CaretEq => "'^='".into(),
        TokenKind::ShlEq => "'<<='".into(),
        TokenKind::ShrEq => "'>>='".into(),
        TokenKind::AmpAmp => "'&&'".into(),
        TokenKind::PipePipe => "'||'".into(),
        TokenKind::PlusPlus => "'++'".into(),
        TokenKind::MinusMinus => "'--'".into(),
        TokenKind::Eof => "end of file".into(),
    }
}
