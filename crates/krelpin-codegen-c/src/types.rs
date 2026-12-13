use krelpin_mir::{MirBlock, MirProgram, MirStmt};
use krelpin_sema::{Ty, TypedExpr, TypedExprKind, TypedSwitchBody, VariantPayload};
use std::collections::BTreeSet;

pub fn c_type(ty: &Ty) -> String {
    match ty {
        Ty::Void => "void".to_string(),
        Ty::Byte => "uint8_t".to_string(),
        Ty::Char => "uint32_t".to_string(),
        Ty::Int => "int32_t".to_string(),
        Ty::Long => "int64_t".to_string(),
        Ty::Float32 => "float".to_string(),
        Ty::Float => "double".to_string(),
        Ty::Bool => "bool".to_string(),
        Ty::String => "KrpString".to_string(),
        Ty::Class(n) | Ty::Enum(n) => format!("Krp_{}", n),
        Ty::Dyn(n) => format!("KrpDyn_{}", n),
        Ty::Box(inner) => format!("{}*", c_type(inner)),
        Ty::Vec(inner) => format!("KrpVec_{}", c_mangle_inner(inner)),
        Ty::Map(k, v) => format!("KrpMap_{}_{}", c_mangle_inner(k), c_mangle_inner(v)),
        Ty::Set(inner) => format!("KrpSet_{}", c_mangle_inner(inner)),

        Ty::Nullable(inner) if matches!(inner.as_ref(), Ty::Box(_)) => c_type(inner),
        Ty::Nullable(inner) => format!("KrpOpt_{}", c_mangle_inner(inner)),
        Ty::Ref { inner, .. } if matches!(inner.as_ref(), Ty::Dyn(_)) => c_type(inner),
        Ty::Ref {
            mutable: false,
            inner,
        } => format!("const {}*", c_type(inner)),
        Ty::Ref {
            mutable: true,
            inner,
        } => format!("{}*", c_type(inner)),
        Ty::Fn { params, ret } => format!("KrpFn_{}", c_mangle_fn(params, ret)),
        Ty::Null | Ty::Error => "void*".to_string(),
    }
}

pub fn c_mangle_fn(params: &[Ty], ret: &Ty) -> String {
    let ps: Vec<String> = params.iter().map(c_mangle_inner).collect();
    if ps.is_empty() {
        format!("void__R_{}", c_mangle_inner(ret))
    } else {
        format!("{}__R_{}", ps.join("_"), c_mangle_inner(ret))
    }
}

pub fn c_mangle_inner(ty: &Ty) -> String {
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
        Ty::Dyn(n) => format!("Dyn_{}", n),
        Ty::Box(inner) => format!("Box_{}", c_mangle_inner(inner)),
        Ty::Vec(inner) => format!("Vec_{}", c_mangle_inner(inner)),
        Ty::Map(k, v) => format!("Map_{}_{}", c_mangle_inner(k), c_mangle_inner(v)),
        Ty::Set(inner) => format!("Set_{}", c_mangle_inner(inner)),
        Ty::Nullable(inner) => format!("Opt_{}", c_mangle_inner(inner)),
        Ty::Ref { mutable, inner } => format!(
            "{}_{}",
            if *mutable { "MutRef" } else { "Ref" },
            c_mangle_inner(inner)
        ),
        Ty::Fn { params, ret } => format!("Fn_{}", c_mangle_fn(params, ret)),
        _ => "unknown".to_string(),
    }
}

pub fn c_result_type(ret_ty: &Ty, err_ty: &Ty) -> String {
    format!(
        "KrpRes_{}__{}",
        c_mangle_inner(ret_ty),
        c_mangle_inner(err_ty)
    )
}

pub fn collect_result_types(prog: &MirProgram) -> Vec<(String, Ty, Ty)> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    let mut result = Vec::new();
    for f in &prog.functions {
        if let Some(err_ty) = &f.throws_ty {
            let name = c_result_type(&f.ret_ty, err_ty);
            if set.insert(name.clone()) {
                result.push((name, f.ret_ty.clone(), err_ty.clone()));
            }
        }
    }
    result
}

