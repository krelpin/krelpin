use crate::eval::capitalize;
use crate::template::{
    format_type_expr, parse_and_inject_members, parse_stmts_fragment,
};
use krelpin_ast::{Annotation, ClassDecl, Item, TypeExpr};
use krelpin_span::Diagnostic;

pub(crate) fn try_expand_class_builtin(
    ann: &Annotation,
    target: &mut ClassDecl,
    siblings: &mut Vec<Item>,
    errors: &mut Vec<Diagnostic>,
) -> bool {
    match ann.name.as_str() {
        "Getters" => {
            emit_getters(target, ann.span, errors);
            true
        }
        "AllArgsConstructor" => {
            emit_all_args_ctor(target, ann.span, errors);
            true
        }
        "NoArgsConstructor" | "Default" => {
            emit_default_ctor(target, ann.span, errors);
            true
        }
        "RequiredArgsConstructor" => {
            emit_required_args_ctor(target, ann.span, errors);
            true
        }
        "ToString" => {
            emit_to_string(target, ann.span, errors);
            true
        }
        "Equals" => {
            emit_equals(target, ann.span, errors);
            true
        }
        "Builder" => {
            let _ = siblings;
            emit_builder(target, ann.span, errors);
            true
        }
        "NoStd" | "Test" => true,
        _ => false,
    }
}

pub(crate) fn try_expand_constructor_builtin(
    ann: &Annotation,
    ctor_idx: usize,
    target: &mut ClassDecl,
    errors: &mut Vec<Diagnostic>,
) -> bool {
    match ann.name.as_str() {
        "Trim" => {
            let mut code = String::new();
            for f in &target.fields {
                match &f.ty {
                    TypeExpr::Named(n, _) if n == "String" => {
                        code.push_str(&format!("this.{0} = this.{0}.trim();\n", f.name));
                    }
                    TypeExpr::Nullable(inner, _) => {
                        if matches!(inner.as_ref(), TypeExpr::Named(n, _) if n == "String") {
                            code.push_str(&format!(
                                "if (this.{0} != null) {{ this.{0} = (this.{0} ?: \"\").trim(); }}\n",
                                f.name
                            ));
                        }
                    }
                    _ => {}
                }
            }
            if !code.is_empty() {
                let stmts = parse_stmts_fragment(&code, ann.span, errors);
                if let Some(ctor) = target.constructors.get_mut(ctor_idx) {
                    ctor.body.stmts.extend(stmts);
                }
            }
            true
        }
        "NotEmpty" => {
            let mut code = String::new();
            for f in &target.fields {
                if matches!(&f.ty, TypeExpr::Named(n, _) if n == "String") {
                    code.push_str(&format!(
                        "if (this.{0}.isEmpty()) {{ Assert.fail(\"validation error: '{1}.{0}' cannot be empty\"); }}\n",
                        f.name, target.name
                    ));
                }
            }
            if !code.is_empty() {
                let stmts = parse_stmts_fragment(&code, ann.span, errors);
                if let Some(ctor) = target.constructors.get_mut(ctor_idx) {
                    ctor.body.stmts.extend(stmts);
                }
            }
            true
        }
        _ => false,
    }
}

fn emit_getters(target: &mut ClassDecl, span: krelpin_span::Span, errors: &mut Vec<Diagnostic>) {
    let mut code = String::new();
    for f in &target.fields {
        let ty_str = format_type_expr(&f.ty);
        let getter = format!("get{}", capitalize(&f.name));
        if target.methods.iter().any(|m| m.name == getter) {
            continue;
        }
        let is_copy_prim = matches!(
            &f.ty,
            krelpin_ast::TypeExpr::Named(n, _)
                if matches!(
                    n.as_str(),
                    "int" | "long" | "byte" | "char" | "double" | "float" | "bool"
                )
        );
        if is_copy_prim {
            code.push_str(&format!(
                "public {} {}() {{ return this.{}; }}\n",
                ty_str, getter, f.name
            ));
        } else {
            code.push_str(&format!(
                "public &{} {}() {{ return &this.{}; }}\n",
                ty_str, getter, f.name
            ));
        }
    }
    if !code.is_empty() {
        parse_and_inject_members(&code, target, span, errors);
    }
}

