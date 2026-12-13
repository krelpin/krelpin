use crate::borrow::ScopeStack;
use crate::hir::*;
use crate::symbols::SymbolTable;
use crate::types::Ty;
use krelpin_ast::*;
use krelpin_span::{Diagnostic, Span};
use std::collections::{HashMap, HashSet};

pub fn check_program(program: &Program) -> Result<TypedProgram, Vec<Diagnostic>> {
    let mut errors = Vec::new();
    let mut flat_program = crate::nested::flatten_nested_classes(program, &mut errors);
    let async_meta = crate::async_lower::prepare_async_skeletons(&mut flat_program);
    let mono_program = crate::mono::monomorphize(&flat_program);
    let program = &mono_program;
    let symbols = SymbolTable::collect(program, &mut errors);

    let mut checker = TypeChecker {
        symbols,
        scopes: ScopeStack::default(),
        current_owner: None,
        current_method_kind: None,
        current_ret_ty: Ty::Void,
        current_throws_ty: None,
        active_catch_ty: None,
        loop_depth: 0,
        in_unsafe: false,
        in_async: false,
        in_std: false,
        async_meta,
        lowered_async_classes: HashMap::new(),
        desugar_counter: 0,
        lambda_counter: 0,
        lambda_defs: Vec::new(),
        sam_classes: Vec::new(),
        capture_stack: Vec::new(),
        specialized_methods: HashMap::new(),
        specialized_keys: HashSet::new(),
        errors,
        warnings: Vec::new(),
    };

    let mut typed_classes = Vec::new();
    let mut typed_interfaces = Vec::new();
    let mut typed_enums = Vec::new();
    let mut typed_extern_fns = Vec::new();
    let mut link_libs = Vec::new();

    for item in &program.items {
        match item {
            Item::Class(c) => typed_classes.push(checker.check_class(c)),
            Item::Interface(iface) => {
                if let Some(info) = checker.symbols.interfaces.get(&iface.name).cloned() {
                    typed_interfaces.push(TypedInterface {
                        name: info.name,
                        methods: info.methods.into_iter().map(|m| m.sig).collect(),
                    });
                }
            }
            Item::Macro(_) => {}
            Item::Extern(ext) => {
                if let Some(info) = checker.symbols.externs.get(&ext.name).cloned() {
                    for lib in &info.link_libs {
                        if !link_libs.contains(lib) {
                            link_libs.push(lib.clone());
                        }
                    }
                    for m in &ext.methods {
                        if let Some(sig) = info.methods.get(&m.name) {
                            typed_extern_fns.push(TypedExternFn {
                                c_symbol: sig.c_symbol.clone(),
                                params: sig.params.clone(),
                                ret_ty: sig.ret_ty.clone(),
                            });
                        }
                    }
                }
            }
            Item::Enum(e) => typed_enums.push(checker.check_enum(e)),
        }
    }

    for cls in &mut typed_classes {
        if let Some(replacement) = checker.lowered_async_classes.remove(&cls.name) {
            *cls = replacement;
        }
        if let Some(extra) = checker.specialized_methods.remove(&cls.name) {
            cls.methods.extend(extra);
        }
    }
    typed_classes.extend(checker.sam_classes);

    let entry_class = typed_classes
        .iter()
        .rev()
        .find(|c| {
            checker
                .symbols
                .classes
                .get(&c.name)
                .filter(|ci| !ci.is_std)
                .and_then(|ci| ci.methods.get("main"))
                .map(|m| m.kind == MethodKind::Static && m.params.is_empty())
                .unwrap_or(false)
        })
        .map(|c| c.name.clone());

    let entry_class = match entry_class {
        Some(name) => name,
        None => {
            checker.errors.push(Diagnostic::error(
                "program must define 'public static void main()' inside a class",
                Span::default(),
            ));
            "Main".to_string()
        }
    };

    if checker.errors.is_empty() {
        Ok(TypedProgram {
            symbols: checker.symbols,
            entry_class,
            classes: typed_classes,
            interfaces: typed_interfaces,
            enums: typed_enums,
            extern_fns: typed_extern_fns,
            link_libs,
            lambdas: checker.lambda_defs,
            warnings: checker.warnings,
        })
    } else {
        Err(checker.errors)
    }
}

pub(crate) struct TypeChecker {
    pub(crate) symbols: SymbolTable,
    pub(crate) scopes: ScopeStack,
    pub(crate) current_owner: Option<Ty>,
    pub(crate) current_method_kind: Option<MethodKind>,
    pub(crate) current_ret_ty: Ty,
    pub(crate) current_throws_ty: Option<Ty>,
    pub(crate) active_catch_ty: Option<Ty>,
    pub(crate) loop_depth: usize,
    pub(crate) in_unsafe: bool,
    pub(crate) in_async: bool,
    pub(crate) in_std: bool,
    pub(crate) async_meta: HashMap<(String, String), crate::async_lower::AsyncMethodMeta>,
    pub(crate) lowered_async_classes: HashMap<String, TypedClass>,
    pub(crate) desugar_counter: usize,
    pub(crate) lambda_counter: usize,
    pub(crate) lambda_defs: Vec<TypedLambdaDef>,
    pub(crate) sam_classes: Vec<TypedClass>,
    pub(crate) capture_stack: Vec<(usize, Vec<(String, Ty)>)>,
    pub(crate) specialized_methods: HashMap<String, Vec<TypedMethod>>,
    pub(crate) specialized_keys: HashSet<String>,
    pub(crate) errors: Vec<Diagnostic>,
    pub(crate) warnings: Vec<Diagnostic>,
}

impl TypeChecker {
    fn check_enum(&mut self, e: &EnumDecl) -> TypedEnum {
        self.current_owner = Some(Ty::Enum(e.name.clone()));
        self.in_std = e.is_std;
        let info = self.symbols.enums.get(&e.name).cloned().unwrap();
        let mut methods = Vec::new();
        for m in &e.methods {
            let sig = info.methods.get(&m.name).cloned().unwrap();
            self.scopes.push_scope();
            self.current_method_kind = Some(m.kind);
            self.current_ret_ty = sig.ret_ty.clone();
            self.current_throws_ty = sig.throws_ty.clone();
            self.active_catch_ty = None;
            for (pname, pty) in &sig.params {
                let is_mut = matches!(pty, Ty::Ref { mutable: true, .. });
                self.scopes.declare(pname.clone(), pty.clone(), is_mut);
            }
            let body = self.check_block(&m.body);
            self.scopes.pop_scope();
            self.check_missing_return(&body, &sig.ret_ty, m.span);
            methods.push(TypedMethod {
                name: m.name.clone(),
                kind: m.kind,
                params: sig.params,
                ret_ty: sig.ret_ty,
                throws_ty: sig.throws_ty,
                body,
            });
        }
        self.current_owner = None;
        self.current_method_kind = None;
        self.in_std = false;
        TypedEnum {
            name: info.name,
            variants: info.variants,
            methods,
        }
    }

