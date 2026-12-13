use crate::eval::MacroVal;
use krelpin_ast::{ClassDecl, Item, TypeExpr};
use krelpin_lexer::lex;
use krelpin_parser::parse;
use krelpin_span::{Diagnostic, Span};
use std::collections::HashMap;

pub(crate) fn format_type_expr(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Void(_) => "void".to_string(),
        TypeExpr::Named(n, _) => n.clone(),
        TypeExpr::Dyn(n, args, _) => {
            if args.is_empty() {
                format!("dyn {}", n)
            } else {
                let ps: Vec<String> = args.iter().map(format_type_expr).collect();
                format!("dyn {}<{}>", n, ps.join(", "))
            }
        }
        TypeExpr::Nullable(inner, _) => format!("{}?", format_type_expr(inner)),
        TypeExpr::Ref { mutable, inner, .. } => {
            if *mutable {
                format!("&mut {}", format_type_expr(inner))
            } else {
                format!("&{}", format_type_expr(inner))
            }
        }
        TypeExpr::Generic { name, args, .. } => {
            let parts: Vec<String> = args.iter().map(format_type_expr).collect();
            format!("{}<{}>", name, parts.join(", "))
        }
        TypeExpr::Fn { params, ret, .. } => {
            let parts: Vec<String> = params.iter().map(format_type_expr).collect();
            format!("Fn<({}) -> {}>", parts.join(", "), format_type_expr(ret))
        }
    }
}

pub(crate) fn interpolate_template(
    raw: &str,
    env: &HashMap<String, MacroVal>,
) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(close_rel) = raw[i + 1..].find('}') {
                let candidate = &raw[i + 1..i + 1 + close_rel];
                if let Some(val) = lookup_placeholder(candidate.trim(), env) {
                    out.push_str(&val);
                    i = i + 1 + close_rel + 1;
                    continue;
                }
            }
        }
        let ch = raw[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn lookup_placeholder(expr: &str, env: &HashMap<String, MacroVal>) -> Option<String> {
    if expr.is_empty() || expr.contains('\n') || expr.contains(';') || expr.contains(' ') {
        return None;
    }
    if let Some((var, field)) = expr.split_once('.') {
        match env.get(var)? {
            MacroVal::Field { name, ty } => match field {
                "name" => Some(name.clone()),
                "type" => Some(ty.clone()),
                _ => None,
            },
            _ => None,
        }
    } else {
        match env.get(expr)? {
            MacroVal::Str(s) => Some(s.clone()),
            MacroVal::Int(n) => Some(n.to_string()),
            MacroVal::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }
}

pub(crate) fn parse_and_inject_members(
    code: &str,
    target_class: &mut ClassDecl,
    span: Span,
    errors: &mut Vec<Diagnostic>,
) {
    let wrapped = format!("public class {} {{\n{}\n}}\n", target_class.name, code);
    let tokens = match lex(&wrapped) {
        Ok(t) => t,
        Err(errs) => {
            for e in errs {
                errors.push(Diagnostic::error(
                    format!("macro emit lex error: {}", e.message),
                    span,
                ));
            }
            return;
        }
    };
    let prog = match parse(&tokens) {
        Ok(p) => p,
        Err(errs) => {
            for e in errs {
                errors.push(Diagnostic::error(
                    format!("macro emit parse error: {}", e.message),
                    span,
                ));
            }
            return;
        }
    };

    if let Some(Item::Class(gen_cls)) = prog.items.into_iter().next() {
        target_class.fields.extend(gen_cls.fields);
        target_class.constructors.extend(gen_cls.constructors);
        target_class.methods.extend(gen_cls.methods);
        target_class.nested_classes.extend(gen_cls.nested_classes);
    }
}

pub(crate) fn parse_stmts_fragment(
    code: &str,
    span: Span,
    errors: &mut Vec<Diagnostic>,
) -> Vec<krelpin_ast::Stmt> {
    let wrapped = format!(
        "public class __KrpMacroFrag {{\n    public static void __f() {{\n{}\n    }}\n}}\n",
        code
    );
    let tokens = match lex(&wrapped) {
        Ok(t) => t,
        Err(errs) => {
            for e in errs {
                errors.push(Diagnostic::error(
                    format!("macro constructor stmt lex error: {}", e.message),
                    span,
                ));
            }
            return Vec::new();
        }
    };
    let prog = match parse(&tokens) {
        Ok(p) => p,
        Err(errs) => {
            for e in errs {
                errors.push(Diagnostic::error(
                    format!("macro constructor stmt parse error: {}", e.message),
                    span,
                ));
            }
            return Vec::new();
        }
    };
    if let Some(Item::Class(cls)) = prog.items.into_iter().next() {
        if let Some(m) = cls.methods.into_iter().next() {
            return m.body.stmts;
        }
    }
    Vec::new()
}

pub(crate) fn parse_and_collect_siblings(
    code: &str,
    siblings: &mut Vec<Item>,
    span: Span,
    errors: &mut Vec<Diagnostic>,
) {
    let tokens = match lex(code) {
        Ok(t) => t,
        Err(errs) => {
            for e in errs {
                errors.push(Diagnostic::error(
                    format!("macro emitSibling lex error: {}", e.message),
                    span,
                ));
            }
            return;
        }
    };
    let prog = match parse(&tokens) {
        Ok(p) => p,
        Err(errs) => {
            for e in errs {
                errors.push(Diagnostic::error(
                    format!("macro emitSibling parse error: {}", e.message),
                    span,
                ));
            }
            return;
        }
    };
    siblings.extend(prog.items);
}