pub fn collect_box_types(prog: &MirProgram) -> Vec<(String, Ty)> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    let mut result = Vec::new();
    let mut visit_ty = |ty: &Ty| {
        let base = match ty.deref_ty() {
            Ty::Nullable(inner) => inner.as_ref(),
            other => other,
        };
        if let Ty::Box(inner) = base {
            let key = c_mangle_inner(inner);
            if set.insert(key.clone()) {
                result.push((key, (**inner).clone()));
            }
        }
    };
    for c in &prog.classes {
        for (_, t) in &c.fields {
            visit_ty(t);
        }
    }
    for e in &prog.enums {
        for v in &e.variants {
            if let VariantPayload::Tuple(fs) = &v.payload {
                for (_, t) in fs {
                    visit_ty(t);
                }
            }
        }
    }
    for sf in &prog.static_fields {
        visit_ty(&sf.ty);
        collect_from_expr(&sf.init, &mut visit_ty);
    }
    for l in &prog.lambdas {
        visit_ty(&l.ret_ty);
        for (_, t) in &l.captures {
            visit_ty(t);
        }
        for (_, t) in &l.params {
            visit_ty(t);
        }
        collect_from_block(&l.body, &mut visit_ty);
    }
    for f in &prog.functions {
        visit_ty(&f.ret_ty);
        for (_, t) in &f.params {
            visit_ty(t);
        }
        collect_from_block(&f.body, &mut visit_ty);
    }
    result
}

pub fn collect_vec_types(prog: &MirProgram) -> Vec<(String, Ty)> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    let mut result = Vec::new();
    fn walk_vec(ty: &Ty, set: &mut BTreeSet<String>, result: &mut Vec<(String, Ty)>) {
        match ty.deref_ty() {
            Ty::Vec(inner) | Ty::Set(inner) => {
                let key = c_mangle_inner(inner);
                if set.insert(key.clone()) {
                    result.push((key, (**inner).clone()));
                }
                walk_vec(inner, set, result);
            }
            Ty::Map(k, v) => {
                for t in [k.as_ref(), v.as_ref()] {
                    let key = c_mangle_inner(t);
                    if set.insert(key.clone()) {
                        result.push((key, t.clone()));
                    }
                    walk_vec(t, set, result);
                }
            }
            Ty::Nullable(inner) | Ty::Box(inner) => {
                walk_vec(inner, set, result);
            }
            _ => {}
        }
    }
    let mut visit_ty = |ty: &Ty| {
        walk_vec(ty, &mut set, &mut result);
    };
    for c in &prog.classes {
        for (_, t) in &c.fields {
            visit_ty(t);
        }
    }
    for e in &prog.enums {
        for v in &e.variants {
            if let VariantPayload::Tuple(fs) = &v.payload {
                for (_, t) in fs {
                    visit_ty(t);
                }
            }
        }
    }
    for sf in &prog.static_fields {
        visit_ty(&sf.ty);
        collect_from_expr(&sf.init, &mut visit_ty);
    }
    for l in &prog.lambdas {
        visit_ty(&l.ret_ty);
        for (_, t) in &l.captures {
            visit_ty(t);
        }
        for (_, t) in &l.params {
            visit_ty(t);
        }
        collect_from_block(&l.body, &mut visit_ty);
    }
    for f in &prog.functions {
        visit_ty(&f.ret_ty);
        for (_, t) in &f.params {
            visit_ty(t);
        }
        collect_from_block(&f.body, &mut visit_ty);
    }
    result
}

pub fn collect_map_types(prog: &MirProgram) -> Vec<(String, Ty, Ty)> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    let mut result = Vec::new();
    let mut visit_ty = |ty: &Ty| {
        if let Ty::Map(k, v) = ty.deref_ty() {
            let key = format!("{}_{}", c_mangle_inner(k), c_mangle_inner(v));
            if set.insert(key.clone()) {
                result.push((key, (**k).clone(), (**v).clone()));
            }
        }
    };
    for c in &prog.classes {
        for (_, t) in &c.fields {
            visit_ty(t);
        }
    }
    for sf in &prog.static_fields {
        visit_ty(&sf.ty);
        collect_from_expr(&sf.init, &mut visit_ty);
    }
    for l in &prog.lambdas {
        visit_ty(&l.ret_ty);
        for (_, t) in &l.params {
            visit_ty(t);
        }
        collect_from_block(&l.body, &mut visit_ty);
    }
    for f in &prog.functions {
        visit_ty(&f.ret_ty);
        for (_, t) in &f.params {
            visit_ty(t);
        }
        collect_from_block(&f.body, &mut visit_ty);
    }
    result
}

