use crate::checker::TypeChecker;
use crate::hir::*;
use crate::types::Ty;
use krelpin_ast::*;
use krelpin_span::{Diagnostic, Span};
use std::collections::HashMap;

impl TypeChecker {
    pub(crate) fn specialize_generic_static_call(
        &mut self,
        cls: &str,
        template: &MethodDecl,
        args: &[Expr],
        span: Span,
    ) -> TypedExpr {
        if template.kind != MethodKind::Static {
            self.errors.push(Diagnostic::error(
                format!("method '{}.{}' is not static", cls, template.name),
                span,
            ));
        }
        if args.len() != template.params.len() {
            self.errors.push(Diagnostic::error(
                format!(
                    "expected {} argument(s), found {}",
                    template.params.len(),
                    args.len()
                ),
                span,
            ));
            return self.error_call(cls.to_string(), template.name.clone(), span);
        }

        let mut typed_args = Vec::with_capacity(args.len());
        let mut subst: HashMap<String, Ty> = HashMap::new();

        for (arg, param) in args.iter().zip(template.params.iter()) {
            let consume = !matches!(param.ty, TypeExpr::Ref { .. });
            let arg_t = self.check_expr(arg, None, consume);
            infer_type_params(&param.ty, &arg_t.ty, &mut subst);
            typed_args.push(arg_t);
        }

        for gp in &template.type_params {
            let Some(concrete) = subst.get(&gp.name) else {
                self.errors.push(Diagnostic::error(
                    format!(
                        "could not infer generic type parameter '{}' for '{}.{}'",
                        gp.name, cls, template.name
                    ),
                    span,
                ));
                return self.error_call(cls.to_string(), template.name.clone(), span);
            };
            for bound in &gp.bounds {
                let satisfied = match concrete.deref_ty() {
                    Ty::Class(cname) => self
                        .symbols
                        .classes
                        .get(cname)
                        .map(|c| c.implements.iter().any(|i| i == bound))
                        .unwrap_or(false),
                    Ty::Error => true,
                    _ => false,
                };
                if !satisfied {
                    self.errors.push(Diagnostic::error(
                        format!(
                            "type '{}' does not satisfy interface bound '{}' for '{}.{}'",
                            concrete, bound, cls, template.name
                        ),
                        span,
                    ));
                }
            }
        }

        let suffix: Vec<String> = template
            .type_params
            .iter()
            .map(|gp| mangle_ty(subst.get(&gp.name).unwrap_or(&Ty::Error)))
            .collect();
        let spec_name = format!("{}__{}", template.name, suffix.join("_"));
        let key = format!("{}::{}", cls, spec_name);

        let concrete_params: Vec<(String, Ty)> = template
            .params
            .iter()
            .map(|p| (p.name.clone(), self.resolve_type_with_subst(&p.ty, &subst)))
            .collect();
        let concrete_ret = self.resolve_type_with_subst(&template.ret_ty, &subst);
        let concrete_throws = template
            .throws_ty
            .as_ref()
            .map(|t| self.resolve_type_with_subst(t, &subst));

        for (i, (_, exp_ty)) in concrete_params.iter().enumerate() {
            let arg_span = typed_args[i].span;
            typed_args[i] = self.coerce_to(typed_args[i].clone(), exp_ty, arg_span);
        }

        if self.specialized_keys.insert(key) {
            let cls_is_std = self
                .symbols
                .classes
                .get(cls)
                .map(|c| c.is_std)
                .unwrap_or(false);
            let prev_in_std = std::mem::replace(&mut self.in_std, cls_is_std);
            let prev_owner = self.current_owner.replace(Ty::Class(cls.to_string()));
            let prev_kind = self.current_method_kind.replace(template.kind);
            let prev_ret = std::mem::replace(&mut self.current_ret_ty, concrete_ret.clone());
            let prev_throws =
                std::mem::replace(&mut self.current_throws_ty, concrete_throws.clone());
            let prev_catch = self.active_catch_ty.take();
            let prev_scopes = std::mem::take(&mut self.scopes);
            let prev_captures = std::mem::take(&mut self.capture_stack);

            self.scopes.push_scope();
            for (pname, pty) in &concrete_params {
                let is_mut = matches!(pty, Ty::Ref { mutable: true, .. });
                self.scopes.declare(pname.clone(), pty.clone(), is_mut);
            }
            let body = self.check_block(&template.body);
            self.scopes.pop_scope();
            self.check_missing_return(&body, &concrete_ret, template.span);

            self.capture_stack = prev_captures;
            self.scopes = prev_scopes;
            self.active_catch_ty = prev_catch;
            self.current_throws_ty = prev_throws;
            self.current_ret_ty = prev_ret;
            self.current_method_kind = prev_kind;
            self.current_owner = prev_owner;
            self.in_std = prev_in_std;

            self.specialized_methods
                .entry(cls.to_string())
                .or_default()
                .push(TypedMethod {
                    name: spec_name.clone(),
                    kind: template.kind,
                    params: concrete_params,
                    ret_ty: concrete_ret.clone(),
                    throws_ty: concrete_throws.clone(),
                    body,
                });
        }

        self.verify_throwing_call(&spec_name, concrete_throws.as_ref(), span);
        TypedExpr {
            kind: TypedExprKind::StaticCall {
                class_name: cls.to_string(),
                method_name: spec_name,
                args: typed_args,
                throws_ty: concrete_throws,
            },
            ty: concrete_ret,
            span,
        }
    }

