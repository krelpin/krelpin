use crate::Parser;
use krelpin_ast::*;
use krelpin_lexer::TokenKind;
use krelpin_span::Diagnostic;

impl<'a> Parser<'a> {
    pub(crate) fn parse_expr(&mut self) -> Result<Expr, ()> {
        self.parse_ternary()
    }

    fn parse_ternary(&mut self) -> Result<Expr, ()> {
        let cond = self.parse_elvis()?;
        if self.eat(&TokenKind::Question).is_some() {
            let then_expr = self.parse_expr()?;
            self.expect(&TokenKind::Colon, "':'")?;
            let else_expr = self.parse_ternary()?;
            let span = cond.span.merge(else_expr.span);
            return Ok(Expr {
                kind: ExprKind::Ternary {
                    cond: Box::new(cond),
                    then_expr: Box::new(then_expr),
                    else_expr: Box::new(else_expr),
                },
                span,
            });
        }
        Ok(cond)
    }

    fn parse_elvis(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_or()?;
        while self.eat(&TokenKind::Elvis).is_some() {
            let right = self.parse_or()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Elvis {
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_or(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_and()?;
        while self.eat(&TokenKind::PipePipe).is_some() {
            let right = self.parse_and()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op: BinOp::Or,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_bitor()?;
        while self.eat(&TokenKind::AmpAmp).is_some() {
            let right = self.parse_bitor()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op: BinOp::And,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_bitor(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_bitxor()?;
        while self.eat(&TokenKind::Pipe).is_some() {
            let right = self.parse_bitxor()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op: BinOp::BitOr,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_bitxor(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_bitand()?;
        while self.eat(&TokenKind::Caret).is_some() {
            let right = self.parse_bitand()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op: BinOp::BitXor,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_bitand(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_equality()?;
        while self.eat(&TokenKind::Amp).is_some() {
            let right = self.parse_equality()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op: BinOp::BitAnd,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_equality(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_comparison()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::BangEq => BinOp::Neq,
                _ => break,
            };
            self.advance();
            let right = self.parse_comparison()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_shift()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Lt => BinOp::Lt,
                TokenKind::LtEq => BinOp::Lte,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::GtEq => BinOp::Gte,
                _ => break,
            };
            self.advance();
            let right = self.parse_shift()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_shift(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_term()?;
        loop {
            if self.eat(&TokenKind::Shl).is_some() {
                let right = self.parse_term()?;
                let span = left.span.merge(right.span);
                left = Expr {
                    kind: ExprKind::Binary {
                        op: BinOp::Shl,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    span,
                };
            } else if self.at(&TokenKind::Gt)
                && self.peek_at(1).kind == TokenKind::Gt
                && self.peek().span.end == self.peek_at(1).span.start
            {
                self.advance();
                self.advance();
                let right = self.parse_term()?;
                let span = left.span.merge(right.span);
                left = Expr {
                    kind: ExprKind::Binary {
                        op: BinOp::Shr,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    span,
                };
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_factor()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_factor()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_factor(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_cast()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };
            self.advance();
            let right = self.parse_cast()?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_cast(&mut self) -> Result<Expr, ()> {
        let mut expr = self.parse_unary()?;
        while self.eat(&TokenKind::As).is_some() {
            let ty = self.parse_type()?;
            let span = expr.span.merge(ty.span());
            expr = Expr {
                kind: ExprKind::Cast {
                    expr: Box::new(expr),
                    ty,
                },
                span,
            };
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, ()> {
        if let Some(start) = self.eat(&TokenKind::Await) {
            let inner = self.parse_unary()?;
            let span = start.merge(inner.span);
            return Ok(Expr {
                kind: ExprKind::Await(Box::new(inner)),
                span,
            });
        }
        if let Some(start) = self.eat(&TokenKind::Amp) {
            let mutable = self.eat(&TokenKind::Mut).is_some();
            let expr = self.parse_unary()?;
            let span = start.merge(expr.span);
            return Ok(Expr {
                kind: ExprKind::Borrow {
                    mutable,
                    expr: Box::new(expr),
                },
                span,
            });
        }
        if let Some(start) = self.eat(&TokenKind::Minus) {
            let expr = self.parse_unary()?;
            let span = start.merge(expr.span);
            return Ok(Expr {
                kind: ExprKind::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(expr),
                },
                span,
            });
        }
        if let Some(start) = self.eat(&TokenKind::Bang) {
            let expr = self.parse_unary()?;
            let span = start.merge(expr.span);
            return Ok(Expr {
                kind: ExprKind::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(expr),
                },
                span,
            });
        }
        if let Some(start) = self.eat(&TokenKind::Tilde) {
            let expr = self.parse_unary()?;
            let span = start.merge(expr.span);
            return Ok(Expr {
                kind: ExprKind::Unary {
                    op: UnaryOp::BitNot,
                    expr: Box::new(expr),
                },
                span,
            });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<Expr, ()> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.eat(&TokenKind::SafeDot).is_some() {
                let (field, f_span) = self.expect_ident("field or method name after '?.'")?;
                let span = expr.span.merge(f_span);
                expr = Expr {
                    kind: ExprKind::SafeFieldAccess {
                        object: Box::new(expr),
                        field,
                    },
                    span,
                };
            } else if self.eat(&TokenKind::Dot).is_some() {
                let (field, f_span) = self.expect_ident("field or method name")?;
                let span = expr.span.merge(f_span);
                expr = Expr {
                    kind: ExprKind::FieldAccess {
                        object: Box::new(expr),
                        field,
                    },
                    span,
                };
            } else if self.eat(&TokenKind::LParen).is_some() {
                let mut args = Vec::new();
                while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
                    args.push(self.parse_expr()?);
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                }
                let end = self.expect(&TokenKind::RParen, "')'")?;
                let span = expr.span.merge(end);
                expr = Expr {
                    kind: ExprKind::Call {
                        callee: Box::new(expr),
                        args,
                    },
                    span,
                };
            } else if self.eat(&TokenKind::LBracket).is_some() {
                let index = self.parse_expr()?;
                let end = self.expect(&TokenKind::RBracket, "']'")?;
                let span = expr.span.merge(end);
                expr = Expr {
                    kind: ExprKind::Index {
                        object: Box::new(expr),
                        index: Box::new(index),
                    },
                    span,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ()> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::IntLit(v) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::IntLit(v),
                    span: tok.span,
                })
            }
            TokenKind::FloatLit(bits) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::FloatLit(f64::from_bits(bits)),
                    span: tok.span,
                })
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::BoolLit(true),
                    span: tok.span,
                })
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::BoolLit(false),
                    span: tok.span,
                })
            }
            TokenKind::StringLit(s) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::StringLit(s),
                    span: tok.span,
                })
            }
            TokenKind::InterpString(parts) => {
                self.advance();
                let mut acc: Option<Expr> = None;
                for part in parts {
                    let piece = match part {
                        krelpin_lexer::InterpPart::Text(s) => Expr {
                            kind: ExprKind::StringLit(s),
                            span: tok.span,
                        },
                        krelpin_lexer::InterpPart::Tokens(sub_toks) => {
                            let mut sub_parser = Parser {
                                tokens: &sub_toks,
                                pos: 0,
                                errors: Vec::new(),
                            };
                            let expr = sub_parser.parse_expr();
                            self.errors.extend(sub_parser.errors);
                            expr?
                        }
                    };
                    acc = Some(match acc {
                        None => {
                            if matches!(piece.kind, ExprKind::StringLit(_)) {
                                piece
                            } else {
                                Expr {
                                    kind: ExprKind::Binary {
                                        op: BinOp::Add,
                                        left: Box::new(Expr {
                                            kind: ExprKind::StringLit(String::new()),
                                            span: tok.span,
                                        }),
                                        right: Box::new(piece),
                                    },
                                    span: tok.span,
                                }
                            }
                        }
                        Some(prev) => Expr {
                            kind: ExprKind::Binary {
                                op: BinOp::Add,
                                left: Box::new(prev),
                                right: Box::new(piece),
                            },
                            span: tok.span,
                        },
                    });
                }
                Ok(acc.unwrap_or(Expr {
                    kind: ExprKind::StringLit(String::new()),
                    span: tok.span,
                }))
            }
            TokenKind::LBracket => {
                let start = self.advance().span;
                let mut elems = Vec::new();
                while !self.at(&TokenKind::RBracket) && !self.at(&TokenKind::Eof) {
                    elems.push(self.parse_expr()?);
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                }
                let end = self.expect(&TokenKind::RBracket, "']'")?;
                Ok(Expr {
                    kind: ExprKind::ArrayLit(elems),
                    span: start.merge(end),
                })
            }
            TokenKind::Null => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Null,
                    span: tok.span,
                })
            }
            TokenKind::This => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::This,
                    span: tok.span,
                })
            }
            TokenKind::Ident(s) => {
                self.advance();
                if self.is_generic_type_qualifier() {
                    self.advance();
                    let mut type_args = Vec::new();
                    while !self.at(&TokenKind::Gt) && !self.at(&TokenKind::Eof) {
                        type_args.push(self.parse_type()?);
                        if self.eat(&TokenKind::Comma).is_none() {
                            break;
                        }
                    }
                    let end = self.expect(&TokenKind::Gt, "'>'")?;
                    return Ok(Expr {
                        kind: ExprKind::GenericType { name: s, type_args },
                        span: tok.span.merge(end),
                    });
                }
                Ok(Expr {
                    kind: ExprKind::Ident(s),
                    span: tok.span,
                })
            }
            TokenKind::New => {
                let start = self.advance().span;
                let (mut class_name, _) = self.expect_ident("class name")?;
                while self.at(&TokenKind::Dot)
                    && matches!(self.peek_at(1).kind, TokenKind::Ident(_))
                {
                    self.advance();
                    let (seg, _) = self.expect_ident("nested class name")?;
                    class_name.push('.');
                    class_name.push_str(&seg);
                }
                let mut type_args = Vec::new();
                if self.eat(&TokenKind::Lt).is_some() {
                    while !self.at(&TokenKind::Gt) && !self.at(&TokenKind::Eof) {
                        type_args.push(self.parse_type()?);
                        if self.eat(&TokenKind::Comma).is_none() {
                            break;
                        }
                    }
                    self.expect(&TokenKind::Gt, "'>'")?;
                }
                self.expect(&TokenKind::LParen, "'('")?;
                let mut args = Vec::new();
                while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
                    args.push(self.parse_expr()?);
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                }
                let end = self.expect(&TokenKind::RParen, "')'")?;
                Ok(Expr {
                    kind: ExprKind::New {
                        class_name,
                        type_args,
                        args,
                    },
                    span: start.merge(end),
                })
            }
            TokenKind::Switch => self.parse_switch(),
            TokenKind::LParen => {
                if self.is_lambda_start() {
                    return self.parse_lambda();
                }
                self.advance();
                let inner = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "')'")?;
                Ok(inner)
            }
            _ => {
                self.errors.push(Diagnostic::error(
                    format!(
                        "expected expression, found {}",
                        crate::describe_token(&tok.kind)
                    ),
                    tok.span,
                ));
                Err(())
            }
        }
    }

    fn is_lambda_start(&self) -> bool {
        if !self.at(&TokenKind::LParen) {
            return false;
        }
        let mut idx = self.pos;
        let mut depth = 0usize;
        while let Some(tok) = self.tokens.get(idx) {
            match tok.kind {
                TokenKind::LParen => depth += 1,
                TokenKind::RParen => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        idx += 1;
                        break;
                    }
                }
                TokenKind::Semi | TokenKind::LBrace | TokenKind::Eof => return false,
                _ => {}
            }
            idx += 1;
        }
        depth == 0 && matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Arrow))
    }

    fn parse_lambda(&mut self) -> Result<Expr, ()> {
        let start = self.expect(&TokenKind::LParen, "'('")?;
        let mut params = Vec::new();
        while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
            let is_untyped = matches!(self.peek().kind, TokenKind::Ident(_))
                && matches!(
                    self.peek_at(1).kind,
                    TokenKind::Comma | TokenKind::RParen
                );
            if is_untyped {
                let (pname, _) = self.expect_ident("lambda parameter name")?;
                params.push((None, pname));
            } else {
                let pty = self.parse_type()?;
                let (pname, _) = self.expect_ident("lambda parameter name")?;
                params.push((Some(pty), pname));
            }
            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "')'")?;
        self.expect(&TokenKind::Arrow, "'->'")?;
        let (body, end) = if self.at(&TokenKind::LBrace) {
            let blk = self.parse_block()?;
            let sp = blk.span;
            (LambdaBody::Block(blk), sp)
        } else {
            let e = self.parse_expr()?;
            let sp = e.span;
            (LambdaBody::Expr(Box::new(e)), sp)
        };
        Ok(Expr {
            kind: ExprKind::Lambda { params, body },
            span: start.merge(end),
        })
    }

    fn is_generic_type_qualifier(&self) -> bool {
        if !self.at(&TokenKind::Lt) {
            return false;
        }
        let mut idx = self.pos;
        let mut depth = 0usize;
        while let Some(tok) = self.tokens.get(idx) {
            match &tok.kind {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        idx += 1;
                        break;
                    }
                }
                TokenKind::Ident(_)
                | TokenKind::Void
                | TokenKind::Dyn
                | TokenKind::Amp
                | TokenKind::Mut
                | TokenKind::Question
                | TokenKind::Comma
                | TokenKind::Dot => {}
                _ => return false,
            }
            idx += 1;
        }
        if depth != 0 {
            return false;
        }
        matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Dot))
            && matches!(
                self.tokens.get(idx + 1).map(|t| &t.kind),
                Some(TokenKind::Ident(_))
            )
    }

    fn parse_switch(&mut self) -> Result<Expr, ()> {
        let start = self.expect(&TokenKind::Switch, "'switch'")?;
        self.expect(&TokenKind::LParen, "'('")?;
        let scrutinee = self.parse_expr()?;
        self.expect(&TokenKind::RParen, "')'")?;
        self.expect(&TokenKind::LBrace, "'{'")?;

        let mut arms = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let pattern = self.parse_pattern()?;
            self.expect(&TokenKind::Arrow, "'->'")?;
            let (body, body_span, is_block) = if self.at(&TokenKind::LBrace) {
                let blk = self.parse_block()?;
                let sp = blk.span;
                (SwitchBody::Block(blk), sp, true)
            } else {
                let e = self.parse_expr()?;
                let sp = e.span;
                (SwitchBody::Expr(e), sp, false)
            };
            let arm_span = pattern.span().merge(body_span);
            arms.push(SwitchArm {
                pattern,
                body,
                span: arm_span,
            });
            if self.eat(&TokenKind::Comma).is_none() && !is_block {
                break;
            }
        }
        let end = self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(Expr {
            kind: ExprKind::Switch {
                scrutinee: Box::new(scrutinee),
                arms,
            },
            span: start.merge(end),
        })
    }

    fn parse_pattern(&mut self) -> Result<Pattern, ()> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::IntLit(v) => {
                self.advance();
                return Ok(Pattern::IntLit(v, tok.span));
            }
            TokenKind::Minus => {
                let start = self.advance().span;
                if let TokenKind::IntLit(v) = self.peek().kind {
                    let sp = self.advance().span;
                    return Ok(Pattern::IntLit(-v, start.merge(sp)));
                }
                self.errors.push(Diagnostic::error(
                    "expected integer literal after '-' in switch pattern",
                    self.peek().span,
                ));
                return Err(());
            }
            TokenKind::True => {
                self.advance();
                return Ok(Pattern::BoolLit(true, tok.span));
            }
            TokenKind::False => {
                self.advance();
                return Ok(Pattern::BoolLit(false, tok.span));
            }
            TokenKind::StringLit(s) => {
                self.advance();
                return Ok(Pattern::StringLit(s, tok.span));
            }
            _ => {}
        }
        let (first, first_span) = self.expect_ident("pattern")?;
        if first == "_" {
            return Ok(Pattern::Wildcard(first_span));
        }
        self.expect(&TokenKind::Dot, "'.'")?;
        let (variant, var_span) = self.expect_ident("enum variant name")?;
        if self.eat(&TokenKind::LParen).is_some() {
            let mut bindings = Vec::new();
            while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
                let (b, _) = self.expect_ident("binding name")?;
                bindings.push(b);
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
            }
            let end = self.expect(&TokenKind::RParen, "')'")?;
            Ok(Pattern::EnumTuple {
                enum_name: first,
                variant,
                bindings,
                span: first_span.merge(end),
            })
        } else {
            Ok(Pattern::EnumUnit {
                enum_name: first,
                variant,
                span: first_span.merge(var_span),
            })
        }
    }
}
