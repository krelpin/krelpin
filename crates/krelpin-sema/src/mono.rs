use krelpin_ast::*;
use std::collections::{HashMap, HashSet, VecDeque};

struct GenericTemplates {
    classes: HashMap<String, ClassDecl>,
    enums: HashMap<String, EnumDecl>,
    interfaces: HashMap<String, InterfaceDecl>,
}

impl GenericTemplates {
    fn contains(&self, name: &str) -> bool {
        self.classes.contains_key(name)
            || self.enums.contains_key(name)
            || self.interfaces.contains_key(name)
    }
}

pub fn monomorphize(program: &Program) -> Program {
    let mut templates = GenericTemplates {
        classes: HashMap::new(),
        enums: HashMap::new(),
        interfaces: HashMap::new(),
    };
    let mut concrete_items: Vec<Item> = Vec::new();

    for item in &program.items {
        match item {
            Item::Class(c) if !c.type_params.is_empty() => {
                templates.classes.insert(c.name.clone(), c.clone());
            }
            Item::Enum(e) if !e.type_params.is_empty() => {
                templates.enums.insert(e.name.clone(), e.clone());
            }
            Item::Interface(i) if !i.type_params.is_empty() => {
                templates.interfaces.insert(i.name.clone(), i.clone());
            }
            other => concrete_items.push(other.clone()),
        }
    }

    let mut queue: VecDeque<(String, Vec<TypeExpr>)> = VecDeque::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut generated_items: Vec<Item> = Vec::new();

    for item in &mut concrete_items {
        rewrite_item(item, &templates, &HashMap::new(), None, &mut queue, &mut seen);
    }

    while let Some((base_name, type_args)) = queue.pop_front() {
        let mangled = mangle_generic_name(&base_name, &type_args);

        if let Some(template) = templates.classes.get(&base_name) {
            if template.type_params.len() != type_args.len() {
                continue;
            }
            let mut subst: HashMap<String, TypeExpr> = HashMap::new();
            for (gp, arg) in template.type_params.iter().zip(type_args.iter()) {
                subst.insert(gp.name.clone(), arg.clone());
            }
            let mut specialized = template.clone();
            specialized.name = mangled.clone();
            specialized.type_params.clear();
            for ctor in &mut specialized.constructors {
                ctor.name = mangled.clone();
            }
            let mut item = Item::Class(specialized);
            rewrite_item(
                &mut item,
                &templates,
                &subst,
                Some((&base_name, &mangled)),
                &mut queue,
                &mut seen,
            );
            generated_items.push(item);
        } else if let Some(template) = templates.enums.get(&base_name) {
            if template.type_params.len() != type_args.len() {
                continue;
            }
            let mut subst: HashMap<String, TypeExpr> = HashMap::new();
            for (gp, arg) in template.type_params.iter().zip(type_args.iter()) {
                subst.insert(gp.name.clone(), arg.clone());
            }
            let mut specialized = template.clone();
            specialized.name = mangled.clone();
            specialized.type_params.clear();
            let mut item = Item::Enum(specialized);
            rewrite_item(
                &mut item,
                &templates,
                &subst,
                Some((&base_name, &mangled)),
                &mut queue,
                &mut seen,
            );
            generated_items.push(item);
        } else if let Some(template) = templates.interfaces.get(&base_name) {
            if template.type_params.len() != type_args.len() {
                continue;
            }
            let mut subst: HashMap<String, TypeExpr> = HashMap::new();
            for (gp, arg) in template.type_params.iter().zip(type_args.iter()) {
                subst.insert(gp.name.clone(), arg.clone());
            }
            let mut specialized = template.clone();
            specialized.name = mangled.clone();
            specialized.type_params.clear();
            let mut item = Item::Interface(specialized);
            rewrite_item(
                &mut item,
                &templates,
                &subst,
                Some((&base_name, &mangled)),
                &mut queue,
                &mut seen,
            );
            generated_items.push(item);
        }
    }

    let mut final_items = Vec::with_capacity(concrete_items.len() + generated_items.len());
    final_items.extend(generated_items);
    final_items.extend(concrete_items);

    Program {
        package: program.package.clone(),
        imports: program.imports.clone(),
        items: final_items,
    }
}