pub fn collect_set_types(prog: &MirProgram) -> Vec<(String, Ty)> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    let mut result = Vec::new();
    let mut visit_ty = |ty: &Ty| {
        if let Ty::Set(inner) = ty.deref_ty() {
            let key = c_mangle_inner(inner);
            if set.insert(key.clone()) {
                result.push((key, (**inner).clone()));
            }
        }
    };
    for c in &prog.classes {
        for (_, t) in &c.fields {
            visit_ty(t);
        }
    }
    for sf in &prog.static_fields {
        visit_ty(&sf.ty);
        collect_from_expr(&sf.init, &mut visit_ty);
    }
    for l in &prog.lambdas {
        visit_ty(&l.ret_ty);
        for (_, t) in &l.params {
            visit_ty(t);
        }
        collect_from_block(&l.body, &mut visit_ty);
    }
    for f in &prog.functions {
        visit_ty(&f.ret_ty);
        for (_, t) in &f.params {
            visit_ty(t);
        }
        collect_from_block(&f.body, &mut visit_ty);
    }
    result
}

pub fn collect_fn_types(prog: &MirProgram) -> Vec<(String, Vec<Ty>, Ty)> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    let mut result = Vec::new();
    let mut visit_ty = |ty: &Ty| {
        if let Ty::Fn { params, ret } = ty.deref_ty() {
            let key = c_mangle_fn(params, ret);
            if set.insert(key.clone()) {
                result.push((key, params.clone(), (**ret).clone()));
            }
        }
    };
    for c in &prog.classes {
        for (_, t) in &c.fields {
            visit_ty(t);
        }
    }
    for sf in &prog.static_fields {
        visit_ty(&sf.ty);
        collect_from_expr(&sf.init, &mut visit_ty);
    }
    for l in &prog.lambdas {
        let fn_ty = Ty::Fn {
            params: l.params.iter().map(|(_, t)| t.clone()).collect(),
            ret: Box::new(l.ret_ty.clone()),
        };
        visit_ty(&fn_ty);
        collect_from_block(&l.body, &mut visit_ty);
    }
    for f in &prog.functions {
        visit_ty(&f.ret_ty);
        for (_, t) in &f.params {
            visit_ty(t);
        }
        collect_from_block(&f.body, &mut visit_ty);
    }
    result
}

pub fn collect_nullable_types(prog: &MirProgram) -> Vec<(String, Ty)> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    let mut result = Vec::new();

    fn record_opt(ty: &Ty, set: &mut BTreeSet<String>, result: &mut Vec<(String, Ty)>) {
        if !matches!(ty, Ty::Box(_)) {
            let key = c_mangle_inner(ty);
            if set.insert(key.clone()) {
                result.push((key, ty.clone()));
            }
        }
    }

    fn walk_nullable(ty: &Ty, set: &mut BTreeSet<String>, result: &mut Vec<(String, Ty)>) {
        match ty.deref_ty() {
            Ty::Vec(inner) | Ty::Set(inner) => {
                record_opt(inner, set, result);
                walk_nullable(inner, set, result);
            }
            Ty::Map(k, v) => {
                record_opt(k, set, result);
                record_opt(v, set, result);
                walk_nullable(k, set, result);
                walk_nullable(v, set, result);
            }
            Ty::Nullable(inner) => {
                record_opt(inner, set, result);
                walk_nullable(inner, set, result);
            }
            Ty::Box(inner) => {
                walk_nullable(inner, set, result);
            }
            _ => {}
        }
    }

    let mut visit_ty = |ty: &Ty| {
        walk_nullable(ty, &mut set, &mut result);
    };

    for c in &prog.classes {
        for (_, t) in &c.fields {
            visit_ty(t);
        }
    }
    for e in &prog.enums {
        for v in &e.variants {
            match &v.payload {
                VariantPayload::Unit => {}
                VariantPayload::Tuple(fs) => {
                    for (_, t) in fs {
                        visit_ty(t);
                    }
                }
            }
        }
    }
    for sf in &prog.static_fields {
        visit_ty(&sf.ty);
        collect_from_expr(&sf.init, &mut visit_ty);
    }
    for l in &prog.lambdas {
        visit_ty(&l.ret_ty);
        for (_, t) in &l.captures {
            visit_ty(t);
        }
        for (_, t) in &l.params {
            visit_ty(t);
        }
        collect_from_block(&l.body, &mut visit_ty);
    }
    for f in &prog.functions {
        visit_ty(&f.ret_ty);
        for (_, t) in &f.params {
            visit_ty(t);
        }
        collect_from_block(&f.body, &mut visit_ty);
    }

    result
}

