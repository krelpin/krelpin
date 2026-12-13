use crate::Parser;
use krelpin_ast::*;
use krelpin_lexer::TokenKind;
use krelpin_span::{Diagnostic, Span};

impl<'a> Parser<'a> {
    pub(crate) fn parse_visibility(&mut self) -> (Visibility, Option<Span>) {
        if let Some(s) = self.eat(&TokenKind::Public) {
            (Visibility::Public, Some(s))
        } else if let Some(s) = self.eat(&TokenKind::Private) {
            (Visibility::Private, Some(s))
        } else {
            (Visibility::Private, None)
        }
    }

    pub(crate) fn parse_annotations(&mut self) -> Result<Vec<Annotation>, ()> {
        let mut anns = Vec::new();
        while let Some(at_span) = self.eat(&TokenKind::At) {
            let (name, name_span) = self.expect_ident("annotation macro name")?;
            let mut args = Vec::new();
            let mut end = name_span;
            if self.eat(&TokenKind::LParen).is_some() {
                while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
                    args.push(self.parse_expr()?);
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                }
                end = self.expect(&TokenKind::RParen, "')'")?;
            }
            anns.push(Annotation {
                name,
                args,
                span: at_span.merge(end),
            });
        }
        Ok(anns)
    }

    pub(crate) fn parse_item(&mut self) -> Result<Item, ()> {
        let annotations = self.parse_annotations()?;
        let (vis, vis_span) = self.parse_visibility();
        match self.peek().kind {
            TokenKind::Class => Ok(Item::Class(self.parse_class(annotations, vis, vis_span)?)),
            TokenKind::Interface => Ok(Item::Interface(self.parse_interface(vis, vis_span)?)),
            TokenKind::Enum => Ok(Item::Enum(self.parse_enum(annotations, vis, vis_span)?)),
            TokenKind::Macro => Ok(Item::Macro(self.parse_macro(vis, vis_span)?)),
            TokenKind::Extern => Ok(Item::Extern(self.parse_extern(annotations, vis, vis_span)?)),
            _ => {
                let tok = self.peek();
                self.errors.push(Diagnostic::error(
                    "top-level declarations must be 'class', 'interface', 'enum', 'macro', or 'extern'",
                    tok.span,
                ));
                Err(())
            }
        }
    }

    fn parse_extern(
        &mut self,
        annotations: Vec<Annotation>,
        vis: Visibility,
        vis_span: Option<Span>,
    ) -> Result<ExternBlock, ()> {
        let kw_span = self.expect(&TokenKind::Extern, "'extern'")?;
        let start = vis_span.unwrap_or(kw_span);
        let abi = if let TokenKind::StringLit(s) = self.peek().kind.clone() {
            self.advance();
            s
        } else {
            "C".to_string()
        };
        self.expect(&TokenKind::Class, "'class'")?;
        let (name, _) = self.expect_ident("extern class name")?;
        self.expect(&TokenKind::LBrace, "'{'")?;

        let mut methods = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let m_anns = self.parse_annotations()?;
            let (m_vis, m_vis_span) = self.parse_visibility();
            let _ = self.eat(&TokenKind::Static);
            let ret_ty = self.parse_type()?;
            let (m_name, _) = self.expect_ident("extern function name")?;
            let params = self.parse_params()?;
            let semi = self.expect(&TokenKind::Semi, "';'")?;
            let m_start = m_vis_span.unwrap_or_else(|| ret_ty.span());
            methods.push(ExternMethod {
                annotations: m_anns,
                vis: m_vis,
                ret_ty,
                name: m_name,
                params,
                span: m_start.merge(semi),
            });
        }
        let end = self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(ExternBlock {
            annotations,
            vis,
            abi,
            name,
            methods,
            span: start.merge(end),
        })
    }

    fn parse_macro(&mut self, vis: Visibility, vis_span: Option<Span>) -> Result<MacroDecl, ()> {
        let kw_span = self.expect(&TokenKind::Macro, "'macro'")?;
        let start = vis_span.unwrap_or(kw_span);
        self.expect(&TokenKind::At, "'@'")?;
        let (name, _) = self.expect_ident("macro name")?;
        self.expect(&TokenKind::LBrace, "'{'")?;

        let mut fields = Vec::new();
        let mut constructors = Vec::new();
        let mut hooks = Vec::new();

        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let (m_vis, m_vis_span) = self.parse_visibility();

            if let TokenKind::Ident(ref id) = self.peek().kind {
                if id == &name && self.peek_at(1).kind == TokenKind::LParen {
                    let (ctor_name, ctor_span) = self.expect_ident("macro constructor name")?;
                    let params = self.parse_params()?;
                    let body = self.parse_block()?;
                    let span = m_vis_span.unwrap_or(ctor_span).merge(body.span);
                    constructors.push(ConstructorDecl {
                        annotations: Vec::new(),
                        vis: m_vis,
                        name: ctor_name,
                        params,
                        body,
                        span,
                    });
                    continue;
                }
            }

            let (kind, qual_span) = if let Some(s) = self.eat(&TokenKind::Static) {
                (MethodKind::Static, Some(s))
            } else if let Some(s) = self.eat(&TokenKind::Mut) {
                (MethodKind::MutBorrow, Some(s))
            } else if let Some(s) = self.eat(&TokenKind::Move) {
                (MethodKind::Move, Some(s))
            } else {
                (MethodKind::Borrow, None)
            };

            let ty = self.parse_type()?;
            let (member_name, name_span) = self.expect_ident("macro field or hook name")?;
            let member_start = m_vis_span.or(qual_span).unwrap_or_else(|| ty.span());

            if self.at(&TokenKind::LParen) {
                let params = self.parse_params()?;
                let body = self.parse_block()?;
                hooks.push(MethodDecl {
                    annotations: Vec::new(),
                    vis: m_vis,
                    kind,
                    is_async: false,
                    ret_ty: ty,
                    name: member_name,
                    type_params: Vec::new(),
                    params,
                    throws_ty: None,
                    body,
                    span: member_start.merge(name_span),
                });
            } else {
                let semi = self.expect(&TokenKind::Semi, "';'")?;
                fields.push(FieldDecl {
                    annotations: Vec::new(),
                    vis: m_vis,
                    ty,
                    name: member_name,
                    default_init: None,
                    span: member_start.merge(semi),
                });
            }
        }

        let end = self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(MacroDecl {
            vis,
            name,
            fields,
            constructors,
            hooks,
            span: start.merge(end),
        })
    }

    fn parse_interface(
        &mut self,
        vis: Visibility,
        vis_span: Option<Span>,
    ) -> Result<InterfaceDecl, ()> {
        let kw_span = self.expect(&TokenKind::Interface, "'interface'")?;
        let start = vis_span.unwrap_or(kw_span);
        let (name, _) = self.expect_ident("interface name")?;
        let type_params = self.parse_generic_params()?;
        self.expect(&TokenKind::LBrace, "'{'")?;

        let mut methods = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let is_default = self.eat(&TokenKind::Default).is_some();
            let (kind, qual_span) = if let Some(s) = self.eat(&TokenKind::Mut) {
                (MethodKind::MutBorrow, Some(s))
            } else if let Some(s) = self.eat(&TokenKind::Move) {
                (MethodKind::Move, Some(s))
            } else {
                (MethodKind::Borrow, None)
            };
            let ret_ty = self.parse_type()?;
            let (mname, name_span) = self.expect_ident("interface method name")?;
            let params = self.parse_params()?;
            let throws_ty = if self.eat(&TokenKind::Throws).is_some() {
                Some(self.parse_type()?)
            } else {
                None
            };
            let (default_body, end_span) = if is_default || self.at(&TokenKind::LBrace) {
                let body = self.parse_block()?;
                let end = body.span;
                (Some(body), end)
            } else {
                let semi = self.expect(&TokenKind::Semi, "';'")?;
                (None, semi)
            };
            let mstart = qual_span.unwrap_or_else(|| ret_ty.span());
            methods.push(InterfaceMethod {
                kind,
                ret_ty,
                name: mname,
                params,
                throws_ty,
                default_body,
                span: mstart.merge(name_span).merge(end_span),
            });
        }

        let end = self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(InterfaceDecl {
            vis,
            name,
            type_params,
            methods,
            span: start.merge(end),
        })
    }

    fn parse_generic_params(&mut self) -> Result<Vec<GenericParam>, ()> {
        if self.eat(&TokenKind::Lt).is_none() {
            return Ok(Vec::new());
        }
        let mut params = Vec::new();
        while !self.at(&TokenKind::Gt) && !self.at(&TokenKind::Eof) {
            let (name, span) = self.expect_ident("generic type parameter")?;
            let mut bounds = Vec::new();
            let mut end = span;
            if self.eat(&TokenKind::Colon).is_some() {
                loop {
                    let (b, bspan) = self.expect_ident("interface bound")?;
                    bounds.push(b);
                    end = bspan;
                    if self.eat(&TokenKind::Amp).is_none() {
                        break;
                    }
                }
            }
            params.push(GenericParam {
                name,
                bounds,
                span: span.merge(end),
            });
            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
        }
        self.expect(&TokenKind::Gt, "'>'")?;
        Ok(params)
    }

    fn parse_class(
        &mut self,
        annotations: Vec<Annotation>,
        vis: Visibility,
        vis_span: Option<Span>,
    ) -> Result<ClassDecl, ()> {
        let kw_span = self.expect(&TokenKind::Class, "'class'")?;
        let start = vis_span.unwrap_or(kw_span);
        let (name, _) = self.expect_ident("class name")?;
        let type_params = self.parse_generic_params()?;
        let mut implements = Vec::new();
        if self.eat(&TokenKind::Implements).is_some() {
            loop {
                let itype = self.parse_type()?;
                implements.push(itype);
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
            }
        }
        self.expect(&TokenKind::LBrace, "'{'")?;

        let mut fields = Vec::new();
        let mut static_fields = Vec::new();
        let mut constructors = Vec::new();
        let mut methods = Vec::new();
        let mut nested_classes = Vec::new();

        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let before = self.pos;
            if self
                .parse_class_member(
                    &name,
                    &mut fields,
                    &mut static_fields,
                    &mut constructors,
                    &mut methods,
                    &mut nested_classes,
                )
                .is_err()
            {
                if self.pos == before {
                    self.advance();
                }
                self.synchronize_class_member();
            }
        }

        let end = self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(ClassDecl {
            annotations,
            vis,
            name,
            type_params,
            implements,
            fields,
            static_fields,
            constructors,
            methods,
            nested_classes,
            is_std: false,
            span: start.merge(end),
        })
    }

    fn parse_class_member(
        &mut self,
        class_name: &str,
        fields: &mut Vec<FieldDecl>,
        static_fields: &mut Vec<StaticFieldDecl>,
        constructors: &mut Vec<ConstructorDecl>,
        methods: &mut Vec<MethodDecl>,
        nested_classes: &mut Vec<ClassDecl>,
    ) -> Result<(), ()> {
        let member_anns = self.parse_annotations()?;
        let (m_vis, m_vis_span) = self.parse_visibility();

        if self.at(&TokenKind::Class)
            || (self.at(&TokenKind::Static) && self.peek_at(1).kind == TokenKind::Class)
        {
            let static_span = self.eat(&TokenKind::Static);
            let nested = self.parse_class(member_anns, m_vis, m_vis_span.or(static_span))?;
            nested_classes.push(nested);
            return Ok(());
        }

        if let TokenKind::Ident(ref id) = self.peek().kind {
            if id == class_name && self.peek_at(1).kind == TokenKind::LParen {
                let (ctor_name, ctor_span) = self.expect_ident("constructor name")?;
                let params = self.parse_params()?;
                let body = self.parse_block()?;
                let span = m_vis_span.unwrap_or(ctor_span).merge(body.span);
                constructors.push(ConstructorDecl {
                    annotations: member_anns,
                    vis: m_vis,
                    name: ctor_name,
                    params,
                    body,
                    span,
                });
                return Ok(());
            }
        }

        let (kind, qual_span, static_mut) = if let Some(s) = self.eat(&TokenKind::Static) {
            let is_mut = if self.eat(&TokenKind::Mut).is_some() {
                true
            } else {
                let _ = self.eat(&TokenKind::Const);
                false
            };
            (MethodKind::Static, Some(s), is_mut)
        } else if let Some(s) = self.eat(&TokenKind::Mut) {
            (MethodKind::MutBorrow, Some(s), false)
        } else if let Some(s) = self.eat(&TokenKind::Move) {
            (MethodKind::Move, Some(s), false)
        } else {
            (MethodKind::Borrow, None, false)
        };

        let async_span = self.eat(&TokenKind::Async);
        let is_async = async_span.is_some();

        if matches!(self.peek().kind, TokenKind::Ident(ref id) if id == "final")
            && matches!(
                self.peek_at(1).kind,
                TokenKind::Ident(_) | TokenKind::Amp | TokenKind::Dyn
            )
        {
            let fspan = self.advance().span;
            self.errors.push(
                Diagnostic::error(
                    "'final' is not a keyword in Krelpin; fields and variables are immutable by default",
                    fspan,
                )
                .with_note("remove 'final' (use 'mut' only when mutability is needed)"),
            );
        }

        let ty = self.parse_type()?;
        let (member_name, name_span) = self.expect_ident("field or method name")?;
        let member_start = m_vis_span
            .or(qual_span)
            .or(async_span)
            .unwrap_or_else(|| ty.span());

        let type_params = if self.at(&TokenKind::Lt) {
            self.parse_generic_params()?
        } else {
            Vec::new()
        };

        if self.at(&TokenKind::LParen) {
            let params = self.parse_params()?;
            let throws_ty = if self.eat(&TokenKind::Throws).is_some() {
                Some(self.parse_type()?)
            } else {
                None
            };
            let body = self.parse_block()?;
            methods.push(MethodDecl {
                annotations: member_anns,
                vis: m_vis,
                kind,
                is_async,
                ret_ty: ty,
                name: member_name,
                type_params,
                params,
                throws_ty,
                body,
                span: member_start.merge(name_span),
            });
        } else if kind == MethodKind::Static && self.eat(&TokenKind::Eq).is_some() {
            let init = self.parse_expr()?;
            let semi = self.expect_semi(init.span);
            static_fields.push(StaticFieldDecl {
                annotations: member_anns,
                vis: m_vis,
                mutable: static_mut,
                ty,
                name: member_name,
                init,
                span: member_start.merge(semi),
            });
        } else {
            if kind != MethodKind::Borrow {
                self.errors.push(Diagnostic::error(
                    "fields cannot have 'mut' or 'move' qualifiers (static fields require '= <initializer>')",
                    member_start,
                ));
                return Err(());
            }
            let default_init = if self.eat(&TokenKind::Eq).is_some() {
                Some(self.parse_expr()?)
            } else {
                None
            };
            let semi = self.expect_semi(name_span);
            fields.push(FieldDecl {
                annotations: member_anns,
                vis: m_vis,
                ty,
                name: member_name,
                default_init,
                span: member_start.merge(semi),
            });
        }
        Ok(())
    }

    fn parse_enum(
        &mut self,
        annotations: Vec<Annotation>,
        vis: Visibility,
        vis_span: Option<Span>,
    ) -> Result<EnumDecl, ()> {
        let kw_span = self.expect(&TokenKind::Enum, "'enum'")?;
        let start = vis_span.unwrap_or(kw_span);
        let (name, _) = self.expect_ident("enum name")?;
        let type_params = self.parse_generic_params()?;
        self.expect(&TokenKind::LBrace, "'{'")?;

        let mut variants = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Semi) && !self.at(&TokenKind::Eof)
        {
            let (v_name, v_span) = self.expect_ident("enum variant name")?;
            let (kind, end_span) = if self.eat(&TokenKind::LParen).is_some() {
                let mut fields = Vec::new();
                while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
                    let ty = self.parse_type()?;
                    let (fname, _) = self.expect_ident("variant field name")?;
                    fields.push((ty, fname));
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                }
                let end = self.expect(&TokenKind::RParen, "')'")?;
                (VariantKind::Tuple(fields), end)
            } else {
                (VariantKind::Unit, v_span)
            };

            variants.push(EnumVariant {
                name: v_name,
                kind,
                span: v_span.merge(end_span),
            });

            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
        }

        let mut methods = Vec::new();
        if self.eat(&TokenKind::Semi).is_some() {
            while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
                let member_anns = self.parse_annotations()?;
                let (m_vis, m_vis_span) = self.parse_visibility();
                let (kind, qual_span) = if let Some(s) = self.eat(&TokenKind::Static) {
                    (MethodKind::Static, Some(s))
                } else if let Some(s) = self.eat(&TokenKind::Mut) {
                    (MethodKind::MutBorrow, Some(s))
                } else if let Some(s) = self.eat(&TokenKind::Move) {
                    (MethodKind::Move, Some(s))
                } else {
                    (MethodKind::Borrow, None)
                };
                let ret_ty = self.parse_type()?;
                let (mname, name_span) = self.expect_ident("enum method name")?;
                let type_params = if self.at(&TokenKind::Lt) {
                    self.parse_generic_params()?
                } else {
                    Vec::new()
                };
                let params = self.parse_params()?;
                let throws_ty = if self.eat(&TokenKind::Throws).is_some() {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                let body = self.parse_block()?;
                let mstart = m_vis_span.or(qual_span).unwrap_or_else(|| ret_ty.span());
                methods.push(MethodDecl {
                    annotations: member_anns,
                    vis: m_vis,
                    kind,
                    is_async: false,
                    ret_ty,
                    name: mname,
                    type_params,
                    params,
                    throws_ty,
                    body,
                    span: mstart.merge(name_span),
                });
            }
        }

        let end = self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(EnumDecl {
            annotations,
            vis,
            name,
            type_params,
            variants,
            methods,
            is_std: false,
            span: start.merge(end),
        })
    }

    pub(crate) fn parse_params(&mut self) -> Result<Vec<Param>, ()> {
        self.expect(&TokenKind::LParen, "'('")?;
        let mut params = Vec::new();
        while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
            let ty = self.parse_type()?;
            let (name, name_span) = self.expect_ident("parameter name")?;
            let span = ty.span().merge(name_span);
            params.push(Param { ty, name, span });
            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "')'")?;
        Ok(params)
    }

    pub(crate) fn parse_type(&mut self) -> Result<TypeExpr, ()> {
        if let Some(amp_span) = self.eat(&TokenKind::Amp) {
            let mutable = self.eat(&TokenKind::Mut).is_some();
            let inner = self.parse_type()?;
            let span = amp_span.merge(inner.span());
            return Ok(TypeExpr::Ref {
                mutable,
                inner: Box::new(inner),
                span,
            });
        }

        let mut ty = if let Some(s) = self.eat(&TokenKind::Void) {
            TypeExpr::Void(s)
        } else if let Some(dyn_span) = self.eat(&TokenKind::Dyn) {
            let (iname, ispan) = self.expect_ident("interface name after 'dyn'")?;
            let mut end = ispan;
            let mut args = Vec::new();
            if self.eat(&TokenKind::Lt).is_some() {
                while !self.at(&TokenKind::Gt) && !self.at(&TokenKind::Eof) {
                    args.push(self.parse_type()?);
                    if self.eat(&TokenKind::Comma).is_none() {
                        break;
                    }
                }
                end = self.expect(&TokenKind::Gt, "'>'")?;
            }
            TypeExpr::Dyn(iname, args, dyn_span.merge(end))
        } else {
            let (mut name, mut span) = self.expect_ident("type name")?;
            while self.at(&TokenKind::Dot)
                && matches!(self.peek_at(1).kind, TokenKind::Ident(_))
            {
                self.advance();
                let (seg, seg_span) = self.expect_ident("nested type name")?;
                name.push('.');
                name.push_str(&seg);
                span = span.merge(seg_span);
            }
            if self.eat(&TokenKind::Lt).is_some() {
                if name == "Fn" && self.at(&TokenKind::LParen) {
                    self.advance();
                    let mut params = Vec::new();
                    while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
                        params.push(self.parse_type()?);
                        if self.eat(&TokenKind::Comma).is_none() {
                            break;
                        }
                    }
                    self.expect(&TokenKind::RParen, "')'")?;
                    self.expect(&TokenKind::Arrow, "'->'")?;
                    let ret = self.parse_type()?;
                    let end = self.expect(&TokenKind::Gt, "'>'")?;
                    TypeExpr::Fn {
                        params,
                        ret: Box::new(ret),
                        span: span.merge(end),
                    }
                } else {
                    let mut args = Vec::new();
                    while !self.at(&TokenKind::Gt) && !self.at(&TokenKind::Eof) {
                        args.push(self.parse_type()?);
                        if self.eat(&TokenKind::Comma).is_none() {
                            break;
                        }
                    }
                    let end = self.expect(&TokenKind::Gt, "'>'")?;
                    TypeExpr::Generic {
                        name,
                        args,
                        span: span.merge(end),
                    }
                }
            } else {
                TypeExpr::Named(name, span)
            }
        };

        if let Some(q_span) = self.eat(&TokenKind::Question) {
            let span = ty.span().merge(q_span);
            ty = TypeExpr::Nullable(Box::new(ty), span);
        }

        Ok(ty)
    }
}
