use crate::checker::TypeChecker;
use crate::hir::*;
use crate::symbols::VariantPayload;
use crate::types::Ty;
use krelpin_ast::*;
use krelpin_span::{Diagnostic, Span};

impl TypeChecker {
    pub(crate) fn check_expr(&mut self, expr: &Expr, expected: Option<&Ty>, consume: bool) -> TypedExpr {
        let span = expr.span;
        match &expr.kind {
            ExprKind::IntLit(v) => {
                let target = expected
                    .and_then(|e| e.unwrap_nullable())
                    .or(expected);
                let ty = match target {
                    Some(Ty::Byte) if (0..=255).contains(v) => Ty::Byte,
                    Some(Ty::Char) if (0..=0x10FFFF).contains(v) => Ty::Char,
                    Some(Ty::Long) => Ty::Long,
                    Some(Ty::Int) if *v >= i32::MIN as i64 && *v <= i32::MAX as i64 => Ty::Int,
                    _ if *v < i32::MIN as i64 || *v > i32::MAX as i64 => Ty::Long,
                    _ => Ty::Int,
                };
                TypedExpr {
                    kind: TypedExprKind::IntLit(*v),
                    ty,
                    span,
                }
            }
            ExprKind::FloatLit(v) => {
                let target = expected
                    .and_then(|e| e.unwrap_nullable())
                    .or(expected);
                let ty = match target {
                    Some(Ty::Float32) => Ty::Float32,
                    _ => Ty::Float,
                };
                TypedExpr {
                    kind: TypedExprKind::FloatLit(*v),
                    ty,
                    span,
                }
            }
            ExprKind::BoolLit(v) => TypedExpr {
                kind: TypedExprKind::BoolLit(*v),
                ty: Ty::Bool,
                span,
            },
            ExprKind::StringLit(s) => TypedExpr {
                kind: TypedExprKind::StringLit(s.clone()),
                ty: Ty::String,
                span,
            },
            ExprKind::Null => TypedExpr {
                kind: TypedExprKind::Null,
                ty: expected
                    .cloned()
                    .filter(|t| t.is_nullable())
                    .unwrap_or(Ty::Null),
                span,
            },
            ExprKind::This => self.check_this(span),
            ExprKind::Ident(name) => {
                let _ = consume;
                match self.scopes.lookup_with_depth(name).map(|(b, d)| (b.clone(), d)) {
                    Some((b, depth)) => {
                        self.scopes.mark_used(name);
                        for (base_depth, caps) in &mut self.capture_stack {
                            if depth < *base_depth && !caps.iter().any(|(n, _)| n == name) {
                                caps.push((name.clone(), b.ty.clone()));
                            }
                        }
                        TypedExpr {
                            kind: TypedExprKind::Local(name.clone()),
                            ty: b.ty,
                            span,
                        }
                    }
                    None => {
                        self.errors.push(Diagnostic::error(
                            format!("undefined variable '{}'", name),
                            span,
                        ));
                        TypedExpr {
                            kind: TypedExprKind::Local(name.clone()),
                            ty: Ty::Error,
                            span,
                        }
                    }
                }
            }
            ExprKind::New {
                class_name,
                type_args,
                args,
            } => self.check_new(class_name, type_args, args, span),
            ExprKind::FieldAccess { object, field } => self.check_field_access(object, field, span),
            ExprKind::SafeFieldAccess { object, field } => {
                self.check_safe_field_access(object, field, span)
            }
            ExprKind::Call { callee, args } => self.check_call(callee, args, span),
            ExprKind::Switch { scrutinee, arms } => {
                self.check_switch(scrutinee, arms, expected, span)
            }
            ExprKind::Borrow {
                mutable,
                expr: inner,
            } => self.check_borrow(*mutable, inner, span),
            ExprKind::Unary { op, expr: inner } => self.check_unary(*op, inner, expected, span),
            ExprKind::Binary { op, left, right } => self.check_binary(*op, left, right, span),
            ExprKind::Elvis { left, right } => self.check_elvis(left, right, span),
            ExprKind::Ternary {
                cond,
                then_expr,
                else_expr,
            } => self.check_ternary(cond, then_expr, else_expr, expected, span),
            ExprKind::Cast { expr: inner, ty } => self.check_cast(inner, ty, span),
            ExprKind::Index { object, index } => self.check_index(object, index, span),
            ExprKind::ArrayLit(elems) => self.check_array_lit(elems, expected, span),
            ExprKind::GenericType { name, .. } => {
                self.errors.push(Diagnostic::error(
                    format!("generic type '{}' cannot be used directly as a value", name),
                    span,
                ));
                TypedExpr {
                    kind: TypedExprKind::Null,
                    ty: Ty::Error,
                    span,
                }
            }
            ExprKind::Lambda { params, body } => self.check_lambda(params, body, expected, span),
            ExprKind::Await(inner) => self.check_await(inner, span),
        }
    }