fn emit_default_ctor(
    target: &mut ClassDecl,
    span: krelpin_span::Span,
    errors: &mut Vec<Diagnostic>,
) {
    if target.constructors.iter().any(|c| c.params.is_empty()) {
        return;
    }
    let mut assigns = Vec::new();
    for f in &target.fields {
        let def = match &f.ty {
            krelpin_ast::TypeExpr::Named(n, _) => match n.as_str() {
                "int" | "long" | "byte" | "char" => "0",
                "double" | "float" => "0.0",
                "bool" => "false",
                "String" => "\"\"",
                _ => continue,
            },
            krelpin_ast::TypeExpr::Nullable(_, _) => "null",
            _ => continue,
        };
        assigns.push(format!("    this.{} = {};", f.name, def));
    }
    let code = format!(
        "public {}() {{\n{}\n}}\n",
        target.name,
        assigns.join("\n")
    );
    parse_and_inject_members(&code, target, span, errors);
}

fn emit_required_args_ctor(
    target: &mut ClassDecl,
    span: krelpin_span::Span,
    errors: &mut Vec<Diagnostic>,
) {
    let required: Vec<_> = target
        .fields
        .iter()
        .filter(|f| !matches!(f.ty, TypeExpr::Nullable(_, _)))
        .collect();
    if required.len() == target.fields.len() {
        return;
    }
    if target
        .constructors
        .iter()
        .any(|c| c.params.len() == required.len())
    {
        return;
    }
    let params: Vec<String> = required
        .iter()
        .map(|f| format!("{} {}", format_type_expr(&f.ty), f.name))
        .collect();
    let mut assigns = Vec::new();
    for f in &target.fields {
        if matches!(f.ty, TypeExpr::Nullable(_, _)) {
            assigns.push(format!("    this.{} = null;", f.name));
        } else {
            assigns.push(format!("    this.{0} = {0};", f.name));
        }
    }
    let code = format!(
        "public {}({}) {{\n{}\n}}\n",
        target.name,
        params.join(", "),
        assigns.join("\n")
    );
    parse_and_inject_members(&code, target, span, errors);
}

fn emit_equals(target: &mut ClassDecl, span: krelpin_span::Span, errors: &mut Vec<Diagnostic>) {
    if target.methods.iter().any(|m| m.name == "equals") {
        return;
    }
    let mut conds = Vec::new();
    for f in &target.fields {
        let is_prim_or_str = matches!(
            &f.ty,
            krelpin_ast::TypeExpr::Named(n, _)
                if matches!(
                    n.as_str(),
                    "int" | "long" | "byte" | "char" | "double" | "float" | "bool" | "String"
                )
        );
        if is_prim_or_str {
            conds.push(format!("(this.{0} == other.{0})", f.name));
        }
    }
    let body_expr = if conds.is_empty() {
        "true".to_string()
    } else {
        conds.join(" && ")
    };
    let code = format!(
        "public bool equals(&{} other) {{ return {}; }}\n",
        target.name, body_expr
    );
    parse_and_inject_members(&code, target, span, errors);
}

fn emit_all_args_ctor(
    target: &mut ClassDecl,
    span: krelpin_span::Span,
    errors: &mut Vec<Diagnostic>,
) {
    if target
        .constructors
        .iter()
        .any(|c| c.params.len() == target.fields.len())
    {
        return;
    }
    let params: Vec<String> = target
        .fields
        .iter()
        .map(|f| format!("{} {}", format_type_expr(&f.ty), f.name))
        .collect();
    let assigns: Vec<String> = target
        .fields
        .iter()
        .map(|f| format!("    this.{0} = {0};", f.name))
        .collect();
    let code = format!(
        "public {}({}) {{\n{}\n}}\n",
        target.name,
        params.join(", "),
        assigns.join("\n")
    );
    parse_and_inject_members(&code, target, span, errors);
}