    fn resolve_type_with_subst(&mut self, expr: &TypeExpr, subst: &HashMap<String, Ty>) -> Ty {
        match expr {
            TypeExpr::Named(n, _) if subst.contains_key(n) => subst[n].clone(),
            TypeExpr::Ref { mutable, inner, .. } => Ty::Ref {
                mutable: *mutable,
                inner: Box::new(self.resolve_type_with_subst(inner, subst)),
            },
            TypeExpr::Nullable(inner, _) => {
                Ty::Nullable(Box::new(self.resolve_type_with_subst(inner, subst)))
            }
            other => self.symbols.resolve_type(other, &mut self.errors),
        }
    }
}

fn infer_type_params(param_ty: &TypeExpr, arg_ty: &Ty, subst: &mut HashMap<String, Ty>) {
    match (param_ty, arg_ty) {
        (TypeExpr::Named(n, _), ty) => {
            subst.entry(n.clone()).or_insert_with(|| ty.clone());
        }
        (TypeExpr::Ref { inner: p, .. }, Ty::Ref { inner: a, .. }) => {
            infer_type_params(p, a, subst);
        }
        (TypeExpr::Nullable(p, _), Ty::Nullable(a)) => {
            infer_type_params(p, a, subst);
        }
        _ => {}
    }
}

fn mangle_ty(ty: &Ty) -> String {
    match ty {
        Ty::Void => "void".to_string(),
        Ty::Byte => "byte".to_string(),
        Ty::Char => "char".to_string(),
        Ty::Int => "int".to_string(),
        Ty::Long => "long".to_string(),
        Ty::Float32 => "float".to_string(),
        Ty::Float => "double".to_string(),
        Ty::Bool => "bool".to_string(),
        Ty::String => "String".to_string(),
        Ty::Class(n) | Ty::Enum(n) => n.clone(),
        Ty::Dyn(n) => format!("dyn_{}", n),
        Ty::Box(inner) => format!("Box_{}", mangle_ty(inner)),
        Ty::Vec(inner) => format!("Vec_{}", mangle_ty(inner)),
        Ty::Map(k, v) => format!("Map_{}_{}", mangle_ty(k), mangle_ty(v)),
        Ty::Set(inner) => format!("Set_{}", mangle_ty(inner)),
        Ty::Nullable(inner) => format!("Opt_{}", mangle_ty(inner)),
        Ty::Ref { mutable, inner } => format!(
            "{}_{}",
            if *mutable { "MutRef" } else { "Ref" },
            mangle_ty(inner)
        ),
        Ty::Fn { params, ret } => {
            let ps: Vec<String> = params.iter().map(mangle_ty).collect();
            format!("Fn_{}_R_{}", ps.join("_"), mangle_ty(ret))
        }
        Ty::Null | Ty::Error => "err".to_string(),
    }
}
