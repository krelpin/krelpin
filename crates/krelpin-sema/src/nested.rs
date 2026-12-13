use krelpin_ast::*;
use krelpin_span::{Diagnostic, Span};
use std::collections::HashMap;

#[derive(Debug, Clone)]
struct NestedEntry {
    mangled: String,
    root_owner: String,
    vis: Visibility,
    inherited_param_names: Vec<String>,
}

struct Flattener<'a> {
    global: HashMap<String, NestedEntry>,
    local_scopes: HashMap<String, HashMap<String, NestedEntry>>,
    errors: &'a mut Vec<Diagnostic>,
}

pub fn flatten_nested_classes(program: &Program, errors: &mut Vec<Diagnostic>) -> Program {
    let mut flattener = Flattener {
        global: HashMap::new(),
        local_scopes: HashMap::new(),
        errors,
    };

    let mut extracted: Vec<(String, ClassDecl)> = Vec::new();
    let mut top_items: Vec<Item> = Vec::new();

    for item in &program.items {
        match item {
            Item::Class(c) => {
                let mut cls = c.clone();
                let root_owner = cls.name.clone();
                let nested = std::mem::take(&mut cls.nested_classes);
                flattener.collect_nested(
                    &root_owner,
                    &cls.name,
                    &cls.name,
                    &cls.type_params,
                    cls.is_std,
                    nested,
                    &mut extracted,
                );
                top_items.push(Item::Class(cls));
            }
            other => top_items.push(other.clone()),
        }
    }

    if flattener.global.is_empty() {
        return program.clone();
    }

    let mut final_items: Vec<Item> = Vec::with_capacity(top_items.len() + extracted.len());

    for (scope_key, mut ncls) in extracted {
        let root_owner = scope_key
            .split("__")
            .next()
            .unwrap_or(&scope_key)
            .to_string();
        flattener.rewrite_class(&mut ncls, &scope_key, &root_owner);
        final_items.push(Item::Class(ncls));
    }

    for mut item in top_items {
        match &mut item {
            Item::Class(c) => {
                let scope_key = c.name.clone();
                let root_owner = c.name.clone();
                flattener.rewrite_class(c, &scope_key, &root_owner);
            }
            Item::Interface(iface) => {
                flattener.rewrite_interface(iface);
            }
            Item::Enum(en) => {
                flattener.rewrite_enum(en);
            }
            Item::Macro(_) | Item::Extern(_) => {}
        }
        final_items.push(item);
    }

    Program {
        package: program.package.clone(),
        imports: program.imports.clone(),
        items: final_items,
    }
}

impl<'a> Flattener<'a> {
    fn collect_nested(
        &mut self,
        root_owner: &str,
        parent_qualified: &str,
        parent_mangled: &str,
        parent_type_params: &[GenericParam],
        parent_is_std: bool,
        nested_list: Vec<ClassDecl>,
        out: &mut Vec<(String, ClassDecl)>,
    ) {
        let mut child_entries: Vec<(String, NestedEntry)> = Vec::new();
        let mut prepared: Vec<(String, String, Vec<GenericParam>, ClassDecl, Vec<ClassDecl>)> =
            Vec::new();

        for mut n in nested_list {
            n.is_std = parent_is_std || n.is_std;
            let short_name = n.name.clone();
            let qualified = format!("{}.{}", parent_qualified, short_name);
            let mangled = format!("{}__{}", parent_mangled, short_name);

            let own_names: Vec<String> = n.type_params.iter().map(|p| p.name.clone()).collect();
            let mut inherited_params: Vec<GenericParam> = Vec::new();
            let mut inherited_names: Vec<String> = Vec::new();
            for tp in parent_type_params {
                if !own_names.contains(&tp.name) {
                    inherited_params.push(tp.clone());
                    inherited_names.push(tp.name.clone());
                }
            }
            let mut combined_params = inherited_params;
            combined_params.extend(n.type_params.clone());

            let entry = NestedEntry {
                mangled: mangled.clone(),
                root_owner: root_owner.to_string(),
                vis: n.vis,
                inherited_param_names: inherited_names,
            };

            self.global.insert(qualified.clone(), entry.clone());
            child_entries.push((short_name, entry));

            let sub_nested = std::mem::take(&mut n.nested_classes);
            n.name = mangled.clone();
            n.type_params = combined_params.clone();
            for ctor in &mut n.constructors {
                ctor.name = mangled.clone();
            }

            prepared.push((qualified, mangled, combined_params, n, sub_nested));
        }

        let parent_map = self
            .local_scopes
            .entry(parent_mangled.to_string())
            .or_default();
        for (short, entry) in &child_entries {
            parent_map.insert(short.clone(), entry.clone());
        }
        let parent_scope_snapshot = parent_map.clone();

        for (qualified, mangled, combined_params, n, sub_nested) in prepared {
            let child_scope = self.local_scopes.entry(mangled.clone()).or_default();
            for (k, v) in &parent_scope_snapshot {
                child_scope.entry(k.clone()).or_insert_with(|| v.clone());
            }
            self.collect_nested(
                root_owner,
                &qualified,
                &mangled,
                &combined_params,
                n.is_std,
                sub_nested,
                out,
            );
            out.push((mangled, n));
        }
    }