    fn check_class(&mut self, c: &ClassDecl) -> TypedClass {
        self.current_owner = Some(Ty::Class(c.name.clone()));
        self.in_std = c.is_std;
        let info = self.symbols.classes.get(&c.name).cloned().unwrap();

        let mut constructors = Vec::new();
        for (idx, ctor) in c.constructors.iter().enumerate() {
            self.scopes.push_scope();
            self.current_method_kind = Some(MethodKind::MutBorrow);
            self.current_ret_ty = Ty::Void;
            self.current_throws_ty = None;
            self.active_catch_ty = None;

            let mut stmts = self.check_default_field_inits(c, &info);

            let params = info
                .constructors
                .get(idx)
                .map(|sig| sig.params.clone())
                .unwrap_or_default();
            for (pname, pty) in &params {
                let is_mut = matches!(pty, Ty::Ref { mutable: true, .. });
                self.scopes.declare(pname.clone(), pty.clone(), is_mut);
            }

            let body = self.check_block(&ctor.body);
            stmts.extend(body.stmts);
            self.scopes.pop_scope();
            constructors.push(TypedConstructor {
                params,
                body: TypedBlock { stmts },
            });
        }
        if constructors.is_empty()
            && !c.fields.is_empty()
            && c.fields.iter().all(|f| f.default_init.is_some())
        {
            self.scopes.push_scope();
            self.current_method_kind = Some(MethodKind::MutBorrow);
            self.current_ret_ty = Ty::Void;
            self.current_throws_ty = None;
            self.active_catch_ty = None;
            let stmts = self.check_default_field_inits(c, &info);
            self.scopes.pop_scope();
            constructors.push(TypedConstructor {
                params: Vec::new(),
                body: TypedBlock { stmts },
            });
        }

        let mut methods = Vec::new();
        let mut explicit_names = std::collections::HashSet::new();
        let mut seen_overload_idx: HashMap<String, usize> = HashMap::new();
        for m in &c.methods {
            if !m.type_params.is_empty() {
                continue;
            }
            explicit_names.insert(m.name.clone());
            let ov_idx = {
                let entry = seen_overload_idx.entry(m.name.clone()).or_insert(0);
                let cur = *entry;
                *entry += 1;
                cur
            };
            let Some(sig) = info
                .method_overloads
                .get(&m.name)
                .and_then(|list| list.get(ov_idx))
                .cloned()
            else {
                continue;
            };
            let async_info = if m.is_async {
                self.async_meta.get(&(c.name.clone(), m.name.clone())).cloned()
            } else {
                None
            };

            let (inner_ret_ty, poll_enum_name) = if let Some(ref am) = async_info {
                let poll_enum = self
                    .symbols
                    .classes
                    .get(&am.future_name)
                    .and_then(|fc| fc.methods.get("poll"))
                    .and_then(|pm| match &pm.ret_ty {
                        Ty::Enum(en) => Some(en.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let ready_ty = if am.is_void {
                    Ty::Void
                } else {
                    self.symbols
                        .enums
                        .get(&poll_enum)
                        .and_then(|e| e.find_variant("Ready"))
                        .and_then(|v| match &v.payload {
                            crate::symbols::VariantPayload::Tuple(fs) => {
                                fs.first().map(|(_, t)| t.clone())
                            }
                            _ => None,
                        })
                        .unwrap_or(Ty::Error)
                };
                (ready_ty, Some(poll_enum))
            } else {
                (sig.ret_ty.clone(), None)
            };

            self.scopes.push_scope();
            self.current_method_kind = Some(m.kind);
            self.current_ret_ty = inner_ret_ty;
            self.current_throws_ty = sig.throws_ty.clone();
            self.active_catch_ty = None;
            let prev_async = self.in_async;
            self.in_async = async_info.is_some();

            for (pname, pty) in &sig.params {
                let is_mut = matches!(pty, Ty::Ref { mutable: true, .. });
                self.scopes.declare(pname.clone(), pty.clone(), is_mut);
            }

            let checked_body = self.check_block(&m.body);
            self.in_async = prev_async;
            self.scopes.pop_scope();
            if async_info.is_none() {
                self.check_missing_return(&checked_body, &sig.ret_ty, m.span);
            }

            let final_body = if let (Some(am), Some(poll_enum)) = (async_info, poll_enum_name) {
                let implements = self
                    .symbols
                    .classes
                    .get(&am.future_name)
                    .map(|fc| fc.implements.clone())
                    .unwrap_or_default();
                let lowered = crate::async_lower::lower_async_method(
                    &am.future_name,
                    implements,
                    &sig.params,
                    checked_body,
                    &poll_enum,
                    am.is_void,
                    &self.symbols,
                );
                if let Some(fc_info) = self.symbols.classes.get_mut(&am.future_name) {
                    fc_info.fields = lowered.field_infos;
                    fc_info.constructors = vec![lowered.ctor_sig];
                }
                self.lowered_async_classes
                    .insert(am.future_name, lowered.future_class);
                lowered.wrapper_body
            } else {
                checked_body
            };

            methods.push(TypedMethod {
                name: sig.name,
                kind: m.kind,
                params: sig.params,
                ret_ty: sig.ret_ty,
                throws_ty: sig.throws_ty,
                body: final_body,
            });
        }

        let mut typed_static_fields = Vec::new();
        for sf in &c.static_fields {
            if let Some(sinfo) = info.static_fields.iter().find(|f| f.name == sf.name) {
                self.scopes.push_scope();
                self.current_method_kind = Some(MethodKind::Static);
                self.current_ret_ty = sinfo.ty.clone();
                self.current_throws_ty = None;
                self.active_catch_ty = None;
                let init_t = self.check_expr(&sf.init, Some(&sinfo.ty), true);
                let init_t = self.coerce_to(init_t, &sinfo.ty, sf.span);
                self.scopes.pop_scope();
                typed_static_fields.push(TypedStaticField {
                    name: sf.name.clone(),
                    ty: sinfo.ty.clone(),
                    init: init_t,
                });
            }
        }

        let impl_names: Vec<String> = info.implements.clone();
        for iname in &impl_names {
            if let Some(iface) = self.symbols.interfaces.get(iname).cloned() {
                for im in &iface.methods {
                    if !explicit_names.contains(&im.sig.name) {
                        if let Some(default_body) = &im.default_body {
                            explicit_names.insert(im.sig.name.clone());
                            self.scopes.push_scope();
                            self.current_method_kind = Some(im.sig.kind);
                            self.current_ret_ty = im.sig.ret_ty.clone();
                            self.current_throws_ty = im.sig.throws_ty.clone();
                            self.active_catch_ty = None;

                            for (pname, pty) in &im.sig.params {
                                let is_mut = matches!(pty, Ty::Ref { mutable: true, .. });
                                self.scopes.declare(pname.clone(), pty.clone(), is_mut);
                            }

                            let body = self.check_block(default_body);
                            self.scopes.pop_scope();
                            self.check_missing_return(&body, &im.sig.ret_ty, c.span);
                            methods.push(TypedMethod {
                                name: im.sig.name.clone(),
                                kind: im.sig.kind,
                                params: im.sig.params.clone(),
                                ret_ty: im.sig.ret_ty.clone(),
                                throws_ty: im.sig.throws_ty.clone(),
                                body,
                            });
                        }
                    }
                }
            }
        }

        self.current_owner = None;
        self.current_method_kind = None;
        self.in_std = false;

        TypedClass {
            name: c.name.clone(),
            implements: impl_names,
            fields: info.fields.into_iter().map(|f| (f.name, f.ty)).collect(),
            static_fields: typed_static_fields,
            constructors,
            methods,
            has_drop: info.has_drop,
        }
    }

    fn check_default_field_inits(&mut self, c: &ClassDecl, info: &crate::symbols::ClassInfo) -> Vec<TypedStmt> {
        let mut stmts = Vec::new();
        for f in &c.fields {
            if let Some(init_expr) = &f.default_init {
                if let Some(finfo) = info.fields.iter().find(|fi| fi.name == f.name) {
                    let val_t = self.check_expr(init_expr, Some(&finfo.ty), true);
                    let val_t = self.coerce_to(val_t, &finfo.ty, init_expr.span);
                    stmts.push(TypedStmt::Assign {
                        target: TypedAssignTarget::Field {
                            object: TypedExpr {
                                kind: TypedExprKind::This { is_ptr: true },
                                ty: Ty::Class(c.name.clone()),
                                span: f.span,
                            },
                            field: f.name.clone(),
                            is_ptr: true,
                        },
                        op: AssignOp::Assign,
                        value: val_t,
                    });
                }
            }
        }
        stmts
    }

    pub(crate) fn check_block(&mut self, block: &Block) -> TypedBlock {
        self.scopes.push_scope();
        let mut stmts = Vec::new();
        for s in &block.stmts {
            stmts.push(self.check_stmt(s));
        }
        let popped = self.scopes.pop_scope();
        let mut unused: Vec<(Span, String)> = popped
            .into_values()
            .filter_map(|b| {
                if !b.used && !b.name.starts_with('_') {
                    b.span.map(|sp| (sp, b.name))
                } else {
                    None
                }
            })
            .collect();
        unused.sort_by_key(|(sp, _)| sp.start);
        for (sp, name) in unused {
            self.warnings.push(
                Diagnostic::warning(format!("unused variable '{}'", name), sp).with_note(format!(
                    "if this is intentional, prefix it with an underscore: '_{}'",
                    name
                )),
            );
        }
        TypedBlock { stmts }
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> TypedStmt {
        match stmt {
            Stmt::VarDecl {
                mutable,
                ty,
                name,
                init,
                span,
            } => {
                let expected = ty
                    .as_ref()
                    .map(|t| self.symbols.resolve_type(t, &mut self.errors));
                let mut init_typed = self.check_expr(init, expected.as_ref(), true);

                let final_ty = match expected {
                    Some(exp) => {
                        init_typed = self.coerce_to(init_typed, &exp, *span);
                        exp
                    }
                    None => {
                        if init_typed.ty == Ty::Null {
                            self.errors.push(Diagnostic::error(
                                "cannot infer type from 'null'; add an explicit nullable type like 'String?'",
                                *span,
                            ));
                            Ty::Error
                        } else {
                            init_typed.ty.clone()
                        }
                    }
                };

                self.scopes
                    .declare_local(name.clone(), final_ty.clone(), *mutable, *span);
                TypedStmt::VarDecl {
                    name: name.clone(),
                    ty: final_ty,
                    mutable: *mutable,
                    init: init_typed,
                }
            }
            Stmt::Assign {
                target,
                op,
                value,
                span,
            } => match target {
                AssignTarget::Ident(name, t_span) => {
                    self.scopes.mark_used(name);
                    let binding = self.scopes.lookup(name).cloned();
                    let expected_ty = match binding {
                        Some(b) => {
                            if !b.mutable {
                                self.errors.push(
                                    Diagnostic::error(
                                        format!("cannot assign to immutable variable '{}'", name),
                                        *t_span,
                                    )
                                    .with_note(format!(
                                        "declare it as mutable with 'mut' (e.g. 'mut var {} = ...')",
                                        name
                                    )),
                                );
                            }
                            b.ty
                        }
                        None => {
                            self.errors.push(Diagnostic::error(
                                format!("undefined variable '{}'", name),
                                *t_span,
                            ));
                            Ty::Error
                        }
                    };
                    let val_typed = self.check_expr(value, Some(&expected_ty), *op == AssignOp::Assign);
                    let val_typed = if *op == AssignOp::AddAssign
                        && expected_ty == Ty::String
                        && val_typed.ty.deref_ty() == &Ty::String
                    {
                        val_typed
                    } else {
                        self.coerce_to(val_typed, &expected_ty, *span)
                    };
                    self.validate_compound_assign(*op, &expected_ty, *span);
                    TypedStmt::Assign {
                        target: TypedAssignTarget::Local(name.clone()),
                        op: *op,
                        value: val_typed,
                    }
                }
                AssignTarget::Field {
                    object,
                    field,
                    span: f_span,
                } => {
                    if let ExprKind::Ident(cls_name) = &object.kind {
                        if self.scopes.lookup(cls_name).is_none() {
                            if let Some(cls_info) = self.symbols.classes.get(cls_name).cloned() {
                                if let Some(sinfo) =
                                    cls_info.static_fields.iter().find(|f| f.name == *field)
                                {
                                    if sinfo.vis == Visibility::Private
                                        && !self.can_access_private(cls_name)
                                    {
                                        self.errors.push(Diagnostic::error(
                                            format!(
                                                "cannot access private static field '{}.{}'",
                                                cls_name, field
                                            ),
                                            *f_span,
                                        ));
                                    }
                                    if !sinfo.mutable {
                                        self.errors.push(Diagnostic::error(
                                            format!(
                                                "cannot assign to immutable static field '{}.{}'",
                                                cls_name, field
                                            ),
                                            *f_span,
                                        ));
                                    }
                                    let val_typed = self.check_expr(value, Some(&sinfo.ty), true);
                                    let val_typed = self.coerce_to(val_typed, &sinfo.ty, *span);
                                    self.validate_compound_assign(*op, &sinfo.ty, *span);
                                    return TypedStmt::Assign {
                                        target: TypedAssignTarget::StaticField {
                                            class_name: cls_name.clone(),
                                            field_name: field.clone(),
                                        },
                                        op: *op,
                                        value: val_typed,
                                    };
                                }
                            }
                        }
                    }
                    self.check_target_mutable(object, *f_span);
                    let obj_typed = self.check_expr(object, None, false);
                    let is_ptr = matches!(obj_typed.ty, Ty::Ref { .. })
                        || matches!(obj_typed.kind, TypedExprKind::This { is_ptr: true });
                    let field_ty = self.lookup_field_ty(obj_typed.ty.deref_ty(), field, *f_span);
                    let val_typed = self.check_expr(value, Some(&field_ty), true);
                    let val_typed = self.coerce_to(val_typed, &field_ty, *span);
                    self.validate_compound_assign(*op, &field_ty, *span);
                    TypedStmt::Assign {
                        target: TypedAssignTarget::Field {
                            object: obj_typed,
                            field: field.clone(),
                            is_ptr,
                        },
                        op: *op,
                        value: val_typed,
                    }
                }
                AssignTarget::Index {
                    object,
                    index,
                    span: i_span,
                } => {
                    self.check_target_mutable(object, *i_span);
                    let obj_typed = self.check_expr(object, None, false);
                    if let Ty::Map(kt, vt) = obj_typed.ty.deref_ty().clone() {
                        let idx_t = self.check_expr(index, Some(&kt), true);
                        let idx_t = self.coerce_to(idx_t, &kt, index.span);
                        let val_t = self.check_expr(value, Some(&vt), true);
                        let val_t = self.coerce_to(val_t, &vt, *span);
                        return TypedStmt::Expr(TypedExpr {
                            kind: TypedExprKind::MapMethod {
                                method: MapMethodKind::Put,
                                key_ty: *kt,
                                val_ty: *vt,
                                receiver: Box::new(obj_typed),
                                args: vec![idx_t, val_t],
                            },
                            ty: Ty::Bool,
                            span: *span,
                        });
                    }
                    let idx_typed = self.check_expr(index, Some(&Ty::Int), false);
                    if !idx_typed.ty.is_integer() && idx_typed.ty != Ty::Error {
                        self.errors.push(Diagnostic::error(
                            format!("index must be an integer, found '{}'", idx_typed.ty),
                            index.span,
                        ));
                    }
                    let inner_ty = match obj_typed.ty.deref_ty() {
                        Ty::Vec(inner) => (**inner).clone(),
                        Ty::Error => Ty::Error,
                        other => {
                            self.errors.push(Diagnostic::error(
                                format!("cannot assign by index into '{}'", other),
                                *i_span,
                            ));
                            Ty::Error
                        }
                    };
                    let val_typed = self.check_expr(value, Some(&inner_ty), true);
                    let val_typed = self.coerce_to(val_typed, &inner_ty, *span);
                    self.validate_compound_assign(*op, &inner_ty, *span);
                    TypedStmt::Assign {
                        target: TypedAssignTarget::Index {
                            object: obj_typed,
                            index: idx_typed,
                            inner_ty,
                        },
                        op: *op,
                        value: val_typed,
                    }
                }
            },
            Stmt::Return { value, span } => {
                let expected = self.current_ret_ty.clone();
                let val_typed = match value {
                    Some(v) => {
                        let typed = self.check_expr(v, Some(&expected), true);
                        Some(self.coerce_to(typed, &expected, *span))
                    }
                    None => {
                        if expected != Ty::Void && expected != Ty::Error {
                            self.errors.push(Diagnostic::error(
                                format!("expected return value of type '{}'", expected),
                                *span,
                            ));
                        }
                        None
                    }
                };
                TypedStmt::Return(val_typed)
            }
            Stmt::Throw { value, span } => {
                let expected_err = self
                    .active_catch_ty
                    .clone()
                    .or_else(|| self.current_throws_ty.clone());
                let val_typed = self.check_expr(value, expected_err.as_ref(), true);
                match expected_err {
                    Some(exp) => {
                        let coerced = self.coerce_to(val_typed, &exp, *span);
                        TypedStmt::Throw(coerced)
                    }
                    None => {
                        self.errors.push(
                            Diagnostic::error(
                                format!("unhandled 'throw' of type '{}'", val_typed.ty),
                                *span,
                            )
                            .with_note(format!(
                                "wrap in 'try {{ ... }} catch ({} err)' or declare 'throws {}' on the method",
                                val_typed.ty, val_typed.ty
                            )),
                        );
                        TypedStmt::Throw(val_typed)
                    }
                }
            }
            Stmt::TryCatch {
                try_block,
                catch_ty,
                catch_var,
                catch_block,
                finally_block,
                ..
            } => {
                let resolved_catch = self.symbols.resolve_type(catch_ty, &mut self.errors);
                let prev_catch = self.active_catch_ty.replace(resolved_catch.clone());
                let try_t = self.check_block(try_block);
                self.active_catch_ty = prev_catch;

                self.scopes.push_scope();
                self.scopes
                    .declare(catch_var.clone(), resolved_catch.clone(), false);
                let mut catch_stmts = Vec::new();
                for s in &catch_block.stmts {
                    catch_stmts.push(self.check_stmt(s));
                }
                self.scopes.pop_scope();

                let finally_t = finally_block.as_ref().map(|fb| self.check_block(fb));

                TypedStmt::TryCatch {
                    try_block: try_t,
                    catch_ty: resolved_catch,
                    catch_var: catch_var.clone(),
                    catch_block: TypedBlock { stmts: catch_stmts },
                    finally_block: finally_t,
                }
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                let cond_t = self.check_expr(cond, Some(&Ty::Bool), false);
                if cond_t.ty != Ty::Bool && cond_t.ty != Ty::Error {
                    self.errors.push(Diagnostic::error(
                        format!("'if' condition must be 'bool', found '{}'", cond_t.ty),
                        cond.span,
                    ));
                }
                let then_t = self.check_block(then_branch);
                let else_t = else_branch.as_ref().map(|b| self.check_block(b));
                TypedStmt::If {
                    cond: cond_t,
                    then_branch: then_t,
                    else_branch: else_t,
                }
            }
            Stmt::While { cond, body, .. } => {
                let cond_t = self.check_expr(cond, Some(&Ty::Bool), false);
                if cond_t.ty != Ty::Bool && cond_t.ty != Ty::Error {
                    self.errors.push(Diagnostic::error(
                        format!("'while' condition must be 'bool', found '{}'", cond_t.ty),
                        cond.span,
                    ));
                }
                self.loop_depth += 1;
                let body_t = self.check_block(body);
                self.loop_depth -= 1;
                TypedStmt::While {
                    cond: cond_t,
                    body: body_t,
                }
            }
            Stmt::Break(span) => {
                if self.loop_depth == 0 {
                    self.errors
                        .push(Diagnostic::error("'break' used outside of a loop", *span));
                }
                TypedStmt::Break
            }
            Stmt::Continue(span) => {
                if self.loop_depth == 0 {
                    self.errors
                        .push(Diagnostic::error("'continue' used outside of a loop", *span));
                }
                TypedStmt::Continue
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
                ..
            } => {
                self.scopes.push_scope();
                let init_t = init.as_ref().map(|i| Box::new(self.check_stmt(i)));
                let cond_t = cond.as_ref().map(|c| {
                    let ct = self.check_expr(c, Some(&Ty::Bool), false);
                    if ct.ty != Ty::Bool && ct.ty != Ty::Error {
                        self.errors.push(Diagnostic::error(
                            format!("'for' condition must be 'bool', found '{}'", ct.ty),
                            c.span,
                        ));
                    }
                    ct
                });
                let step_t = step.as_ref().map(|s| Box::new(self.check_stmt(s)));
                self.loop_depth += 1;
                let body_t = self.check_block(body);
                self.loop_depth -= 1;
                self.scopes.pop_scope();
                TypedStmt::For {
                    init: init_t,
                    cond: cond_t,
                    step: step_t,
                    body: body_t,
                }
            }
            Stmt::ForEach {
                var_ty,
                var_name,
                iterable,
                body,
                span,
            } => self.check_runtime_foreach(var_ty.as_ref(), var_name, iterable, body, *span),
            Stmt::Unsafe { body, .. } => {
                let prev = self.in_unsafe;
                self.in_unsafe = true;
                let b = self.check_block(body);
                self.in_unsafe = prev;
                TypedStmt::Block(b)
            }
            Stmt::EmitBlock { span, .. } => {
                self.errors.push(Diagnostic::error(
                    "compile-time macro statement cannot appear in runtime code",
                    *span,
                ));
                TypedStmt::Block(TypedBlock { stmts: Vec::new() })
            }
            Stmt::Block(b) => TypedStmt::Block(self.check_block(b)),
            Stmt::Expr(e, _) => TypedStmt::Expr(self.check_expr(e, None, false)),
        }
    }

    pub(crate) fn validate_compound_assign(&mut self, op: AssignOp, target_ty: &Ty, span: Span) {
        if op == AssignOp::Assign || *target_ty == Ty::Error {
            return;
        }
        let t = target_ty.deref_ty();
        let ok = match op {
            AssignOp::Assign => true,
            AssignOp::AddAssign => t.is_numeric() || *t == Ty::String,
            AssignOp::SubAssign | AssignOp::MulAssign | AssignOp::DivAssign | AssignOp::ModAssign => {
                t.is_numeric()
            }
            AssignOp::BitAndAssign
            | AssignOp::BitOrAssign
            | AssignOp::BitXorAssign
            | AssignOp::ShlAssign
            | AssignOp::ShrAssign => t.is_integer(),
        };
        if !ok {
            self.errors.push(Diagnostic::error(
                format!("cannot apply compound assignment to type '{}'", target_ty),
                span,
            ));
        }
    }

    pub(crate) fn check_missing_return(&mut self, body: &TypedBlock, ret_ty: &Ty, span: Span) {
        if *ret_ty == Ty::Void || *ret_ty == Ty::Error {
            return;
        }
        if !block_definitely_returns(body) {
            self.errors.push(Diagnostic::error(
                format!("not all control paths return a value of type '{}'", ret_ty),
                span,
            ));
        }
    }

    pub(crate) fn check_target_mutable(&mut self, expr: &Expr, span: Span) {
        match &expr.kind {
            ExprKind::This => {
                if matches!(self.current_method_kind, Some(MethodKind::Borrow)) {
                    self.errors.push(
                        Diagnostic::error("cannot mutate 'this' inside an immutable method", span)
                            .with_note("mark the method with 'mut' to allow mutating fields"),
                    );
                }
            }
            ExprKind::Ident(name) => {
                if let Some(b) = self.scopes.lookup(name) {
                    let can_mut = b.mutable || matches!(b.ty, Ty::Ref { mutable: true, .. });
                    if !can_mut {
                        self.errors.push(
                            Diagnostic::error(
                                format!("cannot mutate immutable variable '{}'", name),
                                span,
                            )
                            .with_note(format!("declare '{}' with 'mut'", name)),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn can_access_private(&self, target_cls: &str) -> bool {
        match &self.current_owner {
            Some(Ty::Class(cur)) => {
                if cur == target_cls {
                    return true;
                }
                let cur_root = cur.split("__").next().unwrap_or(cur);
                let tgt_root = target_cls.split("__").next().unwrap_or(target_cls);
                cur_root == tgt_root
            }
            _ => false,
        }
    }

    pub(crate) fn lookup_field_ty(&mut self, owner_ty: &Ty, field: &str, span: Span) -> Ty {
        match owner_ty {
            Ty::Class(cls_name) => {
                if let Some(info) = self.symbols.classes.get(cls_name) {
                    if let Some(f) = info.fields.iter().find(|f| f.name == field) {
                        let f_vis = f.vis;
                        let f_ty = f.ty.clone();
                        if f_vis == Visibility::Private && !self.can_access_private(cls_name) {
                            self.errors.push(Diagnostic::error(
                                format!("cannot access private field '{}.{}'", cls_name, field),
                                span,
                            ));
                        }
                        return f_ty;
                    }
                }
                self.errors.push(Diagnostic::error(
                    format!("class '{}' has no field '{}'", cls_name, field),
                    span,
                ));
                Ty::Error
            }
            Ty::Error => Ty::Error,
            other => {
                self.errors.push(Diagnostic::error(
                    format!("type '{}' has no fields", other),
                    span,
                ));
                Ty::Error
            }
        }
    }

    pub(crate) fn coerce_to(&mut self, expr: TypedExpr, expected: &Ty, span: Span) -> TypedExpr {
        if expr.ty == *expected || expr.ty == Ty::Error || *expected == Ty::Error {
            return expr;
        }
        if expr.ty.can_widen_to(expected) {
            let s = expr.span;
            return TypedExpr {
                kind: TypedExprKind::Cast {
                    expr: Box::new(expr),
                    target_ty: expected.clone(),
                },
                ty: expected.clone(),
                span: s,
            };
        }
        if expr.ty == Ty::Null && expected.is_nullable() {
            return TypedExpr {
                kind: TypedExprKind::Null,
                ty: expected.clone(),
                span: expr.span,
            };
        }
        if let Some(inner) = expected.unwrap_nullable() {
            if expr.ty == *inner {
                let s = expr.span;
                return TypedExpr {
                    kind: TypedExprKind::WrapNullable(Box::new(expr)),
                    ty: expected.clone(),
                    span: s,
                };
            }
            if expr.ty.can_widen_to(inner) {
                let s = expr.span;
                let widened = TypedExpr {
                    kind: TypedExprKind::Cast {
                        expr: Box::new(expr),
                        target_ty: inner.clone(),
                    },
                    ty: inner.clone(),
                    span: s,
                };
                return TypedExpr {
                    kind: TypedExprKind::WrapNullable(Box::new(widened)),
                    ty: expected.clone(),
                    span: s,
                };
            }
        }

        if let Ty::Ref {
            mutable: false,
            inner,
        } = expected
        {
            if expr.ty == **inner
                && *expr.ty.deref_ty() == Ty::String
                && !matches!(
                    expr.kind,
                    TypedExprKind::Local(_) | TypedExprKind::FieldAccess { .. }
                )
            {
                let s = expr.span;
                return TypedExpr {
                    kind: TypedExprKind::Borrow {
                        mutable: false,
                        expr: Box::new(expr),
                    },
                    ty: expected.clone(),
                    span: s,
                };
            }
        }

        if let Ty::Fn {
            params: fn_params,
            ret: fn_ret,
        } = &expr.ty
        {
            let target_dyn = match expected {
                Ty::Ref { mutable, inner } => match inner.as_ref() {
                    Ty::Dyn(iface_name) => Some((*mutable, iface_name.clone())),
                    _ => None,
                },
                Ty::Dyn(iface_name) => Some((false, iface_name.clone())),
                _ => None,
            };
            if let Some((is_mut, iface_name)) = target_dyn {
                if let Some(sam) = self.find_sam_method(&iface_name) {
                    let sig_params: Vec<Ty> = sam.sig.params.iter().map(|(_, t)| t.clone()).collect();
                    if sig_params == *fn_params && sam.sig.ret_ty == **fn_ret {
                        let sam_id = self.desugar_counter;
                        self.desugar_counter += 1;
                        let sam_cls = format!("__KrpSam_{}", sam_id);
                        let fn_ty = expr.ty.clone();
                        let ctor_body = TypedBlock {
                            stmts: vec![TypedStmt::Assign {
                                target: TypedAssignTarget::Field {
                                    object: TypedExpr {
                                        kind: TypedExprKind::This { is_ptr: true },
                                        ty: Ty::Class(sam_cls.clone()),
                                        span,
                                    },
                                    field: "__fn".to_string(),
                                    is_ptr: true,
                                },
                                op: AssignOp::Assign,
                                value: TypedExpr {
                                    kind: TypedExprKind::Local("__fn".to_string()),
                                    ty: fn_ty.clone(),
                                    span,
                                },
                            }],
                        };
                        let call_args: Vec<TypedExpr> = sam
                            .sig
                            .params
                            .iter()
                            .map(|(pname, pty)| TypedExpr {
                                kind: TypedExprKind::Local(pname.clone()),
                                ty: pty.clone(),
                                span,
                            })
                            .collect();
                        let fn_call = TypedExpr {
                            kind: TypedExprKind::FnCall {
                                callee: Box::new(TypedExpr {
                                    kind: TypedExprKind::FieldAccess {
                                        object: Box::new(TypedExpr {
                                            kind: TypedExprKind::This { is_ptr: true },
                                            ty: Ty::Class(sam_cls.clone()),
                                            span,
                                        }),
                                        field: "__fn".to_string(),
                                        is_ptr: true,
                                    },
                                    ty: fn_ty.clone(),
                                    span,
                                }),
                                args: call_args,
                            },
                            ty: sam.sig.ret_ty.clone(),
                            span,
                        };
                        let method_stmt = if sam.sig.ret_ty == Ty::Void {
                            TypedStmt::Expr(fn_call)
                        } else {
                            TypedStmt::Return(Some(fn_call))
                        };
                        let sam_method = TypedMethod {
                            name: sam.sig.name.clone(),
                            kind: sam.sig.kind,
                            params: sam.sig.params.clone(),
                            ret_ty: sam.sig.ret_ty.clone(),
                            throws_ty: sam.sig.throws_ty.clone(),
                            body: TypedBlock {
                                stmts: vec![method_stmt],
                            },
                        };
                        self.sam_classes.push(TypedClass {
                            name: sam_cls.clone(),
                            implements: vec![iface_name.clone()],
                            fields: vec![("__fn".to_string(), fn_ty.clone())],
                            static_fields: Vec::new(),
                            constructors: vec![TypedConstructor {
                                params: vec![("__fn".to_string(), fn_ty)],
                                body: ctor_body,
                            }],
                            methods: vec![sam_method],
                            has_drop: false,
                        });
                        let new_expr = TypedExpr {
                            kind: TypedExprKind::New {
                                class_name: sam_cls.clone(),
                                ctor_index: 0,
                                args: vec![expr],
                            },
                            ty: Ty::Class(sam_cls.clone()),
                            span,
                        };
                        let borrow_expr = TypedExpr {
                            kind: TypedExprKind::Borrow {
                                mutable: is_mut,
                                expr: Box::new(new_expr),
                            },
                            ty: Ty::Ref {
                                mutable: is_mut,
                                inner: Box::new(Ty::Class(sam_cls.clone())),
                            },
                            span,
                        };
                        return TypedExpr {
                            kind: TypedExprKind::MakeDyn {
                                class_name: sam_cls,
                                interface_name: iface_name,
                                expr: Box::new(borrow_expr),
                            },
                            ty: expected.clone(),
                            span,
                        };
                    }
                }
            }
        }

        if let (
            Ty::Ref {
                mutable: src_mut,
                inner: src_inner,
            },
            Ty::Ref {
                mutable: dst_mut,
                inner: dst_inner,
            },
        ) = (&expr.ty, expected)
        {
            if src_inner == dst_inner && *src_mut && !*dst_mut {
                return expr;
            }
            if let (Ty::Class(cls), Ty::Dyn(iface)) = (src_inner.as_ref(), dst_inner.as_ref()) {
                if !*dst_mut || *src_mut {
                    let impls = self
                        .symbols
                        .classes
                        .get(cls)
                        .map(|c| c.implements.iter().any(|i| i == iface))
                        .unwrap_or(false);
                    if impls {
                        let s = expr.span;
                        return TypedExpr {
                            kind: TypedExprKind::MakeDyn {
                                class_name: cls.clone(),
                                interface_name: iface.clone(),
                                expr: Box::new(expr),
                            },
                            ty: expected.clone(),
                            span: s,
                        };
                    } else {
                        self.errors.push(Diagnostic::error(
                            format!("class '{}' does not implement interface '{}'", cls, iface),
                            span,
                        ));
                        return expr;
                    }
                }
            }
        }
        self.errors.push(Diagnostic::error(
            format!("type mismatch: expected '{}', found '{}'", expected, expr.ty),
            span,
        ));
        expr
    }

    fn check_foreach_var_ty(
        &mut self,
        var_ty: Option<&TypeExpr>,
        var_name: &str,
        elem_ty: &Ty,
        span: Span,
    ) {
        if let Some(texpr) = var_ty {
            let declared = self.symbols.resolve_type(texpr, &mut self.errors);
            if declared != Ty::Error && *elem_ty != Ty::Error && declared != *elem_ty {
                if let Ty::Ref {
                    mutable: false,
                    inner,
                } = elem_ty
                {
                    if **inner == declared {
                        self.errors.push(
                            Diagnostic::error(
                                format!(
                                    "type mismatch in for-each loop: expected '{}', found '{}'",
                                    elem_ty, declared
                                ),
                                span,
                            )
                            .with_note(format!(
                                "non-Copy elements are borrowed; use 'for (&{} {} : ...)' or 'for (var {} : ...)'",
                                declared, var_name, var_name
                            )),
                        );
                        return;
                    }
                }
                self.errors.push(Diagnostic::error(
                    format!(
                        "type mismatch in for-each loop: expected '{}', found '{}'",
                        declared, elem_ty
                    ),
                    span,
                ));
            }
        }
    }

    fn check_runtime_foreach(
        &mut self,
        var_ty: Option<&TypeExpr>,
        var_name: &str,
        iterable: &Expr,
        body: &Block,
        span: Span,
    ) -> TypedStmt {
        let id = self.desugar_counter;
        self.desugar_counter += 1;
        let iter_typed = self.check_expr(iterable, None, false);
        let deref_ty = iter_typed.ty.deref_ty().clone();

        if let Ty::Vec(inner_ty) = deref_ty {
            let iter_var = format!("__krp_iter_{}", id);
            let idx_var = format!("__krp_idx_{}", id);
            let is_place = matches!(
                iter_typed.kind,
                TypedExprKind::Local(_) | TypedExprKind::FieldAccess { .. }
            );
            let (stored_init, stored_ty) = if is_place && !matches!(iter_typed.ty, Ty::Ref { .. }) {
                let ref_ty = Ty::Ref {
                    mutable: false,
                    inner: Box::new(iter_typed.ty.clone()),
                };
                (
                    TypedExpr {
                        kind: TypedExprKind::Borrow {
                            mutable: false,
                            expr: Box::new(iter_typed),
                        },
                        ty: ref_ty.clone(),
                        span,
                    },
                    ref_ty,
                )
            } else {
                let ty = iter_typed.ty.clone();
                (iter_typed, ty)
            };

            self.scopes.push_scope();
            self.scopes.declare(iter_var.clone(), stored_ty.clone(), false);
            self.scopes.declare(idx_var.clone(), Ty::Int, true);

            let mut body_stmts = Vec::new();
            self.scopes.push_scope();
            let idx_expr = TypedExpr {
                kind: TypedExprKind::Index {
                    object: Box::new(TypedExpr {
                        kind: TypedExprKind::Local(iter_var.clone()),
                        ty: stored_ty.clone(),
                        span,
                    }),
                    index: Box::new(TypedExpr {
                        kind: TypedExprKind::Local(idx_var.clone()),
                        ty: Ty::Int,
                        span,
                    }),
                },
                ty: (*inner_ty).clone(),
                span,
            };
            let (elem_ty, elem_init) = if inner_ty.is_copy() {
                ((*inner_ty).clone(), idx_expr)
            } else {
                let rty = Ty::Ref {
                    mutable: false,
                    inner: inner_ty.clone(),
                };
                (
                    rty.clone(),
                    TypedExpr {
                        kind: TypedExprKind::Borrow {
                            mutable: false,
                            expr: Box::new(idx_expr),
                        },
                        ty: rty,
                        span,
                    },
                )
            };
            self.check_foreach_var_ty(var_ty, var_name, &elem_ty, span);
            self.scopes.declare(var_name.to_string(), elem_ty.clone(), false);
            body_stmts.push(TypedStmt::VarDecl {
                name: var_name.to_string(),
                ty: elem_ty,
                mutable: false,
                init: elem_init,
            });
            self.loop_depth += 1;
            for s in &body.stmts {
                body_stmts.push(self.check_stmt(s));
            }
            self.loop_depth -= 1;
            self.scopes.pop_scope();
            self.scopes.pop_scope();

            let len_expr = TypedExpr {
                kind: TypedExprKind::VecMethod {
                    method: VecMethodKind::Len,
                    inner_ty: (*inner_ty).clone(),
                    receiver: Box::new(TypedExpr {
                        kind: TypedExprKind::Local(iter_var.clone()),
                        ty: stored_ty.clone(),
                        span,
                    }),
                    args: Vec::new(),
                },
                ty: Ty::Int,
                span,
            };
            let cond = TypedExpr {
                kind: TypedExprKind::Binary {
                    op: BinOp::Lt,
                    left: Box::new(TypedExpr {
                        kind: TypedExprKind::Local(idx_var.clone()),
                        ty: Ty::Int,
                        span,
                    }),
                    right: Box::new(len_expr),
                },
                ty: Ty::Bool,
                span,
            };
            let step = TypedStmt::Assign {
                target: TypedAssignTarget::Local(idx_var.clone()),
                op: AssignOp::AddAssign,
                value: TypedExpr {
                    kind: TypedExprKind::IntLit(1),
                    ty: Ty::Int,
                    span,
                },
            };

            return TypedStmt::Block(TypedBlock {
                stmts: vec![
                    TypedStmt::VarDecl {
                        name: iter_var,
                        ty: stored_ty,
                        mutable: false,
                        init: stored_init,
                    },
                    TypedStmt::For {
                        init: Some(Box::new(TypedStmt::VarDecl {
                            name: idx_var,
                            ty: Ty::Int,
                            mutable: true,
                            init: TypedExpr {
                                kind: TypedExprKind::IntLit(0),
                                ty: Ty::Int,
                                span,
                            },
                        })),
                        cond: Some(cond),
                        step: Some(Box::new(step)),
                        body: TypedBlock { stmts: body_stmts },
                    },
                ],
            });
        }

        if let Ty::Class(cls_name) = deref_ty {
            let next_sig = self
                .symbols
                .classes
                .get(&cls_name)
                .and_then(|c| c.methods.get("next"))
                .cloned();
            if let Some(sig) = next_sig {
                if sig.params.is_empty() && sig.throws_ty.is_none() {
                    if let Some(elem_ty) = sig.ret_ty.unwrap_nullable().cloned() {
                        let rng_var = format!("__krp_rng_{}", id);
                        let opt_var = format!("__krp_opt_{}", id);
                        let rng_ty = iter_typed.ty.clone();
                        let rng_is_ptr = matches!(rng_ty, Ty::Ref { .. });

                        self.check_foreach_var_ty(var_ty, var_name, &elem_ty, span);
                        self.scopes.push_scope();
                        self.scopes.declare(rng_var.clone(), rng_ty.clone(), true);
                        self.scopes.push_scope();
                        self.scopes.declare(var_name.to_string(), elem_ty.clone(), false);

                        let next_call = TypedExpr {
                            kind: TypedExprKind::MethodCall {
                                class_name: cls_name,
                                method_name: "next".to_string(),
                                kind: sig.kind,
                                receiver: Box::new(TypedExpr {
                                    kind: TypedExprKind::Local(rng_var.clone()),
                                    ty: rng_ty.clone(),
                                    span,
                                }),
                                receiver_is_ptr: rng_is_ptr,
                                args: Vec::new(),
                                throws_ty: None,
                            },
                            ty: sig.ret_ty.clone(),
                            span,
                        };

                        let mut loop_stmts = vec![
                            TypedStmt::VarDecl {
                                name: opt_var.clone(),
                                ty: sig.ret_ty.clone(),
                                mutable: false,
                                init: next_call,
                            },
                            TypedStmt::If {
                                cond: TypedExpr {
                                    kind: TypedExprKind::Binary {
                                        op: BinOp::Eq,
                                        left: Box::new(TypedExpr {
                                            kind: TypedExprKind::Local(opt_var.clone()),
                                            ty: sig.ret_ty.clone(),
                                            span,
                                        }),
                                        right: Box::new(TypedExpr {
                                            kind: TypedExprKind::Null,
                                            ty: Ty::Null,
                                            span,
                                        }),
                                    },
                                    ty: Ty::Bool,
                                    span,
                                },
                                then_branch: TypedBlock {
                                    stmts: vec![TypedStmt::Break],
                                },
                                else_branch: None,
                            },
                            TypedStmt::VarDecl {
                                name: var_name.to_string(),
                                ty: elem_ty.clone(),
                                mutable: false,
                                init: TypedExpr {
                                    kind: TypedExprKind::Elvis {
                                        left: Box::new(TypedExpr {
                                            kind: TypedExprKind::Local(opt_var),
                                            ty: sig.ret_ty.clone(),
                                            span,
                                        }),
                                        right: Box::new(default_value_expr(&elem_ty, span)),
                                    },
                                    ty: elem_ty,
                                    span,
                                },
                            },
                        ];

                        self.loop_depth += 1;
                        for s in &body.stmts {
                            loop_stmts.push(self.check_stmt(s));
                        }
                        self.loop_depth -= 1;
                        self.scopes.pop_scope();
                        self.scopes.pop_scope();

                        return TypedStmt::Block(TypedBlock {
                            stmts: vec![
                                TypedStmt::VarDecl {
                                    name: rng_var,
                                    ty: rng_ty,
                                    mutable: true,
                                    init: iter_typed,
                                },
                                TypedStmt::While {
                                    cond: TypedExpr {
                                        kind: TypedExprKind::BoolLit(true),
                                        ty: Ty::Bool,
                                        span,
                                    },
                                    body: TypedBlock { stmts: loop_stmts },
                                },
                            ],
                        });
                    }
                }
            }
        }

        if iter_typed.ty != Ty::Error {
            self.errors.push(Diagnostic::error(
                format!(
                    "type '{}' is not iterable in 'for (var {} : ...)' (expected Vec<T>, Range, or iterator with 'next() -> T?')",
                    iter_typed.ty, var_name
                ),
                iterable.span,
            ));
        }
        TypedStmt::Block(TypedBlock { stmts: Vec::new() })
    }

    pub(crate) fn find_sam_method(
        &self,
        iface_name: &str,
    ) -> Option<crate::symbols::InterfaceMethodInfo> {
        let iface = self.symbols.interfaces.get(iface_name)?;
        let abstract_methods: Vec<&crate::symbols::InterfaceMethodInfo> = iface
            .methods
            .iter()
            .filter(|m| m.default_body.is_none())
            .collect();
        if abstract_methods.len() == 1 && abstract_methods[0].sig.throws_ty.is_none() {
            Some(abstract_methods[0].clone())
        } else {
            None
        }
    }

    pub(crate) fn is_unit_only_enum(&self, enum_name: &str) -> bool {
        self.symbols
            .enums
            .get(enum_name)
            .map(|e| {
                e.variants
                    .iter()
                    .all(|v| matches!(v.payload, crate::symbols::VariantPayload::Unit))
            })
            .unwrap_or(false)
    }
}

fn block_definitely_returns(block: &TypedBlock) -> bool {
    block.stmts.iter().any(stmt_definitely_returns)
}

fn stmt_definitely_returns(stmt: &TypedStmt) -> bool {
    match stmt {
        TypedStmt::Return(_) | TypedStmt::Throw(_) => true,
        TypedStmt::Block(b) => block_definitely_returns(b),
        TypedStmt::If {
            then_branch,
            else_branch: Some(eb),
            ..
        } => block_definitely_returns(then_branch) && block_definitely_returns(eb),
        TypedStmt::TryCatch {
            try_block,
            catch_block,
            finally_block,
            ..
        } => {
            finally_block
                .as_ref()
                .map(block_definitely_returns)
                .unwrap_or(false)
                || (block_definitely_returns(try_block) && block_definitely_returns(catch_block))
        }
        TypedStmt::Expr(e) => match &e.kind {
            TypedExprKind::SysCall {
                kind: SysCallKind::Exit,
                ..
            } => true,
            TypedExprKind::StaticCall {
                class_name,
                method_name,
                ..
            } if class_name == "Assert"
                && matches!(
                    method_name.as_str(),
                    "raise" | "fail" | "unreachable" | "todo"
                ) =>
            {
                true
            }
            TypedExprKind::Switch { arms, .. } if !arms.is_empty() => arms.iter().all(|a| match &a.body {
                TypedSwitchBody::Block(b) => block_definitely_returns(b),
                TypedSwitchBody::Expr(_) => false,
            }),
            _ => false,
        },
        TypedStmt::While { cond, body }
            if matches!(cond.kind, TypedExprKind::BoolLit(true)) && !block_has_break(body) =>
        {
            true
        }
        _ => false,
    }
}

fn block_has_break(block: &TypedBlock) -> bool {
    block.stmts.iter().any(stmt_has_break)
}

fn stmt_has_break(stmt: &TypedStmt) -> bool {
    match stmt {
        TypedStmt::Break => true,
        TypedStmt::Block(b) => block_has_break(b),
        TypedStmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            block_has_break(then_branch)
                || else_branch.as_ref().map(block_has_break).unwrap_or(false)
        }
        TypedStmt::TryCatch {
            try_block,
            catch_block,
            finally_block,
            ..
        } => {
            block_has_break(try_block)
                || block_has_break(catch_block)
                || finally_block.as_ref().map(block_has_break).unwrap_or(false)
        }
        _ => false,
    }
}

fn default_value_expr(ty: &Ty, span: Span) -> TypedExpr {
    match ty {
        Ty::Byte | Ty::Char | Ty::Int | Ty::Long => TypedExpr {
            kind: TypedExprKind::IntLit(0),
            ty: ty.clone(),
            span,
        },
        Ty::Float32 | Ty::Float => TypedExpr {
            kind: TypedExprKind::FloatLit(0.0),
            ty: ty.clone(),
            span,
        },
        Ty::Bool => TypedExpr {
            kind: TypedExprKind::BoolLit(false),
            ty: Ty::Bool,
            span,
        },
        Ty::String => TypedExpr {
            kind: TypedExprKind::StringLit(String::new()),
            ty: Ty::String,
            span,
        },
        _ => TypedExpr {
            kind: TypedExprKind::Null,
            ty: ty.clone(),
            span,
        },
    }
}
