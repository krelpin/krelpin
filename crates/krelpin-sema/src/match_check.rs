use crate::checker::TypeChecker;
use crate::hir::*;
use crate::symbols::VariantPayload;
use crate::types::Ty;
use krelpin_ast::*;
use krelpin_span::{Diagnostic, Span};
use std::collections::HashSet;

impl TypeChecker {
    pub(crate) fn check_switch(
        &mut self,
        scrutinee: &Expr,
        arms: &[SwitchArm],
        expected: Option<&Ty>,
        span: Span,
    ) -> TypedExpr {
        let scrut_typed = self.check_expr(scrutinee, None, false);
        let scrutinee_is_ptr = matches!(scrut_typed.ty, Ty::Ref { .. })
            || matches!(scrut_typed.kind, TypedExprKind::This { is_ptr: true });

        match scrut_typed.ty.deref_ty().clone() {
            Ty::Enum(enum_name) => {
                self.check_enum_switch(enum_name, scrut_typed, scrutinee_is_ptr, arms, expected, span)
            }
            Ty::Byte | Ty::Char | Ty::Int | Ty::Long => {
                self.check_prim_switch(TypedSwitchKind::Int, scrut_typed, scrutinee_is_ptr, arms, expected, span)
            }
            Ty::Bool => {
                self.check_prim_switch(TypedSwitchKind::Bool, scrut_typed, scrutinee_is_ptr, arms, expected, span)
            }
            Ty::String => {
                self.check_prim_switch(TypedSwitchKind::String, scrut_typed, scrutinee_is_ptr, arms, expected, span)
            }
            other => {
                if other != Ty::Error {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "'switch' scrutinee must be an enum, int, bool, or String, found '{}'",
                            other
                        ),
                        scrutinee.span,
                    ));
                }
                TypedExpr {
                    kind: TypedExprKind::Switch {
                        kind: TypedSwitchKind::Int,
                        scrutinee: Box::new(scrut_typed),
                        scrutinee_is_ptr,
                        arms: Vec::new(),
                    },
                    ty: Ty::Error,
                    span,
                }
            }
        }
    }

    fn check_enum_switch(
        &mut self,
        enum_name: String,
        scrut_typed: TypedExpr,
        scrutinee_is_ptr: bool,
        arms: &[SwitchArm],
        expected: Option<&Ty>,
        span: Span,
    ) -> TypedExpr {
        let einfo = self.symbols.enums.get(&enum_name).cloned().unwrap();
        let mut covered: HashSet<String> = HashSet::new();
        let mut has_wildcard = false;
        let mut arm_ty: Option<Ty> = expected.cloned();
        let mut typed_arms = Vec::new();

        for arm in arms {
            self.scopes.push_scope();
            let tpat = match &arm.pattern {
                Pattern::Wildcard(_) => {
                    has_wildcard = true;
                    TypedPattern::Wildcard
                }
                Pattern::EnumUnit {
                    variant,
                    span: pspan,
                    ..
                } => {
                    covered.insert(variant.clone());
                    if einfo.find_variant(variant).is_none() {
                        self.errors.push(Diagnostic::error(
                            format!("enum '{}' has no variant '{}'", enum_name, variant),
                            *pspan,
                        ));
                    }
                    TypedPattern::Unit {
                        variant: variant.clone(),
                    }
                }
                Pattern::EnumTuple {
                    variant,
                    bindings,
                    span: pspan,
                    ..
                } => {
                    covered.insert(variant.clone());
                    let mut typed_bindings = Vec::new();
                    if let Some(vinfo) = einfo.find_variant(variant) {
                        if let VariantPayload::Tuple(fs) = &vinfo.payload {
                            if bindings.len() != fs.len() {
                                self.errors.push(Diagnostic::error(
                                    format!(
                                        "variant '{}.{}' has {} field(s), pattern binds {}",
                                        enum_name,
                                        variant,
                                        fs.len(),
                                        bindings.len()
                                    ),
                                    *pspan,
                                ));
                            }
                            for (i, bname) in bindings.iter().enumerate() {
                                let bty = fs.get(i).map(|(_, t)| t.clone()).unwrap_or(Ty::Error);
                                self.scopes.declare(bname.clone(), bty.clone(), false);
                                typed_bindings.push((bname.clone(), bty));
                            }
                        } else {
                            self.errors.push(Diagnostic::error(
                                format!(
                                    "variant '{}.{}' has no payload fields",
                                    enum_name, variant
                                ),
                                *pspan,
                            ));
                        }
                    }
                    TypedPattern::Tuple {
                        variant: variant.clone(),
                        bindings: typed_bindings,
                    }
                }
                other => {
                    self.errors.push(Diagnostic::error(
                        format!("expected enum pattern for '{}'", enum_name),
                        other.span(),
                    ));
                    TypedPattern::Wildcard
                }
            };

            let body_t = self.check_switch_body(&arm.body, &mut arm_ty);
            self.scopes.pop_scope();
            typed_arms.push(TypedSwitchArm {
                pattern: tpat,
                body: body_t,
            });
        }

        if !has_wildcard {
            let missing: Vec<&str> = einfo
                .variants
                .iter()
                .filter(|v| !covered.contains(&v.name))
                .map(|v| v.name.as_str())
                .collect();
            if !missing.is_empty() {
                self.errors.push(
                    Diagnostic::error(
                        format!(
                            "non-exhaustive 'switch' on enum '{}': missing variant(s): {}",
                            enum_name,
                            missing.join(", ")
                        ),
                        span,
                    )
                    .with_note("handle all enum variants or add a wildcard arm '_ -> ...'"),
                );
            }
        }

        TypedExpr {
            kind: TypedExprKind::Switch {
                kind: TypedSwitchKind::Enum(enum_name),
                scrutinee: Box::new(scrut_typed),
                scrutinee_is_ptr,
                arms: typed_arms,
            },
            ty: arm_ty.unwrap_or(Ty::Void),
            span,
        }
    }

    fn check_prim_switch(
        &mut self,
        kind: TypedSwitchKind,
        scrut_typed: TypedExpr,
        scrutinee_is_ptr: bool,
        arms: &[SwitchArm],
        expected: Option<&Ty>,
        span: Span,
    ) -> TypedExpr {
        let mut has_wildcard = false;
        let mut has_true = false;
        let mut has_false = false;
        let mut arm_ty: Option<Ty> = expected.cloned();
        let mut typed_arms = Vec::new();

        for arm in arms {
            self.scopes.push_scope();
            let tpat = match (&kind, &arm.pattern) {
                (_, Pattern::Wildcard(_)) => {
                    has_wildcard = true;
                    TypedPattern::Wildcard
                }
                (TypedSwitchKind::Int, Pattern::IntLit(v, _)) => TypedPattern::IntLit(*v),
                (TypedSwitchKind::Bool, Pattern::BoolLit(b, _)) => {
                    if *b {
                        has_true = true;
                    } else {
                        has_false = true;
                    }
                    TypedPattern::BoolLit(*b)
                }
                (TypedSwitchKind::String, Pattern::StringLit(s, _)) => {
                    TypedPattern::StringLit(s.clone())
                }
                _ => {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "switch pattern does not match scrutinee type '{}'",
                            scrut_typed.ty.deref_ty()
                        ),
                        arm.pattern.span(),
                    ));
                    TypedPattern::Wildcard
                }
            };
            let body_t = self.check_switch_body(&arm.body, &mut arm_ty);
            self.scopes.pop_scope();
            typed_arms.push(TypedSwitchArm {
                pattern: tpat,
                body: body_t,
            });
        }

        let res_ty = arm_ty.unwrap_or(Ty::Void);
        let exhaustive = has_wildcard
            || (matches!(kind, TypedSwitchKind::Bool) && has_true && has_false);
        if !exhaustive && res_ty != Ty::Void {
            self.errors.push(
                Diagnostic::error(
                    format!(
                        "non-exhaustive 'switch' expression on '{}'",
                        scrut_typed.ty.deref_ty()
                    ),
                    span,
                )
                .with_note("add a wildcard arm '_ -> ...'"),
            );
        }

        TypedExpr {
            kind: TypedExprKind::Switch {
                kind,
                scrutinee: Box::new(scrut_typed),
                scrutinee_is_ptr,
                arms: typed_arms,
            },
            ty: res_ty,
            span,
        }
    }

    fn check_switch_body(&mut self, body: &SwitchBody, arm_ty: &mut Option<Ty>) -> TypedSwitchBody {
        match body {
            SwitchBody::Expr(e) => {
                let mut bt = self.check_expr(e, arm_ty.as_ref(), true);
                if let Some(exp) = arm_ty.as_ref() {
                    bt = self.coerce_to(bt, exp, e.span);
                } else {
                    *arm_ty = Some(bt.ty.clone());
                }
                TypedSwitchBody::Expr(bt)
            }
            SwitchBody::Block(b) => {
                let tb = self.check_block(b);
                if arm_ty.is_none() {
                    *arm_ty = Some(Ty::Void);
                }
                TypedSwitchBody::Block(tb)
            }
        }
    }
}