pub fn mangle_type_expr(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Void(_) => "void".to_string(),
        TypeExpr::Named(n, _) => n.clone(),
        TypeExpr::Dyn(n, args, _) => {
            if args.is_empty() {
                format!("dyn_{}", n)
            } else {
                format!("dyn_{}", mangle_generic_name(n, args))
            }
        }
        TypeExpr::Nullable(inner, _) => format!("Opt_{}", mangle_type_expr(inner)),
        TypeExpr::Ref { mutable, inner, .. } => format!(
            "{}_{}",
            if *mutable { "MutRef" } else { "Ref" },
            mangle_type_expr(inner)
        ),
        TypeExpr::Generic { name, args, .. } => mangle_generic_name(name, args),
        TypeExpr::Fn { params, ret, .. } => {
            let ps: Vec<String> = params.iter().map(mangle_type_expr).collect();
            format!("Fn_{}_R_{}", ps.join("_"), mangle_type_expr(ret))
        }
    }
}

pub fn mangle_generic_name(base: &str, args: &[TypeExpr]) -> String {
    let parts: Vec<String> = args.iter().map(mangle_type_expr).collect();
    format!("{}__{}", base, parts.join("_"))
}

fn rewrite_item(
    item: &mut Item,
    templates: &GenericTemplates,
    subst: &HashMap<String, TypeExpr>,
    self_rename: Option<(&str, &str)>,
    queue: &mut VecDeque<(String, Vec<TypeExpr>)>,
    seen: &mut HashSet<String>,
) {
    match item {
        Item::Class(c) => {
            for imp in &mut c.implements {
                *imp = rewrite_type(imp, templates, subst, queue, seen);
            }
            for f in &mut c.fields {
                f.ty = rewrite_type(&f.ty, templates, subst, queue, seen);
                if let Some(init) = &mut f.default_init {
                    rewrite_expr(init, templates, subst, self_rename, queue, seen);
                }
            }
            for sf in &mut c.static_fields {
                sf.ty = rewrite_type(&sf.ty, templates, subst, queue, seen);
                rewrite_expr(&mut sf.init, templates, subst, self_rename, queue, seen);
            }
            for ctor in &mut c.constructors {
                for p in &mut ctor.params {
                    p.ty = rewrite_type(&p.ty, templates, subst, queue, seen);
                }
                rewrite_block(&mut ctor.body, templates, subst, self_rename, queue, seen);
            }
            for m in &mut c.methods {
                m.ret_ty = rewrite_type(&m.ret_ty, templates, subst, queue, seen);
                if let Some(t) = &m.throws_ty {
                    m.throws_ty = Some(rewrite_type(t, templates, subst, queue, seen));
                }
                for p in &mut m.params {
                    p.ty = rewrite_type(&p.ty, templates, subst, queue, seen);
                }
                rewrite_block(&mut m.body, templates, subst, self_rename, queue, seen);
            }
        }
        Item::Interface(i) => {
            for m in &mut i.methods {
                m.ret_ty = rewrite_type(&m.ret_ty, templates, subst, queue, seen);
                if let Some(t) = &m.throws_ty {
                    m.throws_ty = Some(rewrite_type(t, templates, subst, queue, seen));
                }
                for p in &mut m.params {
                    p.ty = rewrite_type(&p.ty, templates, subst, queue, seen);
                }
                if let Some(b) = &mut m.default_body {
                    rewrite_block(b, templates, subst, self_rename, queue, seen);
                }
            }
        }
        Item::Macro(_) | Item::Extern(_) => {}
        Item::Enum(e) => {
            for v in &mut e.variants {
                if let VariantKind::Tuple(fs) = &mut v.kind {
                    for (ty, _) in fs {
                        *ty = rewrite_type(ty, templates, subst, queue, seen);
                    }
                }
            }
            for m in &mut e.methods {
                m.ret_ty = rewrite_type(&m.ret_ty, templates, subst, queue, seen);
                if let Some(t) = &m.throws_ty {
                    m.throws_ty = Some(rewrite_type(t, templates, subst, queue, seen));
                }
                for p in &mut m.params {
                    p.ty = rewrite_type(&p.ty, templates, subst, queue, seen);
                }
                rewrite_block(&mut m.body, templates, subst, self_rename, queue, seen);
            }
        }
    }
}