    fn check_await(&mut self, inner: &Expr, span: Span) -> TypedExpr {
        if !self.in_async {
            self.errors.push(Diagnostic::error(
                "'await' can only be used inside an 'async' method",
                span,
            ));
        }
        let inner_t = self.check_expr(inner, None, true);
        let fut_ty = inner_t.ty.clone();
        let poll_sig = match fut_ty.deref_ty() {
            Ty::Class(cls) => self
                .symbols
                .classes
                .get(cls)
                .and_then(|c| c.methods.get("poll"))
                .cloned(),
            Ty::Dyn(iface) => self
                .symbols
                .interfaces
                .get(iface)
                .and_then(|i| i.find_method("poll"))
                .map(|m| m.sig.clone()),
            _ => None,
        };
        let Some(psig) = poll_sig else {
            if fut_ty != Ty::Error {
                self.errors.push(Diagnostic::error(
                    format!(
                        "'await' requires a type implementing 'Future<T>' with a 'poll()' method, found '{}'",
                        fut_ty
                    ),
                    span,
                ));
            }
            return TypedExpr {
                kind: TypedExprKind::Null,
                ty: Ty::Error,
                span,
            };
        };
        let Ty::Enum(poll_enum_name) = psig.ret_ty else {
            self.errors.push(Diagnostic::error(
                format!("'poll()' must return 'Poll<T>', found '{}'", psig.ret_ty),
                span,
            ));
            return TypedExpr {
                kind: TypedExprKind::Null,
                ty: Ty::Error,
                span,
            };
        };
        let ready_ty = self
            .symbols
            .enums
            .get(&poll_enum_name)
            .and_then(|e| e.find_variant("Ready"))
            .and_then(|v| match &v.payload {
                VariantPayload::Tuple(fs) => fs.first().map(|(_, t)| t.clone()),
                VariantPayload::Unit => Some(Ty::Void),
            })
            .unwrap_or(Ty::Error);
        TypedExpr {
            kind: TypedExprKind::Await {
                future: Box::new(inner_t),
                fut_ty,
                poll_enum_name,
                ready_ty: ready_ty.clone(),
            },
            ty: ready_ty,
            span,
        }
    }

    fn check_this(&mut self, span: Span) -> TypedExpr {
        let Some(owner_ty) = self.current_owner.clone() else {
            self.errors
                .push(Diagnostic::error("'this' used outside a class or enum", span));
            return TypedExpr {
                kind: TypedExprKind::This { is_ptr: false },
                ty: Ty::Error,
                span,
            };
        };
        if self.current_method_kind == Some(MethodKind::Static) {
            self.errors.push(Diagnostic::error(
                "'this' cannot be used inside a 'static' method",
                span,
            ));
        }
        let is_ptr = matches!(
            self.current_method_kind,
            Some(MethodKind::Borrow | MethodKind::MutBorrow)
        );
        TypedExpr {
            kind: TypedExprKind::This { is_ptr },
            ty: owner_ty,
            span,
        }
    }

