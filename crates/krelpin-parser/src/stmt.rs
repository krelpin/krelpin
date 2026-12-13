use crate::Parser;
use krelpin_ast::*;
use krelpin_lexer::TokenKind;
use krelpin_span::Diagnostic;

impl<'a> Parser<'a> {
    pub(crate) fn parse_block(&mut self) -> Result<Block, ()> {
        let start = self.expect(&TokenKind::LBrace, "'{'")?;
        let mut stmts = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let before = self.pos;
            match self.parse_stmt() {
                Ok(s) => stmts.push(s),
                Err(()) => {
                    if self.pos == before {
                        self.advance();
                    }
                    self.synchronize_stmt();
                }
            }
        }
        let end = self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(Block {
            stmts,
            span: start.merge(end),
        })
    }

    fn is_typed_var_decl(&self) -> bool {
        let mut idx = self.pos;
        if matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Mut)) {
            idx += 1;
        }
        if matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Var)) {
            return true;
        }
        if matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Amp)) {
            idx += 1;
            if matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Mut)) {
                idx += 1;
            }
        }
        if !matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Ident(_))
        ) {
            return false;
        }
        idx += 1;
        while matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Dot))
            && matches!(
                self.tokens.get(idx + 1).map(|t| &t.kind),
                Some(TokenKind::Ident(_))
            )
        {
            idx += 2;
        }

        if matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Lt)) {
            let mut depth = 0usize;
            while let Some(tok) = self.tokens.get(idx) {
                match tok.kind {
                    TokenKind::Lt => depth += 1,
                    TokenKind::Gt => {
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
            if depth != 0 {
                return false;
            }
        }
        if matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Question)
        ) {
            idx += 1;
        }
        matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Ident(_))
        )
    }

    pub(crate) fn parse_stmt(&mut self) -> Result<Stmt, ()> {
        if self.is_typed_var_decl() {
            let start = self.peek().span;
            let mutable = self.eat(&TokenKind::Mut).is_some();
            let ty = if self.eat(&TokenKind::Var).is_some() {
                None
            } else {
                Some(self.parse_type()?)
            };
            let (name, _) = self.expect_ident("variable name")?;
            self.expect(&TokenKind::Eq, "'='")?;
            let init = self.parse_expr()?;
            let end = self.expect_semi(init.span);
            return Ok(Stmt::VarDecl {
                mutable,
                ty,
                name,
                init,
                span: start.merge(end),
            });
        }

        match self.peek().kind {
            TokenKind::Return => {
                let start = self.advance().span;
                let value = if self.at(&TokenKind::Semi) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                let prev = value.as_ref().map(|e| e.span).unwrap_or(start);
                let end = self.expect_semi(prev);
                Ok(Stmt::Return {
                    value,
                    span: start.merge(end),
                })
            }
            TokenKind::Throw => {
                let start = self.advance().span;
                let value = self.parse_expr()?;
                let end = self.expect_semi(value.span);
                Ok(Stmt::Throw {
                    value,
                    span: start.merge(end),
                })
            }
            TokenKind::Try => {
                let start = self.advance().span;
                let try_block = self.parse_block()?;
                self.expect(&TokenKind::Catch, "'catch'")?;
                self.expect(&TokenKind::LParen, "'('")?;
                let catch_ty = self.parse_type()?;
                let (catch_var, _) = self.expect_ident("catch variable name")?;
                self.expect(&TokenKind::RParen, "')'")?;
                let catch_block = self.parse_block()?;
                let finally_block = if self.eat(&TokenKind::Finally).is_some() {
                    Some(self.parse_block()?)
                } else {
                    None
                };
                let end = finally_block
                    .as_ref()
                    .map(|b| b.span)
                    .unwrap_or(catch_block.span);
                let span = start.merge(end);
                Ok(Stmt::TryCatch {
                    try_block,
                    catch_ty,
                    catch_var,
                    catch_block,
                    finally_block,
                    span,
                })
            }
            TokenKind::Unsafe => {
                let start = self.advance().span;
                let body = self.parse_block()?;
                let span = start.merge(body.span);
                Ok(Stmt::Unsafe { body, span })
            }
            TokenKind::If => {
                let start = self.advance().span;
                self.expect(&TokenKind::LParen, "'('")?;
                let cond = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "')'")?;
                let then_branch = self.parse_block()?;
                let else_branch = if self.eat(&TokenKind::Else).is_some() {
                    if self.at(&TokenKind::If) {
                        let nested = self.parse_stmt()?;
                        let span = match &nested {
                            Stmt::If { span, .. } => *span,
                            _ => then_branch.span,
                        };
                        Some(Block {
                            stmts: vec![nested],
                            span,
                        })
                    } else {
                        Some(self.parse_block()?)
                    }
                } else {
                    None
                };
                let end = else_branch.as_ref().map(|b| b.span).unwrap_or(then_branch.span);
                Ok(Stmt::If {
                    cond,
                    then_branch,
                    else_branch,
                    span: start.merge(end),
                })
            }
            TokenKind::While => {
                let start = self.advance().span;
                self.expect(&TokenKind::LParen, "'('")?;
                let cond = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "')'")?;
                let body = self.parse_block()?;
                let span = start.merge(body.span);
                Ok(Stmt::While { cond, body, span })
            }
            TokenKind::For => {
                let start = self.advance().span;
                self.expect(&TokenKind::LParen, "'('")?;
                if let Some((var_ty, var_name)) = self.try_parse_foreach_header() {
                    let iterable = self.parse_expr()?;
                    self.expect(&TokenKind::RParen, "')'")?;
                    let body = self.parse_block()?;
                    let span = start.merge(body.span);
                    Ok(Stmt::ForEach {
                        var_ty,
                        var_name,
                        iterable,
                        body,
                        span,
                    })
                } else {
                    let init = if self.eat(&TokenKind::Semi).is_some() {
                        None
                    } else {
                        Some(Box::new(self.parse_stmt()?))
                    };
                    let cond = if self.at(&TokenKind::Semi) {
                        None
                    } else {
                        Some(self.parse_expr()?)
                    };
                    self.expect(&TokenKind::Semi, "';'")?;
                    let step = if self.at(&TokenKind::RParen) {
                        None
                    } else {
                        Some(Box::new(self.parse_for_step()?))
                    };
                    self.expect(&TokenKind::RParen, "')'")?;
                    let body = self.parse_block()?;
                    let span = start.merge(body.span);
                    Ok(Stmt::For {
                        init,
                        cond,
                        step,
                        body,
                        span,
                    })
                }
            }
            TokenKind::PlusPlus | TokenKind::MinusMinus => {
                let op_tok = self.advance();
                let op = if op_tok.kind == TokenKind::PlusPlus {
                    AssignOp::AddAssign
                } else {
                    AssignOp::SubAssign
                };
                let expr = self.parse_expr()?;
                let end = self.expect_semi(expr.span);
                let target = self.expr_to_assign_target(expr)?;
                let span = op_tok.span.merge(end);
                Ok(Stmt::Assign {
                    target,
                    op,
                    value: Expr {
                        kind: ExprKind::IntLit(1),
                        span: op_tok.span,
                    },
                    span,
                })
            }
            TokenKind::Break => {
                let start = self.advance().span;
                let end = self.expect_semi(start);
                Ok(Stmt::Break(start.merge(end)))
            }
            TokenKind::Continue => {
                let start = self.advance().span;
                let end = self.expect_semi(start);
                Ok(Stmt::Continue(start.merge(end)))
            }
            TokenKind::LBrace => Ok(Stmt::Block(self.parse_block()?)),
            _ => {

                if let (
                    TokenKind::Ident(target),
                    TokenKind::Dot,
                    TokenKind::Ident(method),
                    TokenKind::LBrace,
                ) = (
                    &self.peek().kind,
                    &self.peek_at(1).kind,
                    &self.peek_at(2).kind,
                    &self.peek_at(3).kind,
                ) {
                    if method == "emit"
                        || method == "emitSibling"
                        || method == "prepend"
                        || method == "append"
                    {
                        let target = target.clone();
                        let method = method.clone();
                        let start = self.advance().span;
                        self.advance();
                        self.advance();
                        let lbrace = self.advance().span;
                        let inner_start = lbrace.end;
                        let mut depth = 1usize;
                        let mut rbrace = lbrace;
                        while !self.at(&TokenKind::Eof) && depth > 0 {
                            let tok = self.advance();
                            match tok.kind {
                                TokenKind::LBrace => depth += 1,
                                TokenKind::RBrace => {
                                    depth -= 1;
                                    if depth == 0 {
                                        rbrace = tok.span;
                                    }
                                }
                                _ => {}
                            }
                        }
                        return Ok(Stmt::EmitBlock {
                            target,
                            method,
                            template_span: krelpin_span::Span::new(inner_start, rbrace.start),
                            span: start.merge(rbrace),
                        });
                    }
                }

                let expr = self.parse_expr()?;
                let assign_op = match self.peek().kind {
                    TokenKind::Eq => Some(AssignOp::Assign),
                    TokenKind::PlusEq => Some(AssignOp::AddAssign),
                    TokenKind::MinusEq => Some(AssignOp::SubAssign),
                    TokenKind::StarEq => Some(AssignOp::MulAssign),
                    TokenKind::SlashEq => Some(AssignOp::DivAssign),
                    TokenKind::PercentEq => Some(AssignOp::ModAssign),
                    TokenKind::AmpEq => Some(AssignOp::BitAndAssign),
                    TokenKind::PipeEq => Some(AssignOp::BitOrAssign),
                    TokenKind::CaretEq => Some(AssignOp::BitXorAssign),
                    TokenKind::ShlEq => Some(AssignOp::ShlAssign),
                    TokenKind::ShrEq => Some(AssignOp::ShrAssign),
                    _ => None,
                };
                if let Some(op) = assign_op {
                    self.advance();
                    let value = self.parse_expr()?;
                    let end = self.expect_semi(value.span);
                    let target = match expr.kind {
                        ExprKind::Ident(name) => AssignTarget::Ident(name, expr.span),
                        ExprKind::FieldAccess { object, field } => AssignTarget::Field {
                            object: *object,
                            field,
                            span: expr.span,
                        },
                        ExprKind::Index { object, index } => AssignTarget::Index {
                            object: *object,
                            index: *index,
                            span: expr.span,
                        },
                        _ => {
                            self.errors
                                .push(Diagnostic::error("invalid assignment target", expr.span));
                            return Err(());
                        }
                    };
                    return Ok(Stmt::Assign {
                        target,
                        op,
                        value,
                        span: expr.span.merge(end),
                    });
                }

                if matches!(self.peek().kind, TokenKind::PlusPlus | TokenKind::MinusMinus) {
                    let op_tok = self.advance();
                    let op = if op_tok.kind == TokenKind::PlusPlus {
                        AssignOp::AddAssign
                    } else {
                        AssignOp::SubAssign
                    };
                    let end = self.expect_semi(op_tok.span);
                    let expr_span = expr.span;
                    let target = self.expr_to_assign_target(expr)?;
                    return Ok(Stmt::Assign {
                        target,
                        op,
                        value: Expr {
                            kind: ExprKind::IntLit(1),
                            span: op_tok.span,
                        },
                        span: expr_span.merge(end),
                    });
                }

                let is_switch = matches!(expr.kind, ExprKind::Switch { .. });
                let end = if is_switch {
                    self.eat(&TokenKind::Semi).unwrap_or(expr.span)
                } else {
                    self.expect_semi(expr.span)
                };
                let span = expr.span.merge(end);
                Ok(Stmt::Expr(expr, span))
            }
        }
    }

    fn try_parse_foreach_header(&mut self) -> Option<(Option<TypeExpr>, String)> {
        let save_pos = self.pos;
        let save_errs = self.errors.len();
        if self.eat(&TokenKind::Var).is_some() {
            if matches!(self.peek().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Colon)
            {
                if let Ok((name, _)) = self.expect_ident("loop variable name") {
                    self.advance();
                    return Some((None, name));
                }
            }
            self.pos = save_pos;
            self.errors.truncate(save_errs);
            return None;
        }
        if let Ok(ty) = self.parse_type() {
            if matches!(self.peek().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Colon)
            {
                if let Ok((name, _)) = self.expect_ident("loop variable name") {
                    self.advance();
                    return Some((Some(ty), name));
                }
            }
        }
        self.pos = save_pos;
        self.errors.truncate(save_errs);
        None
    }

    fn expr_to_assign_target(&mut self, expr: Expr) -> Result<AssignTarget, ()> {
        match expr.kind {
            ExprKind::Ident(name) => Ok(AssignTarget::Ident(name, expr.span)),
            ExprKind::FieldAccess { object, field } => Ok(AssignTarget::Field {
                object: *object,
                field,
                span: expr.span,
            }),
            ExprKind::Index { object, index } => Ok(AssignTarget::Index {
                object: *object,
                index: *index,
                span: expr.span,
            }),
            _ => {
                self.errors
                    .push(Diagnostic::error("invalid assignment target", expr.span));
                Err(())
            }
        }
    }

    fn parse_for_step(&mut self) -> Result<Stmt, ()> {
        if matches!(self.peek().kind, TokenKind::PlusPlus | TokenKind::MinusMinus) {
            let op_tok = self.advance();
            let op = if op_tok.kind == TokenKind::PlusPlus {
                AssignOp::AddAssign
            } else {
                AssignOp::SubAssign
            };
            let expr = self.parse_expr()?;
            let span = op_tok.span.merge(expr.span);
            let target = self.expr_to_assign_target(expr)?;
            return Ok(Stmt::Assign {
                target,
                op,
                value: Expr {
                    kind: ExprKind::IntLit(1),
                    span: op_tok.span,
                },
                span,
            });
        }
        let expr = self.parse_expr()?;
        if matches!(self.peek().kind, TokenKind::PlusPlus | TokenKind::MinusMinus) {
            let op_tok = self.advance();
            let op = if op_tok.kind == TokenKind::PlusPlus {
                AssignOp::AddAssign
            } else {
                AssignOp::SubAssign
            };
            let span = expr.span.merge(op_tok.span);
            let target = self.expr_to_assign_target(expr)?;
            return Ok(Stmt::Assign {
                target,
                op,
                value: Expr {
                    kind: ExprKind::IntLit(1),
                    span: op_tok.span,
                },
                span,
            });
        }
        let assign_op = match self.peek().kind {
            TokenKind::Eq => Some(AssignOp::Assign),
            TokenKind::PlusEq => Some(AssignOp::AddAssign),
            TokenKind::MinusEq => Some(AssignOp::SubAssign),
            TokenKind::StarEq => Some(AssignOp::MulAssign),
            TokenKind::SlashEq => Some(AssignOp::DivAssign),
            TokenKind::PercentEq => Some(AssignOp::ModAssign),
            TokenKind::AmpEq => Some(AssignOp::BitAndAssign),
            TokenKind::PipeEq => Some(AssignOp::BitOrAssign),
            TokenKind::CaretEq => Some(AssignOp::BitXorAssign),
            TokenKind::ShlEq => Some(AssignOp::ShlAssign),
            TokenKind::ShrEq => Some(AssignOp::ShrAssign),
            _ => None,
        };
        if let Some(op) = assign_op {
            self.advance();
            let value = self.parse_expr()?;
            let span = expr.span.merge(value.span);
            let target = match expr.kind {
                ExprKind::Ident(name) => AssignTarget::Ident(name, expr.span),
                ExprKind::FieldAccess { object, field } => AssignTarget::Field {
                    object: *object,
                    field,
                    span: expr.span,
                },
                ExprKind::Index { object, index } => AssignTarget::Index {
                    object: *object,
                    index: *index,
                    span: expr.span,
                },
                _ => {
                    self.errors
                        .push(Diagnostic::error("invalid assignment target", expr.span));
                    return Err(());
                }
            };
            Ok(Stmt::Assign {
                target,
                op,
                value,
                span,
            })
        } else {
            let span = expr.span;
            Ok(Stmt::Expr(expr, span))
        }
    }
}