fn rewrite_type(
    ty: &TypeExpr,
    templates: &GenericTemplates,
    subst: &HashMap<String, TypeExpr>,
    queue: &mut VecDeque<(String, Vec<TypeExpr>)>,
    seen: &mut HashSet<String>,
) -> TypeExpr {
    match ty {
        TypeExpr::Void(s) => TypeExpr::Void(*s),
        TypeExpr::Dyn(n, args, s) => {
            if args.is_empty() {
                TypeExpr::Dyn(n.clone(), Vec::new(), *s)
            } else {
                let new_args: Vec<TypeExpr> = args
                    .iter()
                    .map(|a| rewrite_type(a, templates, subst, queue, seen))
                    .collect();
                if templates.contains(n) {
                    let mangled = mangle_generic_name(n, &new_args);
                    if seen.insert(mangled.clone()) {
                        queue.push_back((n.clone(), new_args));
                    }
                    TypeExpr::Dyn(mangled, Vec::new(), *s)
                } else {
                    TypeExpr::Dyn(n.clone(), new_args, *s)
                }
            }
        }
        TypeExpr::Named(n, s) => {
            if let Some(rep) = subst.get(n) {
                rewrite_type(rep, templates, &HashMap::new(), queue, seen)
            } else {
                TypeExpr::Named(n.clone(), *s)
            }
        }
        TypeExpr::Nullable(inner, s) => TypeExpr::Nullable(
            Box::new(rewrite_type(inner, templates, subst, queue, seen)),
            *s,
        ),
        TypeExpr::Ref {
            mutable,
            inner,
            span,
        } => TypeExpr::Ref {
            mutable: *mutable,
            inner: Box::new(rewrite_type(inner, templates, subst, queue, seen)),
            span: *span,
        },
        TypeExpr::Generic { name, args, span } => {
            let new_args: Vec<TypeExpr> = args
                .iter()
                .map(|a| rewrite_type(a, templates, subst, queue, seen))
                .collect();
            if templates.contains(name) {
                let mangled = mangle_generic_name(name, &new_args);
                if seen.insert(mangled.clone()) {
                    queue.push_back((name.clone(), new_args));
                }
                TypeExpr::Named(mangled, *span)
            } else {
                TypeExpr::Generic {
                    name: name.clone(),
                    args: new_args,
                    span: *span,
                }
            }
        }
        TypeExpr::Fn { params, ret, span } => TypeExpr::Fn {
            params: params
                .iter()
                .map(|p| rewrite_type(p, templates, subst, queue, seen))
                .collect(),
            ret: Box::new(rewrite_type(ret, templates, subst, queue, seen)),
            span: *span,
        },
    }
}

fn rewrite_block(
    block: &mut Block,
    templates: &GenericTemplates,
    subst: &HashMap<String, TypeExpr>,
    self_rename: Option<(&str, &str)>,
    queue: &mut VecDeque<(String, Vec<TypeExpr>)>,
    seen: &mut HashSet<String>,
) {
    for stmt in &mut block.stmts {
        rewrite_stmt(stmt, templates, subst, self_rename, queue, seen);
    }
}