fn emit_to_string(target: &mut ClassDecl, span: krelpin_span::Span, errors: &mut Vec<Diagnostic>) {
    if target.methods.iter().any(|m| m.name == "toString") {
        return;
    }
    let mut expr = format!("\"{}(\"", target.name);
    for (i, f) in target.fields.iter().enumerate() {
        if i > 0 {
            expr.push_str(" + \", \"");
        }
        expr.push_str(&format!(" + \"{}=\" + this.{}", f.name, f.name));
    }
    expr.push_str(" + \")\"");
    let code = format!("public String toString() {{ return {}; }}\n", expr);
    parse_and_inject_members(&code, target, span, errors);
}

fn emit_builder(
    target: &mut ClassDecl,
    span: krelpin_span::Span,
    errors: &mut Vec<Diagnostic>,
) {
    let mut fields_code = String::new();
    let mut ctor_params = Vec::new();
    let mut ctor_assigns = String::new();
    let mut setters_code = String::new();
    let mut field_refs = Vec::new();
    for f in &target.fields {
        let ty_str = format_type_expr(&f.ty);
        fields_code.push_str(&format!("        private {} {};\n", ty_str, f.name));
        ctor_params.push(format!("{} {}", ty_str, f.name));
        ctor_assigns.push_str(&format!("            this.{0} = {0};\n", f.name));
        setters_code.push_str(&format!(
            "        public move Builder {name}({ty} val) {{ this.{name} = val; return this; }}\n",
            name = f.name,
            ty = ty_str,
        ));
        field_refs.push(format!("this.{}", f.name));
    }
    let all_args_builder_ctor = if ctor_params.is_empty() {
        String::new()
    } else {
        format!(
            "        public Builder({}) {{\n{}        }}\n",
            ctor_params.join(", "),
            ctor_assigns
        )
    };
    let mut code = format!(
        "    public class Builder {{\n{fields}\n        public Builder() {{}}\n{all_ctor}{setters}        public move {cls} build() {{ return new {cls}({args}); }}\n    }}\n",
        fields = fields_code,
        all_ctor = all_args_builder_ctor,
        setters = setters_code,
        cls = target.name,
        args = field_refs.join(", ")
    );
    if !target.methods.iter().any(|m| m.name == "builder") {
        code.push_str("    public static Builder builder() { return new Builder(); }\n");
    }
    if !target.methods.iter().any(|m| m.name == "toBuilder") {
        code.push_str(&format!(
            "    public move Builder toBuilder() {{ return new Builder({}); }}\n",
            field_refs.join(", ")
        ));
    }
    parse_and_inject_members(&code, target, span, errors);
}

pub(crate) fn synthesize_test_runner(target: &mut ClassDecl, errors: &mut Vec<Diagnostic>) {
    let mut test_methods = Vec::new();
    for m in &target.methods {
        if let Some(ann) = m.annotations.iter().find(|a| a.name == "Test") {
            if m.kind != krelpin_ast::MethodKind::Static || !m.params.is_empty() {
                errors.push(Diagnostic::error(
                    format!(
                        "@Test method '{}.{}' must be 'public static void' with no parameters",
                        target.name, m.name
                    ),
                    ann.span,
                ));
                continue;
            }
            test_methods.push((m.name.clone(), m.throws_ty.clone(), ann.span));
        }
    }
    if test_methods.is_empty() || target.methods.iter().any(|m| m.name == "main") {
        return;
    }

    let first_span = test_methods[0].2;
    let mut body = String::new();
    for (mname, throws_ty, _) in &test_methods {
        if let Some(err_ty) = throws_ty {
            let err_str = format_type_expr(err_ty);
            body.push_str(&format!(
                "        try {{ {cls}.{m}(); }} catch ({err} __krp_test_err) {{ Assert.fail(__krp_test_err.toString()); }}\n",
                cls = target.name,
                m = mname,
                err = err_str
            ));
        } else {
            body.push_str(&format!("        {}.{m}();\n", target.name, m = mname));
        }
        body.push_str(&format!(
            "        Console.println(\"  test {cls}.{m} ... ok\");\n",
            cls = target.name,
            m = mname
        ));
    }
    let code = format!("    public static void main() {{\n{}    }}\n", body);
    parse_and_inject_members(&code, target, first_span, errors);
}