fn collect_from_block(block: &MirBlock, visit_ty: &mut impl FnMut(&Ty)) {
    for stmt in &block.stmts {
        match stmt {
            MirStmt::VarDecl { ty, init, .. } => {
                visit_ty(ty);
                collect_from_expr(init, visit_ty);
            }
            MirStmt::Assign { value, .. } => collect_from_expr(value, visit_ty),
            MirStmt::Return(Some(e)) | MirStmt::Throw(e) | MirStmt::Expr(e) => {
                collect_from_expr(e, visit_ty)
            }
            MirStmt::TryCatch {
                try_block,
                catch_ty,
                catch_block,
                finally_block,
                ..
            } => {
                visit_ty(catch_ty);
                collect_from_block(try_block, visit_ty);
                collect_from_block(catch_block, visit_ty);
                if let Some(fb) = finally_block {
                    collect_from_block(fb, visit_ty);
                }
            }
            MirStmt::If {
                cond,
                then_branch,
                else_branch,
            } => {
                collect_from_expr(cond, visit_ty);
                collect_from_block(then_branch, visit_ty);
                if let Some(eb) = else_branch {
                    collect_from_block(eb, visit_ty);
                }
            }
            MirStmt::While { cond, body } => {
                collect_from_expr(cond, visit_ty);
                collect_from_block(body, visit_ty);
            }
            MirStmt::For {
                init,
                cond,
                step,
                body,
            } => {
                if let Some(i) = init {
                    collect_from_block(&MirBlock { stmts: vec![(**i).clone()] }, visit_ty);
                }
                if let Some(c) = cond {
                    collect_from_expr(c, visit_ty);
                }
                if let Some(s) = step {
                    collect_from_block(&MirBlock { stmts: vec![(**s).clone()] }, visit_ty);
                }
                collect_from_block(body, visit_ty);
            }
            MirStmt::Block(b) => collect_from_block(b, visit_ty),
            MirStmt::Return(None)
            | MirStmt::Break
            | MirStmt::Continue
            | MirStmt::Drop { .. } => {}
        }
    }
}

