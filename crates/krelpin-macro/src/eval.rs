use crate::template::{
    format_type_expr, interpolate_template, parse_and_collect_siblings, parse_and_inject_members,
    parse_stmts_fragment,
};
use krelpin_ast::*;
use krelpin_span::{Diagnostic, Span};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub(crate) enum MacroVal {
    Void,
    Int(i64),
    Bool(bool),
    Str(String),
    Field { name: String, ty: String },
    List(Vec<MacroVal>),
}

impl MacroVal {
    fn as_str(&self) -> String {
        match self {
            MacroVal::Str(s) => s.clone(),
            MacroVal::Int(n) => n.to_string(),
            MacroVal::Bool(b) => b.to_string(),
            MacroVal::Field { name, .. } => name.clone(),
            MacroVal::Void | MacroVal::List(_) => String::new(),
        }
    }
}

pub(crate) fn run_class_macro(
    mdecl: &MacroDecl,
    ann: &Annotation,
    target: &mut ClassDecl,
    siblings: &mut Vec<Item>,
    routes: &mut Vec<(String, String, String)>,
    source: &str,
    errors: &mut Vec<Diagnostic>,
) {
    let Some(hook) = mdecl.hooks.iter().find(|h| h.name == "onClass") else {
        errors.push(Diagnostic::error(
            format!(
                "macro '@{}' cannot be applied to a class (missing 'onClass' hook)",
                mdecl.name
            ),
            ann.span,
        ));
        return;
    };

    let ctx_name = hook
        .params
        .first()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "ctx".to_string());

    let mut interp = MacroInterpreter::new(
        mdecl,
        ann,
        source,
        target.name.clone(),
        String::new(),
        None,
    );
    interp.exec_constructor();
    interp.exec_block(&hook.body, &ctx_name, target, siblings, routes, errors);
}

pub(crate) fn run_method_macro(
    mdecl: &MacroDecl,
    ann: &Annotation,
    symbol: &str,
    target_class: &mut ClassDecl,
    siblings: &mut Vec<Item>,
    routes: &mut Vec<(String, String, String)>,
    source: &str,
    errors: &mut Vec<Diagnostic>,
) {
    let Some(hook) = mdecl.hooks.iter().find(|h| h.name == "onMethod") else {
        errors.push(Diagnostic::error(
            format!(
                "macro '@{}' cannot be applied to a method (missing 'onMethod' hook)",
                mdecl.name
            ),
            ann.span,
        ));
        return;
    };

    let ctx_name = hook
        .params
        .first()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "ctx".to_string());

    let mut interp = MacroInterpreter::new(
        mdecl,
        ann,
        source,
        target_class.name.clone(),
        symbol.to_string(),
        None,
    );
    interp.exec_constructor();
    interp.exec_block(&hook.body, &ctx_name, target_class, siblings, routes, errors);
}

pub(crate) fn run_constructor_macro(
    mdecl: &MacroDecl,
    ann: &Annotation,
    ctor_idx: usize,
    target_class: &mut ClassDecl,
    siblings: &mut Vec<Item>,
    routes: &mut Vec<(String, String, String)>,
    source: &str,
    errors: &mut Vec<Diagnostic>,
) {
    let Some(hook) = mdecl.hooks.iter().find(|h| h.name == "onConstructor") else {
        errors.push(Diagnostic::error(
            format!(
                "macro '@{}' cannot be applied to a constructor (missing 'onConstructor' hook)",
                mdecl.name
            ),
            ann.span,
        ));
        return;
    };

    let ctx_name = hook
        .params
        .first()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "ctx".to_string());

    let mut interp = MacroInterpreter::new(
        mdecl,
        ann,
        source,
        target_class.name.clone(),
        format!("{}.<init>", target_class.name),
        Some(ctor_idx),
    );
    interp.exec_constructor();
    interp.exec_block(&hook.body, &ctx_name, target_class, siblings, routes, errors);
}

struct MacroInterpreter<'a> {
    mdecl: &'a MacroDecl,
    ann: &'a Annotation,
    source: &'a str,
    class_name: String,
    method_symbol: String,
    ctor_idx: Option<usize>,
    this_fields: HashMap<String, MacroVal>,
    env: HashMap<String, MacroVal>,
}

impl<'a> MacroInterpreter<'a> {
    fn new(
        mdecl: &'a MacroDecl,
        ann: &'a Annotation,
        source: &'a str,
        class_name: String,
        method_symbol: String,
        ctor_idx: Option<usize>,
    ) -> Self {
        Self {
            mdecl,
            ann,
            source,
            class_name,
            method_symbol,
            ctor_idx,
            this_fields: HashMap::new(),
            env: HashMap::new(),
        }
    }