fn rewrite_stmt(
    stmt: &mut Stmt,
    templates: &GenericTemplates,
    subst: &HashMap<String, TypeExpr>,
    self_rename: Option<(&str, &str)>,
    queue: &mut VecDeque<(String, Vec<TypeExpr>)>,
    seen: &mut HashSet<String>,
) {
    match stmt {
        Stmt::VarDecl { ty, init, .. } => {
            let mut enum_hint: Option<(String, String)> = None;
            if let Some(t) = ty {
                let orig_base = match t {
                    TypeExpr::Generic { name, .. } if templates.enums.contains_key(name) => {
                        Some(name.clone())
                    }
                    _ => None,
                };
                *t = rewrite_type(t, templates, subst, queue, seen);
                if let (Some(base), TypeExpr::Named(mangled, _)) = (orig_base, t.clone()) {
                    enum_hint = Some((base, mangled));
                }
            }
            let effective_rename = enum_hint
                .as_ref()
                .map(|(b, m)| (b.as_str(), m.as_str()))
                .or(self_rename);
            rewrite_expr(init, templates, subst, effective_rename, queue, seen);
        }
        Stmt::Assign { target, value, .. } => {
            match target {
                AssignTarget::Field { object, .. } => {
                    rewrite_expr(object, templates, subst, self_rename, queue, seen);
                }
                AssignTarget::Index { object, index, .. } => {
                    rewrite_expr(object, templates, subst, self_rename, queue, seen);
                    rewrite_expr(index, templates, subst, self_rename, queue, seen);
                }
                AssignTarget::Ident(..) => {}
            }
            rewrite_expr(value, templates, subst, self_rename, queue, seen);
        }
        Stmt::Return { value: Some(e), .. } | Stmt::Throw { value: e, .. } | Stmt::Expr(e, _) => {
            rewrite_expr(e, templates, subst, self_rename, queue, seen);
        }
        Stmt::Return { value: None, .. } => {}
        Stmt::TryCatch {
            try_block,
            catch_ty,
            catch_block,
            finally_block,
            ..
        } => {
            *catch_ty = rewrite_type(catch_ty, templates, subst, queue, seen);
            rewrite_block(try_block, templates, subst, self_rename, queue, seen);
            rewrite_block(catch_block, templates, subst, self_rename, queue, seen);
            if let Some(fb) = finally_block {
                rewrite_block(fb, templates, subst, self_rename, queue, seen);
            }
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            rewrite_expr(cond, templates, subst, self_rename, queue, seen);
            rewrite_block(then_branch, templates, subst, self_rename, queue, seen);
            if let Some(eb) = else_branch {
                rewrite_block(eb, templates, subst, self_rename, queue, seen);
            }
        }
        Stmt::While { cond, body, .. } => {
            rewrite_expr(cond, templates, subst, self_rename, queue, seen);
            rewrite_block(body, templates, subst, self_rename, queue, seen);
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
            ..
        } => {
            if let Some(i) = init {
                rewrite_stmt(i, templates, subst, self_rename, queue, seen);
            }
            if let Some(c) = cond {
                rewrite_expr(c, templates, subst, self_rename, queue, seen);
            }
            if let Some(s) = step {
                rewrite_stmt(s, templates, subst, self_rename, queue, seen);
            }
            rewrite_block(body, templates, subst, self_rename, queue, seen);
        }
        Stmt::ForEach {
            var_ty,
            iterable,
            body,
            ..
        } => {
            if let Some(t) = var_ty {
                *t = rewrite_type(t, templates, subst, queue, seen);
            }
            rewrite_expr(iterable, templates, subst, self_rename, queue, seen);
            rewrite_block(body, templates, subst, self_rename, queue, seen);
        }
        Stmt::Unsafe { body, .. } => {
            rewrite_block(body, templates, subst, self_rename, queue, seen);
        }
        Stmt::Break(_) | Stmt::Continue(_) | Stmt::EmitBlock { .. } => {}
        Stmt::Block(b) => rewrite_block(b, templates, subst, self_rename, queue, seen),
    }
}