fn collect_from_expr(expr: &TypedExpr, visit_ty: &mut impl FnMut(&Ty)) {
    visit_ty(&expr.ty);
    match &expr.kind {
        TypedExprKind::New { args, .. }
        | TypedExprKind::StaticCall { args, .. }
        | TypedExprKind::ExternCall { args, .. }
        | TypedExprKind::EnumTuple { args, .. } => {
            for a in args {
                collect_from_expr(a, visit_ty);
            }
        }
        TypedExprKind::MethodCall { receiver, args, .. } => {
            collect_from_expr(receiver, visit_ty);
            for a in args {
                collect_from_expr(a, visit_ty);
            }
        }
        TypedExprKind::StringMethod { receiver, args, .. }
        | TypedExprKind::IntMethod { receiver, args, .. }
        | TypedExprKind::FloatMethod { receiver, args, .. }
        | TypedExprKind::VecMethod { receiver, args, .. }
        | TypedExprKind::MapMethod { receiver, args, .. }
        | TypedExprKind::SetMethod { receiver, args, .. }
        | TypedExprKind::DynMethodCall { receiver, args, .. } => {
            collect_from_expr(receiver, visit_ty);
            for a in args {
                collect_from_expr(a, visit_ty);
            }
        }
        TypedExprKind::MakeDyn { expr: e, .. } => collect_from_expr(e, visit_ty),
        TypedExprKind::Switch { scrutinee, arms, .. } => {
            collect_from_expr(scrutinee, visit_ty);
            for arm in arms {
                match &arm.body {
                    TypedSwitchBody::Expr(e) => collect_from_expr(e, visit_ty),
                    TypedSwitchBody::Block(b) => {
                        for s in &b.stmts {
                            collect_from_typed_stmt(s, visit_ty);
                        }
                    }
                }
            }
        }
        TypedExprKind::Index { object, index } => {
            collect_from_expr(object, visit_ty);
            collect_from_expr(index, visit_ty);
        }
        TypedExprKind::ArrayLit { elems, .. } => {
            for e in elems {
                collect_from_expr(e, visit_ty);
            }
        }
        TypedExprKind::FnCall { callee, args } => {
            collect_from_expr(callee, visit_ty);
            for a in args {
                collect_from_expr(a, visit_ty);
            }
        }
        TypedExprKind::Binary { left, right, .. }
        | TypedExprKind::StringConcat { left, right }
        | TypedExprKind::Elvis { left, right } => {
            collect_from_expr(left, visit_ty);
            collect_from_expr(right, visit_ty);
        }
        TypedExprKind::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            collect_from_expr(cond, visit_ty);
            collect_from_expr(then_expr, visit_ty);
            collect_from_expr(else_expr, visit_ty);
        }
        TypedExprKind::Cast { expr: e, .. } => collect_from_expr(e, visit_ty),
        TypedExprKind::BoxNew { value: e, .. }
        | TypedExprKind::BoxUnbox { expr: e, .. }
        | TypedExprKind::BoxBorrow { expr: e, .. }
        | TypedExprKind::SafeFieldAccess { object: e, .. }
        | TypedExprKind::FieldAccess { object: e, .. } => collect_from_expr(e, visit_ty),
        TypedExprKind::SysCall { args, .. } => {
            for a in args {
                collect_from_expr(a, visit_ty);
            }
        }
        TypedExprKind::Unary { expr: e, .. }
        | TypedExprKind::Borrow { expr: e, .. }
        | TypedExprKind::WrapNullable(e) => collect_from_expr(e, visit_ty),
        _ => {}
    }
}

fn collect_from_typed_stmt(stmt: &krelpin_sema::TypedStmt, visit_ty: &mut impl FnMut(&Ty)) {
    use krelpin_sema::TypedStmt;
    match stmt {
        TypedStmt::VarDecl { ty, init, .. } => {
            visit_ty(ty);
            collect_from_expr(init, visit_ty);
        }
        TypedStmt::Assign { value, .. } => collect_from_expr(value, visit_ty),
        TypedStmt::Return(Some(e)) | TypedStmt::Throw(e) | TypedStmt::Expr(e) => {
            collect_from_expr(e, visit_ty)
        }
        TypedStmt::TryCatch {
            try_block,
            catch_ty,
            catch_block,
            finally_block,
            ..
        } => {
            visit_ty(catch_ty);
            for s in &try_block.stmts {
                collect_from_typed_stmt(s, visit_ty);
            }
            for s in &catch_block.stmts {
                collect_from_typed_stmt(s, visit_ty);
            }
            if let Some(fb) = finally_block {
                for s in &fb.stmts {
                    collect_from_typed_stmt(s, visit_ty);
                }
            }
        }
        TypedStmt::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_from_expr(cond, visit_ty);
            for s in &then_branch.stmts {
                collect_from_typed_stmt(s, visit_ty);
            }
            if let Some(eb) = else_branch {
                for s in &eb.stmts {
                    collect_from_typed_stmt(s, visit_ty);
                }
            }
        }
        TypedStmt::While { cond, body } => {
            collect_from_expr(cond, visit_ty);
            for s in &body.stmts {
                collect_from_typed_stmt(s, visit_ty);
            }
        }
        TypedStmt::For {
            init,
            cond,
            step,
            body,
        } => {
            if let Some(i) = init {
                collect_from_typed_stmt(i, visit_ty);
            }
            if let Some(c) = cond {
                collect_from_expr(c, visit_ty);
            }
            if let Some(s) = step {
                collect_from_typed_stmt(s, visit_ty);
            }
            for s in &body.stmts {
                collect_from_typed_stmt(s, visit_ty);
            }
        }
        TypedStmt::Block(b) => {
            for s in &b.stmts {
                collect_from_typed_stmt(s, visit_ty);
            }
        }
        TypedStmt::Return(None) | TypedStmt::Break | TypedStmt::Continue => {}
    }
}
