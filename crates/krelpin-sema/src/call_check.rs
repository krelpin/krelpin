use crate::checker::TypeChecker;
use crate::hir::*;
use crate::symbols::VariantPayload;
use crate::types::Ty;
use krelpin_ast::*;
use krelpin_span::{Diagnostic, Span};

impl TypeChecker {
    pub(crate) fn check_call(&mut self, callee: &Expr, args: &[Expr], span: Span) -> TypedExpr {
        if let ExprKind::FieldAccess { object, field } = &callee.kind {
            if let ExprKind::Ident(cls) = &object.kind {
                if cls == "Sys" {
                    if !self.in_std {
                        self.errors.push(
                            Diagnostic::error(
                                format!(
                                    "internal 'Sys.{}' intrinsic cannot be called directly from user code",
                                    field
                                ),
                                span,
                            )
                            .with_note(
                                "use the safe 'std', 'alloc', or 'core' library APIs instead",
                            ),
                        );
                        return self.error_call("Sys".to_string(), field.to_string(), span);
                    }
                    return self.check_sys_call(field, args, span);
                }
                if let Some(enum_res) = self.try_check_enum_tuple_call(cls, field, args, span) {
                    return enum_res;
                }
                if let Some(static_res) = self.try_check_static_call(cls, field, args, span) {
                    return static_res;
                }
            }
            return self.check_instance_method_call(object, field, args, span);
        }

        let callee_t = self.check_expr(callee, None, false);
        if let Ty::Fn { params, ret } = callee_t.ty.clone() {
            let expected_params: Vec<(String, Ty)> = params
                .into_iter()
                .enumerate()
                .map(|(i, t)| (format!("arg{}", i), t))
                .collect();
            let typed_args = self.check_call_args(args, &expected_params, span);
            return TypedExpr {
                kind: TypedExprKind::FnCall {
                    callee: Box::new(callee_t),
                    args: typed_args,
                },
                ty: *ret,
                span,
            };
        }

        if callee_t.ty != Ty::Error {
            self.errors.push(Diagnostic::error(
                format!(
                    "cannot call value of type '{}' (expected a function or method)",
                    callee_t.ty
                ),
                span,
            ));
        }
        self.error_call(String::new(), String::new(), span)
    }