    fn resolve_name(
        &mut self,
        name: &str,
        scope_key: &str,
        root_owner: &str,
        span: Span,
    ) -> Option<NestedEntry> {
        if let Some(local_map) = self.local_scopes.get(scope_key) {
            if let Some(entry) = local_map.get(name) {
                return Some(entry.clone());
            }
        }
        if let Some(entry) = self.global.get(name).cloned() {
            if entry.vis == Visibility::Private && entry.root_owner != root_owner {
                self.errors.push(Diagnostic::error(
                    format!("nested class '{}' is private", name),
                    span,
                ));
            }
            return Some(entry);
        }
        None
    }

    fn rewrite_class(&mut self, c: &mut ClassDecl, scope_key: &str, root_owner: &str) {
        for f in &mut c.fields {
            f.ty = self.rewrite_type(&f.ty, scope_key, root_owner);
            if let Some(init) = &mut f.default_init {
                self.rewrite_expr(init, scope_key, root_owner);
            }
        }
        for ctor in &mut c.constructors {
            for p in &mut ctor.params {
                p.ty = self.rewrite_type(&p.ty, scope_key, root_owner);
            }
            self.rewrite_block(&mut ctor.body, scope_key, root_owner);
        }
        for m in &mut c.methods {
            m.ret_ty = self.rewrite_type(&m.ret_ty, scope_key, root_owner);
            if let Some(t) = &m.throws_ty {
                m.throws_ty = Some(self.rewrite_type(t, scope_key, root_owner));
            }
            for p in &mut m.params {
                p.ty = self.rewrite_type(&p.ty, scope_key, root_owner);
            }
            self.rewrite_block(&mut m.body, scope_key, root_owner);
        }
    }

    fn rewrite_interface(&mut self, iface: &mut InterfaceDecl) {
        for m in &mut iface.methods {
            m.ret_ty = self.rewrite_type(&m.ret_ty, "", "");
            if let Some(t) = &m.throws_ty {
                m.throws_ty = Some(self.rewrite_type(t, "", ""));
            }
            for p in &mut m.params {
                p.ty = self.rewrite_type(&p.ty, "", "");
            }
            if let Some(b) = &mut m.default_body {
                self.rewrite_block(b, "", "");
            }
        }
    }

    fn rewrite_enum(&mut self, en: &mut EnumDecl) {
        for v in &mut en.variants {
            if let VariantKind::Tuple(fs) = &mut v.kind {
                for (ty, _) in fs {
                    *ty = self.rewrite_type(ty, "", "");
                }
            }
        }
        for m in &mut en.methods {
            m.ret_ty = self.rewrite_type(&m.ret_ty, "", "");
            if let Some(t) = &m.throws_ty {
                m.throws_ty = Some(self.rewrite_type(t, "", ""));
            }
            for p in &mut m.params {
                p.ty = self.rewrite_type(&p.ty, "", "");
            }
            self.rewrite_block(&mut m.body, "", "");
        }
    }