    fn exec_constructor(&mut self) {
        let Some(ctor) = self.mdecl.constructors.first() else {
            return;
        };
        let mut arg_vals = Vec::new();
        for arg in &self.ann.args {
            arg_vals.push(self.eval_expr_pure(arg));
        }
        for (p, val) in ctor.params.iter().zip(arg_vals.into_iter()) {
            self.env.insert(p.name.clone(), val);
        }
        for stmt in &ctor.body.stmts {
            if let Stmt::Assign {
                target: AssignTarget::Field { object, field, .. },
                value,
                ..
            } = stmt
            {
                if matches!(object.kind, ExprKind::This) {
                    let v = self.eval_expr_pure(value);
                    self.this_fields.insert(field.clone(), v);
                }
            }
        }
        self.env.clear();
    }

    fn exec_block(
        &mut self,
        block: &Block,
        ctx_name: &str,
        target: &mut ClassDecl,
        siblings: &mut Vec<Item>,
        routes: &mut Vec<(String, String, String)>,
        errors: &mut Vec<Diagnostic>,
    ) {
        for stmt in &block.stmts {
            self.exec_stmt(stmt, ctx_name, target, siblings, routes, errors);
        }
    }

    fn exec_stmt(
        &mut self,
        stmt: &Stmt,
        ctx_name: &str,
        target: &mut ClassDecl,
        siblings: &mut Vec<Item>,
        routes: &mut Vec<(String, String, String)>,
        errors: &mut Vec<Diagnostic>,
    ) {
        match stmt {
            Stmt::VarDecl { name, init, .. } => {
                let val = self.eval_expr(init, ctx_name, target, routes);
                self.env.insert(name.clone(), val);
            }
            Stmt::Assign { target: tgt, value, .. } => {
                let val = self.eval_expr(value, ctx_name, target, routes);
                if let AssignTarget::Ident(n, _) = tgt {
                    self.env.insert(n.clone(), val);
                }
            }
            Stmt::ForEach {
                var_name,
                iterable,
                body,
                ..
            } => {
                let iter_val = self.eval_expr(iterable, ctx_name, target, routes);
                if let MacroVal::List(items) = iter_val {
                    for item in items {
                        self.env.insert(var_name.clone(), item);
                        self.exec_block(body, ctx_name, target, siblings, routes, errors);
                    }
                    self.env.remove(var_name);
                }
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                if matches!(
                    self.eval_expr(cond, ctx_name, target, routes),
                    MacroVal::Bool(true)
                ) {
                    self.exec_block(then_branch, ctx_name, target, siblings, routes, errors);
                } else if let Some(eb) = else_branch {
                    self.exec_block(eb, ctx_name, target, siblings, routes, errors);
                }
            }
            Stmt::EmitBlock {
                method,
                template_span,
                span,
                ..
            } => {
                let raw = self
                    .source
                    .get(template_span.start..template_span.end)
                    .unwrap_or("");
                let rendered = interpolate_template(raw, &self.env);
                if method == "emit" {
                    parse_and_inject_members(&rendered, target, *span, errors);
                } else if method == "emitSibling" {
                    parse_and_collect_siblings(&rendered, siblings, *span, errors);
                } else if method == "prepend" {
                    if let Some(cidx) = self.ctor_idx {
                        let stmts = parse_stmts_fragment(&rendered, *span, errors);
                        if let Some(ctor) = target.constructors.get_mut(cidx) {
                            let mut combined = stmts;
                            combined.append(&mut ctor.body.stmts);
                            ctor.body.stmts = combined;
                        }
                    }
                } else if method == "append" {
                    if let Some(cidx) = self.ctor_idx {
                        let stmts = parse_stmts_fragment(&rendered, *span, errors);
                        if let Some(ctor) = target.constructors.get_mut(cidx) {
                            ctor.body.stmts.extend(stmts);
                        }
                    }
                }
            }
            Stmt::Block(b) => self.exec_block(b, ctx_name, target, siblings, routes, errors),
            Stmt::Expr(e, _) => {
                self.eval_expr(e, ctx_name, target, routes);
            }
            _ => {}
        }
    }