    fn try_check_enum_tuple_call(
        &mut self,
        enum_name: &str,
        variant_name: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<TypedExpr> {
        let enum_info = self.symbols.enums.get(enum_name).cloned()?;
        let vinfo = enum_info.find_variant(variant_name).cloned()?;
        let expected_params = match &vinfo.payload {
            VariantPayload::Tuple(fs) => fs.clone(),
            _ => {
                self.errors.push(Diagnostic::error(
                    format!(
                        "enum variant '{}.{}' is not a tuple variant",
                        enum_name, variant_name
                    ),
                    span,
                ));
                Vec::new()
            }
        };
        let typed_args = self.check_call_args(args, &expected_params, span);
        Some(TypedExpr {
            kind: TypedExprKind::EnumTuple {
                enum_name: enum_name.to_string(),
                variant: variant_name.to_string(),
                args: typed_args,
            },
            ty: Ty::Enum(enum_name.to_string()),
            span,
        })
    }

    fn try_check_static_call(
        &mut self,
        cls: &str,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<TypedExpr> {
        if cls == "String" && method == "format" {
            return Some(self.check_string_format(args, span));
        }
        if cls == "String" && method == "fromBytes" {
            return Some(self.check_sys_call("stringFromBytes", args, span));
        }
        if let Some(ext_info) = self.symbols.externs.get(cls).cloned() {
            if let Some(esig) = ext_info.methods.get(method).cloned() {
                if !self.in_unsafe {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "calling extern \"{}\" function '{}.{}' requires an 'unsafe' block",
                            ext_info.abi, cls, method
                        ),
                        span,
                    ));
                }
                let typed_args = self.check_call_args(args, &esig.params, span);
                let param_tys = esig.params.iter().map(|(_, t)| t.clone()).collect();
                return Some(TypedExpr {
                    kind: TypedExprKind::ExternCall {
                        c_symbol: esig.c_symbol,
                        param_tys,
                        args: typed_args,
                        ret_ty: esig.ret_ty.clone(),
                    },
                    ty: esig.ret_ty,
                    span,
                });
            } else {
                self.errors.push(Diagnostic::error(
                    format!("extern class '{}' has no function '{}'", cls, method),
                    span,
                ));
                return Some(self.error_call(cls.to_string(), method.to_string(), span));
            }
        }
        if let Some(enum_info) = self.symbols.enums.get(cls).cloned() {
            if let Some(msig) = enum_info.methods.get(method).cloned() {
                if msig.kind != MethodKind::Static {
                    self.errors.push(Diagnostic::error(
                        format!("method '{}.{}' is not static", cls, method),
                        span,
                    ));
                }
                let typed_args = self.check_call_args(args, &msig.params, span);
                self.verify_throwing_call(&msig.name, msig.throws_ty.as_ref(), span);
                return Some(TypedExpr {
                    kind: TypedExprKind::StaticCall {
                        class_name: cls.to_string(),
                        method_name: method.to_string(),
                        args: typed_args,
                        throws_ty: msig.throws_ty,
                    },
                    ty: msig.ret_ty,
                    span,
                });
            }
        }
        let cls_info = self.symbols.classes.get(cls).cloned()?;
        if let Some(overloads) = cls_info.method_overloads.get(method).cloned() {
            let msig = match self.select_method_overload(cls, method, &overloads, args, span) {
                Some(s) => s,
                None => return Some(self.error_call(cls.to_string(), method.to_string(), span)),
            };
            if msig.vis == Visibility::Private && !self.can_access_private(cls) {
                self.errors.push(Diagnostic::error(
                    format!("cannot call private static method '{}.{}'", cls, method),
                    span,
                ));
            }
            if msig.kind != MethodKind::Static {
                self.errors.push(Diagnostic::error(
                    format!("method '{}.{}' is not static", cls, method),
                    span,
                ));
            }
            let typed_args = self.check_call_args(args, &msig.params, span);
            self.verify_throwing_call(&msig.name, msig.throws_ty.as_ref(), span);
            Some(TypedExpr {
                kind: TypedExprKind::StaticCall {
                    class_name: cls.to_string(),
                    method_name: msig.name,
                    args: typed_args,
                    throws_ty: msig.throws_ty,
                },
                ty: msig.ret_ty,
                span,
            })
        } else if let Some(template) = cls_info.generic_methods.get(method).cloned() {
            Some(self.specialize_generic_static_call(cls, &template, args, span))
        } else {
            self.errors.push(Diagnostic::error(
                format!("class '{}' has no static method '{}'", cls, method),
                span,
            ));
            Some(self.error_call(cls.to_string(), method.to_string(), span))
        }
    }

    fn check_instance_method_call(
        &mut self,
        object: &Expr,
        field: &str,
        args: &[Expr],
        span: Span,
    ) -> TypedExpr {
        let recv_typed = self.check_expr(object, None, false);
        let recv_is_ptr = matches!(recv_typed.ty, Ty::Ref { .. })
            || matches!(recv_typed.kind, TypedExprKind::This { is_ptr: true });

        if field == "unbox" && args.is_empty() {
            if let Ty::Box(inner) = recv_typed.ty.deref_ty().clone() {
                return TypedExpr {
                    kind: TypedExprKind::BoxUnbox {
                        inner_ty: (*inner).clone(),
                        expr: Box::new(recv_typed),
                        was_nullable: false,
                    },
                    ty: *inner,
                    span,
                };
            }
            if let Some(Ty::Box(inner)) = recv_typed.ty.unwrap_nullable().cloned() {
                return TypedExpr {
                    kind: TypedExprKind::BoxUnbox {
                        inner_ty: (*inner).clone(),
                        expr: Box::new(recv_typed),
                        was_nullable: true,
                    },
                    ty: *inner,
                    span,
                };
            }
        }

        if (field == "asRef" || field == "asMut") && args.is_empty() {
            let mutable = field == "asMut";
            let inner_opt = match recv_typed.ty.deref_ty() {
                Ty::Box(inner) => Some((**inner).clone()),
                Ty::Nullable(n) => match n.as_ref() {
                    Ty::Box(inner) => Some((**inner).clone()),
                    _ => None,
                },
                _ => None,
            };
            if let Some(inner) = inner_opt {
                if mutable {
                    self.check_target_mutable(object, span);
                }
                return TypedExpr {
                    kind: TypedExprKind::BoxBorrow {
                        mutable,
                        inner_ty: inner.clone(),
                        expr: Box::new(recv_typed),
                    },
                    ty: Ty::Ref {
                        mutable,
                        inner: Box::new(inner),
                    },
                    span,
                };
            }
        }

        let mut recv_typed = recv_typed;
        if recv_typed.ty.deref_ty().is_integer() {
            match self.try_check_int_method(recv_typed, field, args, span) {
                Ok(res) => return res,
                Err(r) => recv_typed = r,
            }
        }

        if recv_typed.ty.deref_ty().is_float() {
            match self.try_check_float_method(recv_typed, field, args, span) {
                Ok(res) => return res,
                Err(r) => recv_typed = r,
            }
        }

        if recv_typed.ty.deref_ty() == &Ty::String {
            match self.try_check_string_method(object, recv_typed, field, args, span) {
                Ok(res) => return res,
                Err(r) => recv_typed = r,
            }
        }

        if let Ty::Vec(inner_ty) = recv_typed.ty.deref_ty().clone() {
            match self.try_check_vec_method(object, recv_typed, *inner_ty, field, args, span) {
                Ok(res) => return res,
                Err(r) => recv_typed = r,
            }
        }

        if let Ty::Map(key_ty, val_ty) = recv_typed.ty.deref_ty().clone() {
            match self.try_check_map_method(object, recv_typed, *key_ty, *val_ty, field, args, span)
            {
                Ok(res) => return res,
                Err(r) => recv_typed = r,
            }
        }

        if let Ty::Set(inner_ty) = recv_typed.ty.deref_ty().clone() {
            match self.try_check_set_method(object, recv_typed, *inner_ty, field, args, span) {
                Ok(res) => return res,
                Err(r) => recv_typed = r,
            }
        }

        if let Ty::Dyn(iface_name) = recv_typed.ty.deref_ty().clone() {
            let im = self
                .symbols
                .interfaces
                .get(&iface_name)
                .and_then(|i| i.find_method(field))
                .cloned();
            let Some(im) = im else {
                self.errors.push(Diagnostic::error(
                    format!("interface '{}' has no method '{}'", iface_name, field),
                    span,
                ));
                return self.error_call(iface_name, field.to_string(), span);
            };
            if im.sig.kind == MethodKind::MutBorrow {
                self.check_target_mutable(object, span);
            }
            let typed_args = self.check_call_args(args, &im.sig.params, span);
            self.verify_throwing_call(&im.sig.name, im.sig.throws_ty.as_ref(), span);
            return TypedExpr {
                kind: TypedExprKind::DynMethodCall {
                    interface_name: iface_name,
                    method_name: field.to_string(),
                    kind: im.sig.kind,
                    receiver: Box::new(recv_typed),
                    args: typed_args,
                    throws_ty: im.sig.throws_ty,
                },
                ty: im.sig.ret_ty,
                span,
            };
        }

        let (owner_name, msig) = match recv_typed.ty.deref_ty() {
            Ty::Class(n) => {
                let overloads = self
                    .symbols
                    .classes
                    .get(n)
                    .and_then(|c| c.method_overloads.get(field))
                    .cloned();
                let sig = match overloads {
                    Some(list) => match self.select_method_overload(n, field, &list, args, span) {
                        Some(s) => Some(s),
                        None => return self.error_call(n.clone(), field.to_string(), span),
                    },
                    None => None,
                };
                (n.clone(), sig)
            }
            Ty::Enum(n) => {
                let sig = self
                    .symbols
                    .enums
                    .get(n)
                    .and_then(|e| e.methods.get(field))
                    .cloned();
                (n.clone(), sig)
            }
            Ty::Error => return self.error_call(String::new(), field.to_string(), span),
            other => {
                self.errors.push(Diagnostic::error(
                    format!("type '{}' has no method '{}'", other, field),
                    span,
                ));
                return self.error_call(String::new(), field.to_string(), span);
            }
        };

        let cls_name = owner_name;
        let Some(msig) = msig else {
            self.errors.push(Diagnostic::error(
                format!("type '{}' has no method '{}'", cls_name, field),
                span,
            ));
            return self.error_call(cls_name, field.to_string(), span);
        };

        if msig.vis == Visibility::Private && !self.can_access_private(&cls_name) {
            self.errors.push(Diagnostic::error(
                format!("cannot call private method '{}.{}'", cls_name, field),
                span,
            ));
        }

        match msig.kind {
            MethodKind::MutBorrow => self.check_target_mutable(object, span),
            MethodKind::Move => {
                if matches!(recv_typed.ty, Ty::Ref { .. }) {
                    self.errors.push(Diagnostic::error(
                        format!("cannot call 'move' method '{}' through a reference", field),
                        span,
                    ));
                }
            }
            MethodKind::Static => {
                self.errors.push(Diagnostic::error(
                    format!(
                        "static method '{}' should be called as '{}.{}()'",
                        field, cls_name, field
                    ),
                    span,
                ));
            }
            MethodKind::Borrow => {}
        }

        let typed_args = self.check_call_args(args, &msig.params, span);
        self.verify_throwing_call(&msig.name, msig.throws_ty.as_ref(), span);
        TypedExpr {
            kind: TypedExprKind::MethodCall {
                class_name: cls_name,
                method_name: msig.name,
                kind: msig.kind,
                receiver: Box::new(recv_typed),
                receiver_is_ptr: recv_is_ptr,
                args: typed_args,
                throws_ty: msig.throws_ty,
            },
            ty: msig.ret_ty,
            span,
        }
    }

    pub(crate) fn verify_throwing_call(
        &mut self,
        method_name: &str,
        throws_ty: Option<&Ty>,
        span: Span,
    ) {
        let Some(err_ty) = throws_ty else {
            return;
        };
        let handler_ty = self
            .active_catch_ty
            .as_ref()
            .or(self.current_throws_ty.as_ref());
        match handler_ty {
            Some(h) if h == err_ty || *h == Ty::Error || *err_ty == Ty::Error => {}
            Some(h) => {
                self.errors.push(Diagnostic::error(
                    format!(
                        "method '{}' throws '{}', which does not match enclosing handler/throws type '{}'",
                        method_name, err_ty, h
                    ),
                    span,
                ));
            }
            None => {
                self.errors.push(
                    Diagnostic::error(
                        format!(
                            "unhandled call to throwing method '{}' (throws '{}')",
                            method_name, err_ty
                        ),
                        span,
                    )
                    .with_note(format!(
                        "handle with 'try {{ ... }} catch ({} err)' or add 'throws {}' to the enclosing method",
                        err_ty, err_ty
                    )),
                );
            }
        }
    }

    pub(crate) fn check_call_args(
        &mut self,
        args: &[Expr],
        expected: &[(String, Ty)],
        span: Span,
    ) -> Vec<TypedExpr> {
        if args.len() != expected.len() {
            self.errors.push(Diagnostic::error(
                format!(
                    "expected {} argument(s), found {}",
                    expected.len(),
                    args.len()
                ),
                span,
            ));
        }
        let mut out = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            let exp_ty = expected.get(i).map(|(_, t)| t);
            let consume = exp_ty
                .map(|t| !matches!(t, Ty::Ref { .. }))
                .unwrap_or(true);
            let typed = self.check_expr(arg, exp_ty, consume);
            let typed = if let Some(exp) = exp_ty {
                self.coerce_to(typed, exp, arg.span)
            } else {
                typed
            };
            out.push(typed);
        }
        out
    }

    pub(crate) fn check_string_format(&mut self, args: &[Expr], span: Span) -> TypedExpr {
        let Some(first) = args.first() else {
            self.errors.push(Diagnostic::error(
                "String.format requires a format string literal as its first argument",
                span,
            ));
            return TypedExpr {
                kind: TypedExprKind::StringLit(String::new()),
                ty: Ty::String,
                span,
            };
        };
        let template = match &first.kind {
            ExprKind::StringLit(s) => s.clone(),
            _ => {
                self.errors.push(Diagnostic::error(
                    "first argument to String.format must be a string literal",
                    first.span,
                ));
                return TypedExpr {
                    kind: TypedExprKind::StringLit(String::new()),
                    ty: Ty::String,
                    span,
                };
            }
        };

        let mut parts: Vec<String> = Vec::new();
        let mut cur = String::new();
        let chars: Vec<char> = template.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            match chars[i] {
                '{' => {
                    if i + 1 < chars.len() && chars[i + 1] == '{' {
                        cur.push('{');
                        i += 2;
                    } else if i + 1 < chars.len() && chars[i + 1] == '}' {
                        parts.push(std::mem::take(&mut cur));
                        i += 2;
                    } else {
                        self.errors.push(Diagnostic::error(
                            "unmatched '{' in String.format template (use '{{' for literal '{' or '{}' for placeholder)",
                            first.span,
                        ));
                        i += 1;
                    }
                }
                '}' => {
                    if i + 1 < chars.len() && chars[i + 1] == '}' {
                        cur.push('}');
                        i += 2;
                    } else {
                        self.errors.push(Diagnostic::error(
                            "unmatched '}' in String.format template (use '}}' for literal '}')",
                            first.span,
                        ));
                        i += 1;
                    }
                }
                c => {
                    cur.push(c);
                    i += 1;
                }
            }
        }
        parts.push(cur);

        let placeholder_count = parts.len() - 1;
        let value_args = &args[1..];
        if value_args.len() != placeholder_count {
            self.errors.push(Diagnostic::error(
                format!(
                    "String.format expected {} argument(s) for '{{}}' placeholder(s), found {}",
                    placeholder_count,
                    value_args.len()
                ),
                span,
            ));
        }

        let mut typed_vals: Vec<TypedExpr> = Vec::with_capacity(value_args.len());
        for a in value_args {
            let t = self.check_expr(a, None, false);
            typed_vals.push(self.coerce_to_string_for_concat(t));
        }

        let mut acc: Option<TypedExpr> = if !parts[0].is_empty() || placeholder_count == 0 {
            Some(TypedExpr {
                kind: TypedExprKind::StringLit(parts[0].clone()),
                ty: Ty::String,
                span,
            })
        } else {
            None
        };

        for (idx, val) in typed_vals.into_iter().take(placeholder_count).enumerate() {
            acc = match acc {
                None => Some(TypedExpr {
                    kind: TypedExprKind::StringConcat {
                        left: Box::new(TypedExpr {
                            kind: TypedExprKind::StringLit(String::new()),
                            ty: Ty::String,
                            span,
                        }),
                        right: Box::new(val),
                    },
                    ty: Ty::String,
                    span,
                }),
                Some(prev) => Some(TypedExpr {
                    kind: TypedExprKind::StringConcat {
                        left: Box::new(prev),
                        right: Box::new(val),
                    },
                    ty: Ty::String,
                    span,
                }),
            };
            let lit = &parts[idx + 1];
            if !lit.is_empty() {
                let lit_expr = TypedExpr {
                    kind: TypedExprKind::StringLit(lit.clone()),
                    ty: Ty::String,
                    span,
                };
                acc = match acc {
                    None => Some(lit_expr),
                    Some(prev) => Some(TypedExpr {
                        kind: TypedExprKind::StringConcat {
                            left: Box::new(prev),
                            right: Box::new(lit_expr),
                        },
                        ty: Ty::String,
                        span,
                    }),
                };
            }
        }

        acc.unwrap_or_else(|| TypedExpr {
            kind: TypedExprKind::StringLit(String::new()),
            ty: Ty::String,
            span,
        })
    }

    fn select_method_overload(
        &mut self,
        cls: &str,
        method: &str,
        overloads: &[crate::symbols::MethodSig],
        args: &[Expr],
        span: Span,
    ) -> Option<crate::symbols::MethodSig> {
        if overloads.len() == 1 {
            return Some(overloads[0].clone());
        }
        let arity_matches: Vec<&crate::symbols::MethodSig> = overloads
            .iter()
            .filter(|m| m.params.len() == args.len())
            .collect();
        if arity_matches.len() == 1 {
            return Some(arity_matches[0].clone());
        }
        if arity_matches.len() > 1 {
            let arg_tys: Vec<Ty> = args
                .iter()
                .map(|a| {
                    let prev_len = self.errors.len();
                    let t = self.check_expr(a, None, false).ty;
                    self.errors.truncate(prev_len);
                    t
                })
                .collect();
            if let Some(exact) = arity_matches.iter().find(|sig| {
                sig.params
                    .iter()
                    .zip(arg_tys.iter())
                    .all(|((_, pty), aty)| pty == aty)
            }) {
                return Some((*exact).clone());
            }
            if let Some(compat) = arity_matches.iter().find(|sig| {
                sig.params.iter().zip(arg_tys.iter()).all(|((_, pty), aty)| {
                    pty == aty
                        || aty.can_widen_to(pty)
                        || (*aty == Ty::Null && pty.is_nullable())
                        || pty.unwrap_nullable() == Some(aty)
                        || matches!(pty, Ty::Ref { inner, .. } if **inner == *aty)
                })
            }) {
                return Some((*compat).clone());
            }
            return Some(arity_matches[0].clone());
        }
        let avail: Vec<String> = overloads
            .iter()
            .map(|m| m.params.len().to_string())
            .collect();
        self.errors.push(Diagnostic::error(
            format!(
                "no overload of '{}.{}' takes {} argument(s) (available arities: {})",
                cls,
                method,
                args.len(),
                avail.join(", ")
            ),
            span,
        ));
        None
    }

    pub(crate) fn error_call(&self, class_name: String, method_name: String, span: Span) -> TypedExpr {
        TypedExpr {
            kind: TypedExprKind::StaticCall {
                class_name,
                method_name,
                args: Vec::new(),
                throws_ty: None,
            },
            ty: Ty::Error,
            span,
        }
    }
}