    fn rewrite_type(&mut self, ty: &TypeExpr, scope_key: &str, root_owner: &str) -> TypeExpr {
        match ty {
            TypeExpr::Void(s) => TypeExpr::Void(*s),
            TypeExpr::Dyn(n, args, s) => TypeExpr::Dyn(
                n.clone(),
                args.iter()
                    .map(|a| self.rewrite_type(a, scope_key, root_owner))
                    .collect(),
                *s,
            ),
            TypeExpr::Nullable(inner, s) => {
                TypeExpr::Nullable(Box::new(self.rewrite_type(inner, scope_key, root_owner)), *s)
            }
            TypeExpr::Ref {
                mutable,
                inner,
                span,
            } => TypeExpr::Ref {
                mutable: *mutable,
                inner: Box::new(self.rewrite_type(inner, scope_key, root_owner)),
                span: *span,
            },
            TypeExpr::Named(name, span) => {
                if let Some(entry) = self.resolve_name(name, scope_key, root_owner, *span) {
                    if !entry.inherited_param_names.is_empty() && entry.root_owner == root_owner {
                        let args = entry
                            .inherited_param_names
                            .iter()
                            .map(|p| TypeExpr::Named(p.clone(), *span))
                            .collect();
                        return TypeExpr::Generic {
                            name: entry.mangled,
                            args,
                            span: *span,
                        };
                    }
                    return TypeExpr::Named(entry.mangled, *span);
                }
                TypeExpr::Named(name.clone(), *span)
            }
            TypeExpr::Generic { name, args, span } => {
                let mut rewritten_args: Vec<TypeExpr> = args
                    .iter()
                    .map(|a| self.rewrite_type(a, scope_key, root_owner))
                    .collect();
                if let Some(entry) = self.resolve_name(name, scope_key, root_owner, *span) {
                    if !entry.inherited_param_names.is_empty() && entry.root_owner == root_owner {
                        let mut full_args: Vec<TypeExpr> = entry
                            .inherited_param_names
                            .iter()
                            .map(|p| TypeExpr::Named(p.clone(), *span))
                            .collect();
                        full_args.append(&mut rewritten_args);
                        return TypeExpr::Generic {
                            name: entry.mangled,
                            args: full_args,
                            span: *span,
                        };
                    }
                    return TypeExpr::Generic {
                        name: entry.mangled,
                        args: rewritten_args,
                        span: *span,
                    };
                }
                TypeExpr::Generic {
                    name: name.clone(),
                    args: rewritten_args,
                    span: *span,
                }
            }
            TypeExpr::Fn { params, ret, span } => TypeExpr::Fn {
                params: params
                    .iter()
                    .map(|p| self.rewrite_type(p, scope_key, root_owner))
                    .collect(),
                ret: Box::new(self.rewrite_type(ret, scope_key, root_owner)),
                span: *span,
            },
        }
    }

    fn rewrite_block(&mut self, block: &mut Block, scope_key: &str, root_owner: &str) {
        for stmt in &mut block.stmts {
            self.rewrite_stmt(stmt, scope_key, root_owner);
        }
    }