    fn check_new(
        &mut self,
        class_name: &str,
        type_args: &[TypeExpr],
        args: &[Expr],
        span: Span,
    ) -> TypedExpr {
        if class_name == "Box" {
            if args.len() != 1 {
                self.errors.push(Diagnostic::error(
                    "new Box(value) expects exactly 1 argument",
                    span,
                ));
                return TypedExpr {
                    kind: TypedExprKind::Null,
                    ty: Ty::Error,
                    span,
                };
            }
            let explicit_inner = type_args
                .first()
                .map(|t| self.symbols.resolve_type(t, &mut self.errors));
            let val_t = self.check_expr(&args[0], explicit_inner.as_ref(), true);
            let inner_ty = explicit_inner.unwrap_or_else(|| val_t.ty.clone());
            let val_t = self.coerce_to(val_t, &inner_ty, args[0].span);
            return TypedExpr {
                kind: TypedExprKind::BoxNew {
                    inner_ty: inner_ty.clone(),
                    value: Box::new(val_t),
                },
                ty: Ty::Box(Box::new(inner_ty)),
                span,
            };
        }

        if class_name == "Vec" {
            if !args.is_empty() {
                self.errors
                    .push(Diagnostic::error("new Vec<T>() expects 0 arguments", span));
            }
            if type_args.len() != 1 {
                self.errors.push(Diagnostic::error(
                    "new Vec<T>() requires exactly 1 type argument",
                    span,
                ));
                return TypedExpr {
                    kind: TypedExprKind::VecNew { inner_ty: Ty::Error },
                    ty: Ty::Error,
                    span,
                };
            }
            let inner_ty = self.symbols.resolve_type(&type_args[0], &mut self.errors);
            return TypedExpr {
                kind: TypedExprKind::VecNew {
                    inner_ty: inner_ty.clone(),
                },
                ty: Ty::Vec(Box::new(inner_ty)),
                span,
            };
        }

        if class_name == "HashMap" {
            if !args.is_empty() {
                self.errors.push(Diagnostic::error(
                    "new HashMap<K, V>() expects 0 arguments",
                    span,
                ));
            }
            if type_args.len() != 2 {
                self.errors.push(Diagnostic::error(
                    "new HashMap<K, V>() requires exactly 2 type arguments",
                    span,
                ));
                return TypedExpr {
                    kind: TypedExprKind::MapNew {
                        key_ty: Ty::Error,
                        val_ty: Ty::Error,
                    },
                    ty: Ty::Error,
                    span,
                };
            }
            let key_ty = self.symbols.resolve_type(&type_args[0], &mut self.errors);
            let val_ty = self.symbols.resolve_type(&type_args[1], &mut self.errors);
            return TypedExpr {
                kind: TypedExprKind::MapNew {
                    key_ty: key_ty.clone(),
                    val_ty: val_ty.clone(),
                },
                ty: Ty::Map(Box::new(key_ty), Box::new(val_ty)),
                span,
            };
        }

        if class_name == "HashSet" {
            if !args.is_empty() {
                self.errors.push(Diagnostic::error(
                    "new HashSet<T>() expects 0 arguments",
                    span,
                ));
            }
            if type_args.len() != 1 {
                self.errors.push(Diagnostic::error(
                    "new HashSet<T>() requires exactly 1 type argument",
                    span,
                ));
                return TypedExpr {
                    kind: TypedExprKind::SetNew { inner_ty: Ty::Error },
                    ty: Ty::Error,
                    span,
                };
            }
            let inner_ty = self.symbols.resolve_type(&type_args[0], &mut self.errors);
            return TypedExpr {
                kind: TypedExprKind::SetNew {
                    inner_ty: inner_ty.clone(),
                },
                ty: Ty::Set(Box::new(inner_ty)),
                span,
            };
        }

        match self.symbols.classes.get(class_name).cloned() {
            Some(info) => {
                let (ctor_index, expected_params) = if info.constructors.is_empty() {
                    let missing_defaults = info.fields.iter().filter(|f| !f.has_default).count();
                    if missing_defaults > 0 {
                        self.errors.push(
                            Diagnostic::error(
                                format!(
                                    "class '{}' has no constructor to initialize its {} field(s)",
                                    class_name,
                                    missing_defaults
                                ),
                                span,
                            )
                            .with_note("define a constructor, provide default field values, or add '@AllArgsConstructor' / '@NoArgsConstructor'"),
                        );
                    }
                    (0, Vec::new())
                } else if info.constructors.len() == 1 {
                    (0, info.constructors[0].params.clone())
                } else {
                    let arity_matches: Vec<(usize, &crate::symbols::ConstructorSig)> = info
                        .constructors
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.params.len() == args.len())
                        .collect();
                    if arity_matches.len() == 1 {
                        (arity_matches[0].0, arity_matches[0].1.params.clone())
                    } else if arity_matches.len() > 1 {
                        let arg_tys: Vec<Ty> = args
                            .iter()
                            .map(|a| {
                                let prev_len = self.errors.len();
                                let t = self.check_expr(a, None, false).ty;
                                self.errors.truncate(prev_len);
                                t
                            })
                            .collect();
                        let best = arity_matches
                            .iter()
                            .find(|(_, sig)| {
                                sig.params.iter().zip(arg_tys.iter()).all(|((_, pty), aty)| {
                                    pty == aty
                                        || (*aty == Ty::Null && pty.is_nullable())
                                        || pty.unwrap_nullable() == Some(aty)
                                })
                            })
                            .unwrap_or(&arity_matches[0]);
                        (best.0, best.1.params.clone())
                    } else {
                        let avail: Vec<String> = info
                            .constructors
                            .iter()
                            .map(|c| c.params.len().to_string())
                            .collect();
                        self.errors.push(Diagnostic::error(
                            format!(
                                "no constructor of '{}' takes {} argument(s) (available arities: {})",
                                class_name,
                                args.len(),
                                avail.join(", ")
                            ),
                            span,
                        ));
                        return TypedExpr {
                            kind: TypedExprKind::New {
                                class_name: class_name.to_string(),
                                ctor_index: 0,
                                args: Vec::new(),
                            },
                            ty: Ty::Class(class_name.to_string()),
                            span,
                        };
                    }
                };
                let typed_args = self.check_call_args(args, &expected_params, span);
                TypedExpr {
                    kind: TypedExprKind::New {
                        class_name: class_name.to_string(),
                        ctor_index,
                        args: typed_args,
                    },
                    ty: Ty::Class(class_name.to_string()),
                    span,
                }
            }
            None => {
                self.errors.push(Diagnostic::error(
                    format!("unknown class '{}'", class_name),
                    span,
                ));
                TypedExpr {
                    kind: TypedExprKind::New {
                        class_name: class_name.to_string(),
                        ctor_index: 0,
                        args: Vec::new(),
                    },
                    ty: Ty::Error,
                    span,
                }
            }
        }
    }

    fn check_unary(&mut self, op: UnaryOp, inner: &Expr, expected: Option<&Ty>, span: Span) -> TypedExpr {
        let inner_t = self.check_expr(inner, expected, false);
        let ty = match op {
            UnaryOp::Neg => {
                if inner_t.ty.is_float() {
                    inner_t.ty.clone()
                } else if inner_t.ty == Ty::Long {
                    Ty::Long
                } else if inner_t.ty.is_integer() {
                    Ty::Int
                } else {
                    if inner_t.ty != Ty::Error {
                        self.errors.push(Diagnostic::error(
                            format!("unary '-' requires a numeric operand, found '{}'", inner_t.ty),
                            span,
                        ));
                    }
                    Ty::Int
                }
            }
            UnaryOp::Not => {
                if inner_t.ty != Ty::Bool && inner_t.ty != Ty::Error {
                    self.errors.push(Diagnostic::error(
                        format!("unary '!' requires 'bool', found '{}'", inner_t.ty),
                        span,
                    ));
                }
                Ty::Bool
            }
            UnaryOp::BitNot => {
                if !inner_t.ty.is_integer() && inner_t.ty != Ty::Error {
                    self.errors.push(Diagnostic::error(
                        format!("unary '~' requires an integer operand, found '{}'", inner_t.ty),
                        span,
                    ));
                    Ty::Int
                } else if inner_t.ty.is_integer() {
                    inner_t.ty.clone()
                } else {
                    Ty::Int
                }
            }
        };
        TypedExpr {
            kind: TypedExprKind::Unary {
                op,
                expr: Box::new(inner_t),
            },
            ty,
            span,
        }
    }

    fn check_binary(&mut self, op: BinOp, left: &Expr, right: &Expr, span: Span) -> TypedExpr {
        let lt = self.check_expr(left, None, false);
        let rt = self.check_expr(right, None, false);

        if op == BinOp::Add
            && (lt.ty.deref_ty() == &Ty::String || rt.ty.deref_ty() == &Ty::String)
        {
            let lt = self.coerce_to_string_for_concat(lt);
            let rt = self.coerce_to_string_for_concat(rt);
            return TypedExpr {
                kind: TypedExprKind::StringConcat {
                    left: Box::new(lt),
                    right: Box::new(rt),
                },
                ty: Ty::String,
                span,
            };
        }

        let res_ty = match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                let l = lt.ty.deref_ty();
                let r = rt.ty.deref_ty();
                if (!l.is_numeric() && *l != Ty::Error) || (!r.is_numeric() && *r != Ty::Error) {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "arithmetic operator requires numeric operands, found '{}' and '{}'",
                            lt.ty, rt.ty
                        ),
                        span,
                    ));
                    Ty::Error
                } else {
                    Ty::numeric_promote(l, r).unwrap_or(Ty::Int)
                }
            }
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {
                if (!lt.ty.is_integer() && lt.ty != Ty::Error)
                    || (!rt.ty.is_integer() && rt.ty != Ty::Error)
                {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "bitwise operator requires integer operands, found '{}' and '{}'",
                            lt.ty, rt.ty
                        ),
                        span,
                    ));
                    Ty::Int
                } else {
                    Ty::numeric_promote(&lt.ty, &rt.ty).unwrap_or(Ty::Int)
                }
            }
            BinOp::Lt | BinOp::Lte | BinOp::Gt | BinOp::Gte => {
                let l = lt.ty.deref_ty();
                let r = rt.ty.deref_ty();
                if (!l.is_numeric() && *l != Ty::Error) || (!r.is_numeric() && *r != Ty::Error) {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "comparison operator requires numeric operands, found '{}' and '{}'",
                            lt.ty, rt.ty
                        ),
                        span,
                    ));
                }
                Ty::Bool
            }
            BinOp::And | BinOp::Or => {
                let l = lt.ty.deref_ty();
                let r = rt.ty.deref_ty();
                if (*l != Ty::Bool && *l != Ty::Error) || (*r != Ty::Bool && *r != Ty::Error) {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "logical operator requires 'bool' operands, found '{}' and '{}'",
                            lt.ty, rt.ty
                        ),
                        span,
                    ));
                }
                Ty::Bool
            }
            BinOp::Eq | BinOp::Neq => {
                let l = lt.ty.deref_ty();
                let r = rt.ty.deref_ty();
                let valid = *l == Ty::Error
                    || *r == Ty::Error
                    || (*l == Ty::String && *r == Ty::String)
                    || (l.is_numeric() && r.is_numeric())
                    || (*l == Ty::Bool && *r == Ty::Bool)
                    || (l.is_nullable() && *r == Ty::Null)
                    || (*l == Ty::Null && r.is_nullable())
                    || (matches!(l, Ty::Enum(en) if self.is_unit_only_enum(en)) && l == r);
                if !valid {
                    self.errors.push(Diagnostic::error(
                        format!("cannot compare types '{}' and '{}' with equality operator", lt.ty, rt.ty),
                        span,
                    ));
                }
                Ty::Bool
            }
        };
        TypedExpr {
            kind: TypedExprKind::Binary {
                op,
                left: Box::new(lt),
                right: Box::new(rt),
            },
            ty: res_ty,
            span,
        }
    }

    fn check_ternary(
        &mut self,
        cond: &Expr,
        then_expr: &Expr,
        else_expr: &Expr,
        expected: Option<&Ty>,
        span: Span,
    ) -> TypedExpr {
        let cond_t = self.check_expr(cond, Some(&Ty::Bool), false);
        if cond_t.ty != Ty::Bool && cond_t.ty != Ty::Error {
            self.errors.push(Diagnostic::error(
                format!("ternary condition must be 'bool', found '{}'", cond_t.ty),
                cond.span,
            ));
        }
        let then_t = self.check_expr(then_expr, expected, true);
        let branch_exp = expected.or(Some(&then_t.ty));
        let else_t = self.check_expr(else_expr, branch_exp, true);
        let target_ty = expected
            .cloned()
            .unwrap_or_else(|| then_t.ty.clone());
        let then_t = self.coerce_to(then_t, &target_ty, then_expr.span);
        let else_t = self.coerce_to(else_t, &target_ty, else_expr.span);
        TypedExpr {
            kind: TypedExprKind::Ternary {
                cond: Box::new(cond_t),
                then_expr: Box::new(then_t),
                else_expr: Box::new(else_t),
            },
            ty: target_ty,
            span,
        }
    }

    fn check_cast(&mut self, inner: &Expr, ty: &TypeExpr, span: Span) -> TypedExpr {
        let inner_t = self.check_expr(inner, None, false);
        let target_ty = self.symbols.resolve_type(ty, &mut self.errors);
        let valid = (inner_t.ty.is_numeric() && target_ty.is_numeric())
            || (inner_t.ty == Ty::Bool && (target_ty.is_integer() || target_ty == Ty::Bool))
            || (inner_t.ty.is_integer() && target_ty == Ty::Bool)
            || inner_t.ty == Ty::Error
            || target_ty == Ty::Error;
        if !valid {
            self.errors.push(Diagnostic::error(
                format!("cannot cast '{}' as '{}'", inner_t.ty, target_ty),
                span,
            ));
        }
        TypedExpr {
            kind: TypedExprKind::Cast {
                expr: Box::new(inner_t),
                target_ty: target_ty.clone(),
            },
            ty: target_ty,
            span,
        }
    }

    fn check_index(&mut self, object: &Expr, index: &Expr, span: Span) -> TypedExpr {
        let obj_t = self.check_expr(object, None, false);
        if let Ty::Map(kt, vt) = obj_t.ty.deref_ty().clone() {
            let idx_t = self.check_expr(index, Some(&kt), false);
            let idx_t = if idx_t.ty.deref_ty() == &*kt {
                idx_t
            } else {
                self.coerce_to(idx_t, &kt, index.span)
            };
            return TypedExpr {
                kind: TypedExprKind::MapMethod {
                    method: MapMethodKind::Get,
                    key_ty: *kt,
                    val_ty: (*vt).clone(),
                    receiver: Box::new(obj_t),
                    args: vec![idx_t],
                },
                ty: Ty::Nullable(vt),
                span,
            };
        }
        let idx_t = self.check_expr(index, Some(&Ty::Int), false);
        if !idx_t.ty.is_integer() && idx_t.ty != Ty::Error {
            self.errors.push(Diagnostic::error(
                format!("index must be an integer, found '{}'", idx_t.ty),
                index.span,
            ));
        }
        let res_ty = match obj_t.ty.deref_ty() {
            Ty::Vec(inner) => (**inner).clone(),
            Ty::String => Ty::Int,
            Ty::Error => Ty::Error,
            other => {
                self.errors.push(Diagnostic::error(
                    format!("cannot index into type '{}'", other),
                    span,
                ));
                Ty::Error
            }
        };
        TypedExpr {
            kind: TypedExprKind::Index {
                object: Box::new(obj_t),
                index: Box::new(idx_t),
            },
            ty: res_ty,
            span,
        }
    }

    fn check_array_lit(
        &mut self,
        elems: &[Expr],
        expected: Option<&Ty>,
        span: Span,
    ) -> TypedExpr {
        let expected_elem = match expected.map(|t| t.deref_ty()) {
            Some(Ty::Vec(inner)) => Some((**inner).clone()),
            _ => None,
        };
        if elems.is_empty() {
            let elem_ty = match expected_elem {
                Some(t) => t,
                None => {
                    self.errors.push(Diagnostic::error(
                        "cannot infer element type of empty array literal '[]'; specify type like 'Vec<int> v = []'",
                        span,
                    ));
                    Ty::Error
                }
            };
            return TypedExpr {
                kind: TypedExprKind::ArrayLit {
                    elem_ty: elem_ty.clone(),
                    elems: Vec::new(),
                },
                ty: Ty::Vec(Box::new(elem_ty)),
                span,
            };
        }
        let first_t = self.check_expr(&elems[0], expected_elem.as_ref(), true);
        let elem_ty = expected_elem.unwrap_or_else(|| first_t.ty.clone());
        let first_t = self.coerce_to(first_t, &elem_ty, elems[0].span);
        let mut typed_elems = vec![first_t];
        for e in &elems[1..] {
            let et = self.check_expr(e, Some(&elem_ty), true);
            typed_elems.push(self.coerce_to(et, &elem_ty, e.span));
        }
        TypedExpr {
            kind: TypedExprKind::ArrayLit {
                elem_ty: elem_ty.clone(),
                elems: typed_elems,
            },
            ty: Ty::Vec(Box::new(elem_ty)),
            span,
        }
    }

    fn check_lambda(
        &mut self,
        params: &[(Option<TypeExpr>, String)],
        body: &LambdaBody,
        expected: Option<&Ty>,
        span: Span,
    ) -> TypedExpr {
        let (exp_params, exp_ret) = match expected {
            Some(Ty::Fn { params, ret }) => (Some(params.clone()), Some((**ret).clone())),
            Some(Ty::Ref { inner, .. }) => match inner.as_ref() {
                Ty::Dyn(iface_name) => self
                    .find_sam_method(iface_name)
                    .map(|sam| {
                        (
                            Some(sam.sig.params.iter().map(|(_, t)| t.clone()).collect()),
                            Some(sam.sig.ret_ty.clone()),
                        )
                    })
                    .unwrap_or((None, None)),
                _ => (None, None),
            },
            Some(Ty::Dyn(iface_name)) => self
                .find_sam_method(iface_name)
                .map(|sam| {
                    (
                        Some(sam.sig.params.iter().map(|(_, t)| t.clone()).collect()),
                        Some(sam.sig.ret_ty.clone()),
                    )
                })
                .unwrap_or((None, None)),
            _ => (None, None),
        };

        let mut typed_params: Vec<(String, Ty)> = Vec::with_capacity(params.len());
        for (i, (ty_opt, pname)) in params.iter().enumerate() {
            let pty = match ty_opt {
                Some(t) => self.symbols.resolve_type(t, &mut self.errors),
                None => exp_params
                    .as_ref()
                    .and_then(|ps| ps.get(i))
                    .cloned()
                    .unwrap_or_else(|| {
                        self.errors.push(Diagnostic::error(
                            format!(
                                "cannot infer type for lambda parameter '{}'; add an explicit type",
                                pname
                            ),
                            span,
                        ));
                        Ty::Error
                    }),
            };
            typed_params.push((pname.clone(), pty));
        }

        let base_depth = self.scopes.depth();
        self.capture_stack.push((base_depth, Vec::new()));

        let prev_ret = std::mem::replace(
            &mut self.current_ret_ty,
            exp_ret
                .as_ref()
                .filter(|r| **r != Ty::Error)
                .cloned()
                .unwrap_or(Ty::Error),
        );
        let prev_throws = self.current_throws_ty.take();
        let prev_catch = self.active_catch_ty.take();
        let prev_loop = std::mem::replace(&mut self.loop_depth, 0);

        self.scopes.push_scope();
        for (pname, pty) in &typed_params {
            let is_mut = matches!(pty, Ty::Ref { mutable: true, .. });
            self.scopes.declare(pname.clone(), pty.clone(), is_mut);
        }

        let (typed_body, inferred_ret) = match body {
            LambdaBody::Expr(e) => {
                let exp_r = exp_ret.as_ref().filter(|r| **r != Ty::Error);
                let et = self.check_expr(e, exp_r, true);
                let ret_ty = match exp_r {
                    Some(er) if *er == Ty::Void => Ty::Void,
                    Some(er) => er.clone(),
                    None => et.ty.clone(),
                };
                let stmt = if ret_ty == Ty::Void {
                    TypedStmt::Expr(et)
                } else {
                    let coerced = self.coerce_to(et, &ret_ty, e.span);
                    TypedStmt::Return(Some(coerced))
                };
                (TypedBlock { stmts: vec![stmt] }, ret_ty)
            }
            LambdaBody::Block(b) => {
                let tb = self.check_block(b);
                let ret_ty = exp_ret
                    .as_ref()
                    .filter(|r| **r != Ty::Error)
                    .cloned()
                    .unwrap_or_else(|| infer_block_return_ty(&tb).unwrap_or(Ty::Void));
                self.check_missing_return(&tb, &ret_ty, span);
                (tb, ret_ty)
            }
        };

        self.scopes.pop_scope();
        self.loop_depth = prev_loop;
        self.active_catch_ty = prev_catch;
        self.current_throws_ty = prev_throws;
        self.current_ret_ty = prev_ret;

        let (_, captures) = self.capture_stack.pop().unwrap_or((0, Vec::new()));

        let id = self.lambda_counter;
        self.lambda_counter += 1;
        let symbol = format!("__krp_lambda_{}", id);
        let param_tys: Vec<Ty> = typed_params.iter().map(|(_, t)| t.clone()).collect();

        self.lambda_defs.push(TypedLambdaDef {
            symbol: symbol.clone(),
            captures: captures.clone(),
            params: typed_params,
            ret_ty: inferred_ret.clone(),
            body: typed_body,
        });

        TypedExpr {
            kind: TypedExprKind::Lambda {
                symbol,
                captures,
                params: param_tys.clone(),
                ret_ty: Box::new(inferred_ret.clone()),
            },
            ty: Ty::Fn {
                params: param_tys,
                ret: Box::new(inferred_ret),
            },
            span,
        }
    }

    pub(crate) fn coerce_to_string_for_concat(&mut self, expr: TypedExpr) -> TypedExpr {
        match expr.ty.deref_ty().clone() {
            Ty::Class(cls_name) => {
                let has_to_string = self
                    .symbols
                    .classes
                    .get(&cls_name)
                    .and_then(|c| c.methods.get("toString"))
                    .map(|m| m.params.is_empty() && m.ret_ty == Ty::String && m.throws_ty.is_none())
                    .unwrap_or(false);
                if has_to_string {
                    let is_ptr = matches!(expr.ty, Ty::Ref { .. })
                        || matches!(expr.kind, TypedExprKind::This { is_ptr: true });
                    let s = expr.span;
                    return TypedExpr {
                        kind: TypedExprKind::MethodCall {
                            class_name: cls_name,
                            method_name: "toString".to_string(),
                            kind: MethodKind::Borrow,
                            receiver: Box::new(expr),
                            receiver_is_ptr: is_ptr,
                            args: Vec::new(),
                            throws_ty: None,
                        },
                        ty: Ty::String,
                        span: s,
                    };
                }
                self.errors.push(
                    Diagnostic::error(
                        format!("cannot convert type '{}' to 'String'", cls_name),
                        expr.span,
                    )
                    .with_note("add a 'public String toString()' method or '@ToString'"),
                );
                expr
            }
            Ty::Enum(enum_name) => {
                let has_to_string = self
                    .symbols
                    .enums
                    .get(&enum_name)
                    .and_then(|e| e.methods.get("toString"))
                    .map(|m| m.params.is_empty() && m.ret_ty == Ty::String && m.throws_ty.is_none())
                    .unwrap_or(false);
                if has_to_string {
                    let is_ptr = matches!(expr.ty, Ty::Ref { .. })
                        || matches!(expr.kind, TypedExprKind::This { is_ptr: true });
                    let s = expr.span;
                    return TypedExpr {
                        kind: TypedExprKind::MethodCall {
                            class_name: enum_name,
                            method_name: "toString".to_string(),
                            kind: MethodKind::Borrow,
                            receiver: Box::new(expr),
                            receiver_is_ptr: is_ptr,
                            args: Vec::new(),
                            throws_ty: None,
                        },
                        ty: Ty::String,
                        span: s,
                    };
                }
                self.errors.push(
                    Diagnostic::error(
                        format!("cannot convert enum '{}' to 'String'", enum_name),
                        expr.span,
                    )
                    .with_note("add a 'public String toString()' method to the enum"),
                );
                expr
            }
            Ty::String
            | Ty::Byte
            | Ty::Char
            | Ty::Int
            | Ty::Long
            | Ty::Float32
            | Ty::Float
            | Ty::Bool
            | Ty::Null
            | Ty::Error => expr,
            Ty::Nullable(inner)
                if matches!(
                    inner.as_ref(),
                    Ty::String
                        | Ty::Byte
                        | Ty::Char
                        | Ty::Int
                        | Ty::Long
                        | Ty::Float32
                        | Ty::Float
                        | Ty::Bool
                ) =>
            {
                expr
            }
            other => {
                self.errors.push(Diagnostic::error(
                    format!("cannot convert type '{}' to 'String'", other),
                    expr.span,
                ));
                expr
            }
        }
    }

    fn check_elvis(&mut self, left: &Expr, right: &Expr, span: Span) -> TypedExpr {
        let lt = self.check_expr(left, None, false);
        let inner_ty = match lt.ty.deref_ty().unwrap_nullable() {
            Some(inner) => inner.clone(),
            None => {
                if lt.ty != Ty::Error {
                    self.errors.push(Diagnostic::error(
                        format!("left side of '?:' must be nullable, found '{}'", lt.ty),
                        left.span,
                    ));
                }
                Ty::Error
            }
        };
        let rt = self.check_expr(right, Some(&inner_ty), true);
        let rt = self.coerce_to(rt, &inner_ty, right.span);
        TypedExpr {
            kind: TypedExprKind::Elvis {
                left: Box::new(lt),
                right: Box::new(rt),
            },
            ty: inner_ty,
            span,
        }
    }

    fn check_safe_field_access(&mut self, object: &Expr, field: &str, span: Span) -> TypedExpr {
        let obj_typed = self.check_expr(object, None, false);
        let inner_obj_ty = match obj_typed.ty.unwrap_nullable() {
            Some(inner) => inner.clone(),
            None => {
                if obj_typed.ty != Ty::Error {
                    self.errors.push(Diagnostic::error(
                        format!("'?.' requires a nullable receiver, found '{}'", obj_typed.ty),
                        object.span,
                    ));
                }
                Ty::Error
            }
        };
        let field_ty = self.lookup_field_ty(inner_obj_ty.deref_ty(), field, span);
        let res_ty = if field_ty.is_nullable() || field_ty == Ty::Error {
            field_ty.clone()
        } else {
            Ty::Nullable(Box::new(field_ty.clone()))
        };
        TypedExpr {
            kind: TypedExprKind::SafeFieldAccess {
                object: Box::new(obj_typed),
                field: field.to_string(),
                inner_ty: field_ty,
            },
            ty: res_ty,
            span,
        }
    }

    fn check_field_access(&mut self, object: &Expr, field: &str, span: Span) -> TypedExpr {
        if let ExprKind::Ident(enum_name) = &object.kind {
            if let Some(enum_info) = self.symbols.enums.get(enum_name).cloned() {
                if let Some(variant) = enum_info.find_variant(field) {
                    if !matches!(variant.payload, VariantPayload::Unit) {
                        self.errors.push(Diagnostic::error(
                            format!(
                                "enum variant '{}.{}' requires payload arguments",
                                enum_name, field
                            ),
                            span,
                        ));
                    }
                    return TypedExpr {
                        kind: TypedExprKind::EnumUnit {
                            enum_name: enum_name.clone(),
                            variant: field.to_string(),
                        },
                        ty: Ty::Enum(enum_name.clone()),
                        span,
                    };
                } else {
                    self.errors.push(Diagnostic::error(
                        format!("enum '{}' has no variant '{}'", enum_name, field),
                        span,
                    ));
                    return TypedExpr {
                        kind: TypedExprKind::EnumUnit {
                            enum_name: enum_name.clone(),
                            variant: field.to_string(),
                        },
                        ty: Ty::Error,
                        span,
                    };
                }
            }
            if self.scopes.lookup(enum_name).is_none() {
                if let Some(cls_info) = self.symbols.classes.get(enum_name).cloned() {
                    if let Some(sf) = cls_info.static_fields.iter().find(|f| f.name == field) {
                        if sf.vis == Visibility::Private && !self.can_access_private(enum_name) {
                            self.errors.push(Diagnostic::error(
                                format!(
                                    "cannot access private static field '{}.{}'",
                                    enum_name, field
                                ),
                                span,
                            ));
                        }
                        return TypedExpr {
                            kind: TypedExprKind::StaticField {
                                class_name: enum_name.clone(),
                                field_name: field.to_string(),
                            },
                            ty: sf.ty.clone(),
                            span,
                        };
                    }
                }
            }
        }

        let obj_typed = self.check_expr(object, None, false);
        let is_ptr = matches!(obj_typed.ty, Ty::Ref { .. })
            || matches!(obj_typed.kind, TypedExprKind::This { is_ptr: true });
        let field_ty = self.lookup_field_ty(obj_typed.ty.deref_ty(), field, span);
        TypedExpr {
            kind: TypedExprKind::FieldAccess {
                object: Box::new(obj_typed),
                field: field.to_string(),
                is_ptr,
            },
            ty: field_ty,
            span,
        }
    }

    fn check_borrow(&mut self, mutable: bool, inner: &Expr, span: Span) -> TypedExpr {
        if let ExprKind::Ident(name) = &inner.kind {
            if let Some(b) = self.scopes.lookup(name) {
                if mutable && !b.mutable && !matches!(b.ty, Ty::Ref { mutable: true, .. }) {
                    self.errors.push(
                        Diagnostic::error(
                            format!("cannot borrow immutable variable '{}' as mutable", name),
                            span,
                        )
                        .with_note(format!("declare '{}' with 'mut'", name)),
                    );
                }
            }
        }
        let inner_t = self.check_expr(inner, None, false);
        let inner_ty = inner_t.ty.deref_ty().clone();
        TypedExpr {
            kind: TypedExprKind::Borrow {
                mutable,
                expr: Box::new(inner_t),
            },
            ty: Ty::Ref {
                mutable,
                inner: Box::new(inner_ty),
            },
            span,
        }
    }
}

fn infer_block_return_ty(block: &TypedBlock) -> Option<Ty> {
    for stmt in &block.stmts {
        match stmt {
            TypedStmt::Return(Some(e)) => return Some(e.ty.clone()),
            TypedStmt::If {
                then_branch,
                else_branch,
                ..
            } => {
                if let Some(t) = infer_block_return_ty(then_branch) {
                    return Some(t);
                }
                if let Some(eb) = else_branch {
                    if let Some(t) = infer_block_return_ty(eb) {
                        return Some(t);
                    }
                }
            }
            TypedStmt::While { body, .. } | TypedStmt::For { body, .. } | TypedStmt::Block(body) => {
                if let Some(t) = infer_block_return_ty(body) {
                    return Some(t);
                }
            }
            TypedStmt::TryCatch {
                try_block,
                catch_block,
                ..
            } => {
                if let Some(t) = infer_block_return_ty(try_block) {
                    return Some(t);
                }
                if let Some(t) = infer_block_return_ty(catch_block) {
                    return Some(t);
                }
            }
            _ => {}
        }
    }
    None
}