fn rewrite_expr(
    expr: &mut Expr,
    templates: &GenericTemplates,
    subst: &HashMap<String, TypeExpr>,
    self_rename: Option<(&str, &str)>,
    queue: &mut VecDeque<(String, Vec<TypeExpr>)>,
    seen: &mut HashSet<String>,
) {
    match &mut expr.kind {
        ExprKind::New {
            class_name,
            type_args,
            args,
        } => {
            let new_targs: Vec<TypeExpr> = type_args
                .iter()
                .map(|t| rewrite_type(t, templates, subst, queue, seen))
                .collect();
            for a in args {
                rewrite_expr(a, templates, subst, self_rename, queue, seen);
            }
            if !new_targs.is_empty() && templates.classes.contains_key(class_name.as_str()) {
                let mangled = mangle_generic_name(class_name, &new_targs);
                if seen.insert(mangled.clone()) {
                    queue.push_back((class_name.clone(), new_targs));
                }
                *class_name = mangled;
                type_args.clear();
            } else {
                *type_args = new_targs;
            }
        }
        ExprKind::GenericType { name, type_args } => {
            let new_targs: Vec<TypeExpr> = type_args
                .iter()
                .map(|t| rewrite_type(t, templates, subst, queue, seen))
                .collect();
            if templates.contains(name) {
                let mangled = mangle_generic_name(name, &new_targs);
                if seen.insert(mangled.clone()) {
                    queue.push_back((name.clone(), new_targs));
                }
                expr.kind = ExprKind::Ident(mangled);
            } else {
                *type_args = new_targs;
            }
        }
        ExprKind::FieldAccess { object, .. } => {
            if let ExprKind::Ident(ref mut id) = object.kind {
                if let Some((base, mangled)) = self_rename {
                    if id == base {
                        *id = mangled.to_string();
                        return;
                    }
                }
            }
            rewrite_expr(object, templates, subst, self_rename, queue, seen);
        }
        ExprKind::SafeFieldAccess { object, .. } => {
            rewrite_expr(object, templates, subst, self_rename, queue, seen);
        }
        ExprKind::Call { callee, args } => {
            rewrite_expr(callee, templates, subst, self_rename, queue, seen);
            for a in args {
                rewrite_expr(a, templates, subst, self_rename, queue, seen);
            }
        }
        ExprKind::Switch { scrutinee, arms } => {
            rewrite_expr(scrutinee, templates, subst, self_rename, queue, seen);
            for arm in arms {
                match &mut arm.body {
                    SwitchBody::Expr(e) => {
                        rewrite_expr(e, templates, subst, self_rename, queue, seen)
                    }
                    SwitchBody::Block(b) => {
                        rewrite_block(b, templates, subst, self_rename, queue, seen)
                    }
                }
            }
        }
        ExprKind::Index { object, index } => {
            rewrite_expr(object, templates, subst, self_rename, queue, seen);
            rewrite_expr(index, templates, subst, self_rename, queue, seen);
        }
        ExprKind::ArrayLit(elems) => {
            for e in elems {
                rewrite_expr(e, templates, subst, self_rename, queue, seen);
            }
        }
        ExprKind::Binary { left, right, .. } | ExprKind::Elvis { left, right } => {
            rewrite_expr(left, templates, subst, self_rename, queue, seen);
            rewrite_expr(right, templates, subst, self_rename, queue, seen);
        }
        ExprKind::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            rewrite_expr(cond, templates, subst, self_rename, queue, seen);
            rewrite_expr(then_expr, templates, subst, self_rename, queue, seen);
            rewrite_expr(else_expr, templates, subst, self_rename, queue, seen);
        }
        ExprKind::Cast { expr: e, ty } => {
            rewrite_expr(e, templates, subst, self_rename, queue, seen);
            *ty = rewrite_type(ty, templates, subst, queue, seen);
        }
        ExprKind::Unary { expr: e, .. }
        | ExprKind::Borrow { expr: e, .. }
        | ExprKind::Await(e) => {
            rewrite_expr(e, templates, subst, self_rename, queue, seen);
        }
        ExprKind::Lambda { params, body } => {
            for (ty_opt, _) in params {
                if let Some(t) = ty_opt {
                    *t = rewrite_type(t, templates, subst, queue, seen);
                }
            }
            match body {
                LambdaBody::Expr(e) => rewrite_expr(e, templates, subst, self_rename, queue, seen),
                LambdaBody::Block(b) => {
                    rewrite_block(b, templates, subst, self_rename, queue, seen)
                }
            }
        }
        _ => {}
    }
}