    fn eval_expr_pure(&self, expr: &Expr) -> MacroVal {
        match &expr.kind {
            ExprKind::IntLit(v) => MacroVal::Int(*v),
            ExprKind::BoolLit(b) => MacroVal::Bool(*b),
            ExprKind::StringLit(s) => MacroVal::Str(s.clone()),
            ExprKind::Ident(n) => self.env.get(n).cloned().unwrap_or(MacroVal::Void),
            ExprKind::FieldAccess { object, field } => {
                if matches!(object.kind, ExprKind::This) {
                    self.this_fields.get(field).cloned().unwrap_or(MacroVal::Void)
                } else {
                    match self.eval_expr_pure(object) {
                        MacroVal::Field { name, ty } => match field.as_str() {
                            "name" => MacroVal::Str(name),
                            "type" => MacroVal::Str(ty),
                            _ => MacroVal::Void,
                        },
                        _ => MacroVal::Void,
                    }
                }
            }
            ExprKind::Binary {
                op: BinOp::Add,
                left,
                right,
            } => {
                let l = self.eval_expr_pure(left);
                let r = self.eval_expr_pure(right);
                match (l, r) {
                    (MacroVal::Int(a), MacroVal::Int(b)) => MacroVal::Int(a + b),
                    (a, b) => MacroVal::Str(format!("{}{}", a.as_str(), b.as_str())),
                }
            }
            _ => MacroVal::Void,
        }
    }

    fn eval_expr(
        &mut self,
        expr: &Expr,
        ctx_name: &str,
        target: &ClassDecl,
        routes: &mut Vec<(String, String, String)>,
    ) -> MacroVal {
        match &expr.kind {
            ExprKind::IntLit(v) => MacroVal::Int(*v),
            ExprKind::BoolLit(b) => MacroVal::Bool(*b),
            ExprKind::StringLit(s) => MacroVal::Str(s.clone()),
            ExprKind::Ident(n) => self.env.get(n).cloned().unwrap_or(MacroVal::Void),
            ExprKind::FieldAccess { object, field } => {
                if matches!(object.kind, ExprKind::This) {
                    return self.this_fields.get(field).cloned().unwrap_or(MacroVal::Void);
                }
                match self.eval_expr(object, ctx_name, target, routes) {
                    MacroVal::Field { name, ty } => match field.as_str() {
                        "name" => MacroVal::Str(name),
                        "type" => MacroVal::Str(ty),
                        _ => MacroVal::Void,
                    },
                    _ => MacroVal::Void,
                }
            }
            ExprKind::Call { callee, args } => {
                if let ExprKind::FieldAccess { object, field } = &callee.kind {

                    if let ExprKind::Ident(cls) = &object.kind {
                        if cls == "Compiler" && field == "registerRoute" && args.len() == 3 {
                            let m = self.eval_expr(&args[0], ctx_name, target, routes).as_str();
                            let p = self.eval_expr(&args[1], ctx_name, target, routes).as_str();
                            let s = self.eval_expr(&args[2], ctx_name, target, routes).as_str();
                            routes.push((m, p, s));
                            return MacroVal::Void;
                        }

                        if cls == ctx_name {
                            return match field.as_str() {
                                "name" => MacroVal::Str(self.class_name.clone()),
                                "symbol" => MacroVal::Str(self.method_symbol.clone()),
                                "fields" => MacroVal::List(
                                    target
                                        .fields
                                        .iter()
                                        .map(|f| MacroVal::Field {
                                            name: f.name.clone(),
                                            ty: format_type_expr(&f.ty),
                                        })
                                        .collect(),
                                ),
                                "params" => {
                                    let ps = self
                                        .ctor_idx
                                        .and_then(|i| target.constructors.get(i))
                                        .map(|c| {
                                            c.params
                                                .iter()
                                                .map(|p| MacroVal::Field {
                                                    name: p.name.clone(),
                                                    ty: format_type_expr(&p.ty),
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    MacroVal::List(ps)
                                }
                                _ => MacroVal::Void,
                            };
                        }
                    }

                    let recv = self.eval_expr(object, ctx_name, target, routes);
                    if let MacroVal::Str(s) = recv {
                        return match field.as_str() {
                            "capitalize" => MacroVal::Str(capitalize(&s)),
                            "toLower" => MacroVal::Str(s.to_lowercase()),
                            "toUpper" => MacroVal::Str(s.to_uppercase()),
                            _ => MacroVal::Void,
                        };
                    }
                }
                MacroVal::Void
            }
            ExprKind::Binary { op, left, right } => {
                let l = self.eval_expr(left, ctx_name, target, routes);
                let r = self.eval_expr(right, ctx_name, target, routes);
                match op {
                    BinOp::Add => match (l, r) {
                        (MacroVal::Int(a), MacroVal::Int(b)) => MacroVal::Int(a + b),
                        (a, b) => MacroVal::Str(format!("{}{}", a.as_str(), b.as_str())),
                    },
                    BinOp::Eq => MacroVal::Bool(l.as_str() == r.as_str()),
                    BinOp::Neq => MacroVal::Bool(l.as_str() != r.as_str()),
                    _ => MacroVal::Void,
                }
            }
            _ => MacroVal::Void,
        }
    }
}

pub(crate) fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

#[allow(dead_code)]
fn _span_use(_s: Span) {}