    fn rewrite_stmt(&mut self, stmt: &mut Stmt, scope_key: &str, root_owner: &str) {
        match stmt {
            Stmt::VarDecl { ty, init, .. } => {
                if let Some(t) = ty {
                    *t = self.rewrite_type(t, scope_key, root_owner);
                }
                self.rewrite_expr(init, scope_key, root_owner);
            }
            Stmt::Assign { target, value, .. } => {
                match target {
                    AssignTarget::Field { object, .. } => {
                        self.rewrite_expr(object, scope_key, root_owner);
                    }
                    AssignTarget::Index { object, index, .. } => {
                        self.rewrite_expr(object, scope_key, root_owner);
                        self.rewrite_expr(index, scope_key, root_owner);
                    }
                    AssignTarget::Ident(..) => {}
                }
                self.rewrite_expr(value, scope_key, root_owner);
            }
            Stmt::Return { value: Some(e), .. }
            | Stmt::Throw { value: e, .. }
            | Stmt::Expr(e, _) => {
                self.rewrite_expr(e, scope_key, root_owner);
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.rewrite_expr(cond, scope_key, root_owner);
                self.rewrite_block(then_branch, scope_key, root_owner);
                if let Some(eb) = else_branch {
                    self.rewrite_block(eb, scope_key, root_owner);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.rewrite_expr(cond, scope_key, root_owner);
                self.rewrite_block(body, scope_key, root_owner);
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
                ..
            } => {
                if let Some(i) = init {
                    self.rewrite_stmt(i, scope_key, root_owner);
                }
                if let Some(c) = cond {
                    self.rewrite_expr(c, scope_key, root_owner);
                }
                if let Some(s) = step {
                    self.rewrite_stmt(s, scope_key, root_owner);
                }
                self.rewrite_block(body, scope_key, root_owner);
            }
            Stmt::ForEach {
                var_ty,
                iterable,
                body,
                ..
            } => {
                if let Some(t) = var_ty {
                    *t = self.rewrite_type(t, scope_key, root_owner);
                }
                self.rewrite_expr(iterable, scope_key, root_owner);
                self.rewrite_block(body, scope_key, root_owner);
            }
            Stmt::Unsafe { body, .. } => self.rewrite_block(body, scope_key, root_owner),
            Stmt::TryCatch {
                try_block,
                catch_ty,
                catch_block,
                finally_block,
                ..
            } => {
                *catch_ty = self.rewrite_type(catch_ty, scope_key, root_owner);
                self.rewrite_block(try_block, scope_key, root_owner);
                self.rewrite_block(catch_block, scope_key, root_owner);
                if let Some(fb) = finally_block {
                    self.rewrite_block(fb, scope_key, root_owner);
                }
            }
            Stmt::Block(b) => self.rewrite_block(b, scope_key, root_owner),
            Stmt::Return { value: None, .. }
            | Stmt::Break(_)
            | Stmt::Continue(_)
            | Stmt::EmitBlock { .. } => {}
        }
    }

    fn rewrite_expr(&mut self, expr: &mut Expr, scope_key: &str, root_owner: &str) {
        let span = expr.span;
        match &mut expr.kind {
            ExprKind::New {
                class_name,
                type_args,
                args,
            } => {
                let mut rewritten_targs: Vec<TypeExpr> = type_args
                    .iter()
                    .map(|t| self.rewrite_type(t, scope_key, root_owner))
                    .collect();
                if let Some(entry) = self.resolve_name(class_name, scope_key, root_owner, span) {
                    *class_name = entry.mangled;
                    if !entry.inherited_param_names.is_empty() && entry.root_owner == root_owner {
                        let mut full: Vec<TypeExpr> = entry
                            .inherited_param_names
                            .iter()
                            .map(|p| TypeExpr::Named(p.clone(), span))
                            .collect();
                        full.append(&mut rewritten_targs);
                        *type_args = full;
                    } else {
                        *type_args = rewritten_targs;
                    }
                } else {
                    *type_args = rewritten_targs;
                }
                for a in args {
                    self.rewrite_expr(a, scope_key, root_owner);
                }
            }
            ExprKind::Call { callee, args } => {
                if let ExprKind::FieldAccess { object, .. } = &mut callee.kind {
                    if let Some(qname) = expr_to_qualified_path(object) {
                        if let Some(entry) =
                            self.resolve_name(&qname, scope_key, root_owner, object.span)
                        {
                            object.kind = ExprKind::Ident(entry.mangled);
                        } else {
                            self.rewrite_expr(object, scope_key, root_owner);
                        }
                    } else {
                        self.rewrite_expr(object, scope_key, root_owner);
                    }
                } else {
                    self.rewrite_expr(callee, scope_key, root_owner);
                }
                for a in args {
                    self.rewrite_expr(a, scope_key, root_owner);
                }
            }
            ExprKind::FieldAccess { object, .. } | ExprKind::SafeFieldAccess { object, .. } => {
                self.rewrite_expr(object, scope_key, root_owner);
            }
            ExprKind::Borrow { expr: inner, .. } | ExprKind::Unary { expr: inner, .. } => {
                self.rewrite_expr(inner, scope_key, root_owner);
            }
            ExprKind::Binary { left, right, .. } | ExprKind::Elvis { left, right } => {
                self.rewrite_expr(left, scope_key, root_owner);
                self.rewrite_expr(right, scope_key, root_owner);
            }
            ExprKind::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                self.rewrite_expr(cond, scope_key, root_owner);
                self.rewrite_expr(then_expr, scope_key, root_owner);
                self.rewrite_expr(else_expr, scope_key, root_owner);
            }
            ExprKind::Cast { expr: inner, ty } => {
                self.rewrite_expr(inner, scope_key, root_owner);
                *ty = self.rewrite_type(ty, scope_key, root_owner);
            }
            ExprKind::Switch { scrutinee, arms } => {
                self.rewrite_expr(scrutinee, scope_key, root_owner);
                for arm in arms {
                    match &mut arm.body {
                        SwitchBody::Expr(e) => self.rewrite_expr(e, scope_key, root_owner),
                        SwitchBody::Block(b) => self.rewrite_block(b, scope_key, root_owner),
                    }
                }
            }
            ExprKind::Index { object, index } => {
                self.rewrite_expr(object, scope_key, root_owner);
                self.rewrite_expr(index, scope_key, root_owner);
            }
            ExprKind::ArrayLit(elems) => {
                for e in elems {
                    self.rewrite_expr(e, scope_key, root_owner);
                }
            }
            ExprKind::GenericType { type_args, .. } => {
                for t in type_args {
                    *t = self.rewrite_type(t, scope_key, root_owner);
                }
            }
            ExprKind::Lambda { params, body } => {
                for (ty_opt, _) in params {
                    if let Some(t) = ty_opt {
                        *t = self.rewrite_type(t, scope_key, root_owner);
                    }
                }
                match body {
                    LambdaBody::Expr(e) => self.rewrite_expr(e, scope_key, root_owner),
                    LambdaBody::Block(b) => self.rewrite_block(b, scope_key, root_owner),
                }
            }
            ExprKind::Await(e) => self.rewrite_expr(e, scope_key, root_owner),
            ExprKind::IntLit(_)
            | ExprKind::FloatLit(_)
            | ExprKind::BoolLit(_)
            | ExprKind::StringLit(_)
            | ExprKind::Null
            | ExprKind::This
            | ExprKind::Ident(_) => {}
        }
    }
}

fn expr_to_qualified_path(expr: &Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Ident(s) => Some(s.clone()),
        ExprKind::FieldAccess { object, field } => {
            let mut prefix = expr_to_qualified_path(object)?;
            prefix.push('.');
            prefix.push_str(field);
            Some(prefix)
        }
        _ => None,
    }
}
