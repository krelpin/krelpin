use crate::hir::*;
use crate::symbols::{ConstructorSig, FieldInfo, SymbolTable};
use crate::types::Ty;
use krelpin_ast::*;
use krelpin_span::Span;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct AsyncMethodMeta {
    pub future_name: String,
    pub is_void: bool,
}

pub fn prepare_async_skeletons(program: &mut Program) -> HashMap<(String, String), AsyncMethodMeta> {
    let mut meta = HashMap::new();
    let mut new_classes = Vec::new();

    for item in &mut program.items {
        if let Item::Class(cls) = item {
            if !cls.type_params.is_empty() {
                continue;
            }
            for m in &mut cls.methods {
                if !m.is_async || !m.type_params.is_empty() {
                    continue;
                }
                let future_name = format!("{}_{}__Future", cls.name, m.name);
                let is_void = matches!(m.ret_ty, TypeExpr::Void(_));
                let orig_ret_ty = m.ret_ty.clone();
                let poll_arg = if is_void {
                    TypeExpr::Named("bool".to_string(), m.span)
                } else {
                    orig_ret_ty.clone()
                };
                let poll_ty = TypeExpr::Generic {
                    name: "Poll".to_string(),
                    args: vec![poll_arg.clone()],
                    span: m.span,
                };
                let future_iface = TypeExpr::Generic {
                    name: "Future".to_string(),
                    args: vec![poll_arg],
                    span: m.span,
                };

                let skel = ClassDecl {
                    annotations: Vec::new(),
                    vis: Visibility::Public,
                    name: future_name.clone(),
                    type_params: Vec::new(),
                    implements: vec![future_iface],
                    fields: vec![FieldDecl {
                        annotations: Vec::new(),
                        vis: Visibility::Private,
                        ty: TypeExpr::Named("int".to_string(), m.span),
                        name: "__state".to_string(),
                        default_init: None,
                        span: m.span,
                    }],
                    static_fields: Vec::new(),
                    constructors: vec![ConstructorDecl {
                        annotations: Vec::new(),
                        vis: Visibility::Public,
                        name: future_name.clone(),
                        params: m.params.clone(),
                        body: Block {
                            stmts: vec![Stmt::Assign {
                                target: AssignTarget::Field {
                                    object: Expr {
                                        kind: ExprKind::This,
                                        span: m.span,
                                    },
                                    field: "__state".to_string(),
                                    span: m.span,
                                },
                                op: AssignOp::Assign,
                                value: Expr {
                                    kind: ExprKind::IntLit(0),
                                    span: m.span,
                                },
                                span: m.span,
                            }],
                            span: m.span,
                        },
                        span: m.span,
                    }],
                    methods: vec![MethodDecl {
                        annotations: Vec::new(),
                        vis: Visibility::Public,
                        kind: MethodKind::MutBorrow,
                        is_async: false,
                        ret_ty: poll_ty.clone(),
                        name: "poll".to_string(),
                        type_params: Vec::new(),
                        params: Vec::new(),
                        throws_ty: None,
                        body: Block {
                            stmts: vec![Stmt::Return {
                                value: Some(Expr {
                                    kind: ExprKind::FieldAccess {
                                        object: Box::new(Expr {
                                            kind: ExprKind::GenericType {
                                                name: "Poll".to_string(),
                                                type_args: vec![if is_void {
                                                    TypeExpr::Named("bool".to_string(), m.span)
                                                } else {
                                                    orig_ret_ty.clone()
                                                }],
                                            },
                                            span: m.span,
                                        }),
                                        field: "Pending".to_string(),
                                    },
                                    span: m.span,
                                }),
                                span: m.span,
                            }],
                            span: m.span,
                        },
                        span: m.span,
                    }],
                    nested_classes: Vec::new(),
                    is_std: cls.is_std,
                    span: m.span,
                };

                new_classes.push(Item::Class(skel));
                m.ret_ty = TypeExpr::Named(future_name.clone(), m.span);
                meta.insert(
                    (cls.name.clone(), m.name.clone()),
                    AsyncMethodMeta {
                        future_name,
                        is_void,
                    },
                );
            }
        }
    }

    program.items.extend(new_classes);
    meta
}

pub struct LoweredAsync {
    pub future_class: TypedClass,
    pub wrapper_body: TypedBlock,
    pub field_infos: Vec<FieldInfo>,
    pub ctor_sig: ConstructorSig,
}

pub fn lower_async_method(
    future_name: &str,
    implements: Vec<String>,
    params: &[(String, Ty)],
    orig_body: TypedBlock,
    poll_enum_name: &str,
    is_void: bool,
    symbols: &SymbolTable,
) -> LoweredAsync {
    let mut builder = StateMachineBuilder::new(
        future_name.to_string(),
        poll_enum_name.to_string(),
        params,
        symbols,
    );

    builder.lower_block(&orig_body);

    if is_void {
        builder.emit_ready(None, Span::default());
    }

    let ctor_body = builder.build_ctor_body(params);
    let field_infos: Vec<FieldInfo> = builder
        .fields
        .iter()
        .map(|(n, t)| FieldInfo {
            name: n.clone(),
            vis: Visibility::Private,
            ty: t.clone(),
            has_default: false,
        })
        .collect();
    let fields = builder.fields.clone();
    let poll_body = builder.finish_poll_body();

    let ctor_sig = ConstructorSig {
        params: params.to_vec(),
    };

    let future_class = TypedClass {
        name: future_name.to_string(),
        implements,
        fields,
        static_fields: Vec::new(),
        constructors: vec![TypedConstructor {
            params: params.to_vec(),
            body: ctor_body,
        }],
        methods: vec![TypedMethod {
            name: "poll".to_string(),
            kind: MethodKind::MutBorrow,
            params: Vec::new(),
            ret_ty: Ty::Enum(poll_enum_name.to_string()),
            throws_ty: None,
            body: poll_body,
        }],
        has_drop: false,
    };

    let wrapper_args: Vec<TypedExpr> = params
        .iter()
        .map(|(n, t)| TypedExpr {
            kind: TypedExprKind::Local(n.clone()),
            ty: t.clone(),
            span: Span::default(),
        })
        .collect();

    let wrapper_body = TypedBlock {
        stmts: vec![TypedStmt::Return(Some(TypedExpr {
            kind: TypedExprKind::New {
                class_name: future_name.to_string(),
                ctor_index: 0,
                args: wrapper_args,
            },
            ty: Ty::Class(future_name.to_string()),
            span: Span::default(),
        }))],
    };

    LoweredAsync {
        future_class,
        wrapper_body,
        field_infos,
        ctor_sig,
    }
}

#[derive(Debug, Clone)]
struct SlotInfo {
    field_name: String,
    ty: Ty,
    nullable_wrapped: bool,
}

struct StateMachineBuilder<'a> {
    future_name: String,
    poll_enum_name: String,
    fields: Vec<(String, Ty)>,
    scopes: Vec<HashMap<String, SlotInfo>>,
    states: Vec<Vec<TypedStmt>>,
    cur_state: usize,
    next_id: usize,
    loop_stack: Vec<(usize, usize)>,
    symbols: &'a SymbolTable,
}

impl<'a> StateMachineBuilder<'a> {
    fn new(
        future_name: String,
        poll_enum_name: String,
        params: &[(String, Ty)],
        symbols: &'a SymbolTable,
    ) -> Self {
        let mut fields = vec![("__state".to_string(), Ty::Int)];
        let mut root_scope = HashMap::new();
        for (pname, pty) in params {
            fields.push((pname.clone(), pty.clone()));
            root_scope.insert(
                pname.clone(),
                SlotInfo {
                    field_name: pname.clone(),
                    ty: pty.clone(),
                    nullable_wrapped: false,
                },
            );
        }
        Self {
            future_name,
            poll_enum_name,
            fields,
            scopes: vec![root_scope],
            states: vec![Vec::new()],
            cur_state: 0,
            next_id: 0,
            loop_stack: Vec::new(),
            symbols,
        }
    }

    fn fresh(&mut self, prefix: &str) -> String {
        let id = self.next_id;
        self.next_id += 1;
        format!("__{}_{}", prefix, id)
    }

    fn new_state(&mut self) -> usize {
        let id = self.states.len();
        self.states.push(Vec::new());
        id
    }

    fn emit(&mut self, stmt: TypedStmt) {
        self.states[self.cur_state].push(stmt);
    }

    fn this_expr(&self) -> TypedExpr {
        TypedExpr {
            kind: TypedExprKind::This { is_ptr: true },
            ty: Ty::Class(self.future_name.clone()),
            span: Span::default(),
        }
    }

    fn field_read(&self, field: &str, ty: &Ty) -> TypedExpr {
        TypedExpr {
            kind: TypedExprKind::FieldAccess {
                object: Box::new(self.this_expr()),
                field: field.to_string(),
                is_ptr: true,
            },
            ty: ty.clone(),
            span: Span::default(),
        }
    }

    fn field_assign(&self, field: &str, op: AssignOp, value: TypedExpr) -> TypedStmt {
        TypedStmt::Assign {
            target: TypedAssignTarget::Field {
                object: self.this_expr(),
                field: field.to_string(),
                is_ptr: true,
            },
            op,
            value,
        }
    }

    fn jump_to(&mut self, target: usize) {
        self.emit(self.field_assign(
            "__state",
            AssignOp::Assign,
            TypedExpr {
                kind: TypedExprKind::IntLit(target as i64),
                ty: Ty::Int,
                span: Span::default(),
            },
        ));
        self.emit(TypedStmt::Continue);
    }

    fn alloc_local(&mut self, name: &str, ty: &Ty) -> SlotInfo {
        let fname = self.fresh(&format!("loc_{}", name));
        let nullable_wrapped = !ty.is_primitive_scalar() && !ty.is_nullable();
        let stored_ty = if nullable_wrapped {
            Ty::Nullable(Box::new(ty.clone()))
        } else {
            ty.clone()
        };
        self.fields.push((fname.clone(), stored_ty));
        let info = SlotInfo {
            field_name: fname,
            ty: ty.clone(),
            nullable_wrapped,
        };
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), info.clone());
        }
        info
    }

    fn lookup_slot(&self, name: &str) -> Option<SlotInfo> {
        for scope in self.scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                return Some(info.clone());
            }
        }
        None
    }

    fn read_slot(&self, slot: &SlotInfo, span: Span) -> TypedExpr {
        if slot.ty == Ty::String {
            let raw = self.field_read(&slot.field_name, &Ty::String);
            let borrowed = TypedExpr {
                kind: TypedExprKind::Borrow {
                    mutable: false,
                    expr: Box::new(raw),
                },
                ty: Ty::Ref {
                    mutable: false,
                    inner: Box::new(Ty::String),
                },
                span,
            };
            return TypedExpr {
                kind: TypedExprKind::StringConcat {
                    left: Box::new(TypedExpr {
                        kind: TypedExprKind::StringLit(String::new()),
                        ty: Ty::String,
                        span,
                    }),
                    right: Box::new(borrowed),
                },
                ty: Ty::String,
                span,
            };
        }
        if slot.nullable_wrapped {
            let opt_ty = Ty::Nullable(Box::new(slot.ty.clone()));
            let raw = self.field_read(&slot.field_name, &opt_ty);
            TypedExpr {
                kind: TypedExprKind::Elvis {
                    left: Box::new(raw),
                    right: Box::new(zero_expr(&slot.ty, span)),
                },
                ty: slot.ty.clone(),
                span,
            }
        } else {
            self.field_read(&slot.field_name, &slot.ty)
        }
    }

    fn write_slot(&self, slot: &SlotInfo, op: AssignOp, val: TypedExpr) -> TypedStmt {
        let value = if slot.nullable_wrapped {
            let s = val.span;
            TypedExpr {
                kind: TypedExprKind::WrapNullable(Box::new(val)),
                ty: Ty::Nullable(Box::new(slot.ty.clone())),
                span: s,
            }
        } else {
            val
        };
        self.field_assign(&slot.field_name, op, value)
    }

    fn emit_ready(&mut self, val: Option<TypedExpr>, span: Span) {
        self.emit(self.field_assign(
            "__state",
            AssignOp::Assign,
            TypedExpr {
                kind: TypedExprKind::IntLit(-1),
                ty: Ty::Int,
                span,
            },
        ));
        let arg = match val {
            Some(v) => v,
            None => TypedExpr {
                kind: TypedExprKind::BoolLit(true),
                ty: Ty::Bool,
                span,
            },
        };
        self.emit(TypedStmt::Return(Some(TypedExpr {
            kind: TypedExprKind::EnumTuple {
                enum_name: self.poll_enum_name.clone(),
                variant: "Ready".to_string(),
                args: vec![arg],
            },
            ty: Ty::Enum(self.poll_enum_name.clone()),
            span,
        })));
    }

    fn lower_block(&mut self, block: &TypedBlock) {
        self.scopes.push(HashMap::new());
        for stmt in &block.stmts {
            self.lower_stmt(stmt);
        }
        self.scopes.pop();
    }

    fn lower_stmt(&mut self, stmt: &TypedStmt) {
        match stmt {
            TypedStmt::VarDecl { name, ty, init, .. } => {
                let lowered_init = self.lower_expr(init);
                let slot = self.alloc_local(name, ty);
                let stmt = self.write_slot(&slot, AssignOp::Assign, lowered_init);
                self.emit(stmt);
            }
            TypedStmt::Assign { target, op, value } => {
                let lowered_val = self.lower_expr(value);
                match target {
                    TypedAssignTarget::Local(name) => {
                        if let Some(slot) = self.lookup_slot(name) {
                            let st = self.write_slot(&slot, *op, lowered_val);
                            self.emit(st);
                        } else {
                            self.emit(TypedStmt::Assign {
                                target: target.clone(),
                                op: *op,
                                value: lowered_val,
                            });
                        }
                    }
                    TypedAssignTarget::Field {
                        object,
                        field,
                        is_ptr,
                    } => {
                        let obj = self.lower_expr(object);
                        self.emit(TypedStmt::Assign {
                            target: TypedAssignTarget::Field {
                                object: obj,
                                field: field.clone(),
                                is_ptr: *is_ptr,
                            },
                            op: *op,
                            value: lowered_val,
                        });
                    }
                    TypedAssignTarget::StaticField { .. } => {
                        self.emit(TypedStmt::Assign {
                            target: target.clone(),
                            op: *op,
                            value: lowered_val,
                        });
                    }
                    TypedAssignTarget::Index {
                        object,
                        index,
                        inner_ty,
                    } => {
                        let obj = self.lower_expr(object);
                        let idx = self.lower_expr(index);
                        self.emit(TypedStmt::Assign {
                            target: TypedAssignTarget::Index {
                                object: obj,
                                index: idx,
                                inner_ty: inner_ty.clone(),
                            },
                            op: *op,
                            value: lowered_val,
                        });
                    }
                }
            }
            TypedStmt::Expr(e) => {
                let le = self.lower_expr(e);
                self.emit(TypedStmt::Expr(le));
            }
            TypedStmt::Return(opt_e) => {
                let val = opt_e.as_ref().map(|e| self.lower_expr(e));
                let span = opt_e.as_ref().map(|e| e.span).unwrap_or_default();
                self.emit_ready(val, span);
            }
            TypedStmt::Block(b) => {
                self.lower_block(b);
            }
            TypedStmt::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let cond_e = self.lower_expr(cond);
                let then_st = self.new_state();
                let join_st = self.new_state();
                let else_st = if else_branch.is_some() {
                    self.new_state()
                } else {
                    join_st
                };

                self.emit(TypedStmt::If {
                    cond: cond_e,
                    then_branch: TypedBlock {
                        stmts: vec![self.field_assign(
                            "__state",
                            AssignOp::Assign,
                            TypedExpr {
                                kind: TypedExprKind::IntLit(then_st as i64),
                                ty: Ty::Int,
                                span: cond.span,
                            },
                        )],
                    },
                    else_branch: Some(TypedBlock {
                        stmts: vec![self.field_assign(
                            "__state",
                            AssignOp::Assign,
                            TypedExpr {
                                kind: TypedExprKind::IntLit(else_st as i64),
                                ty: Ty::Int,
                                span: cond.span,
                            },
                        )],
                    }),
                });
                self.emit(TypedStmt::Continue);

                self.cur_state = then_st;
                self.lower_block(then_branch);
                self.jump_to(join_st);

                if let Some(eb) = else_branch {
                    self.cur_state = else_st;
                    self.lower_block(eb);
                    self.jump_to(join_st);
                }

                self.cur_state = join_st;
            }
            TypedStmt::While { cond, body } => {
                let cond_st = self.new_state();
                let body_st = self.new_state();
                let exit_st = self.new_state();

                self.jump_to(cond_st);

                self.cur_state = cond_st;
                let cond_e = self.lower_expr(cond);
                self.emit(TypedStmt::If {
                    cond: cond_e,
                    then_branch: TypedBlock {
                        stmts: vec![self.field_assign(
                            "__state",
                            AssignOp::Assign,
                            TypedExpr {
                                kind: TypedExprKind::IntLit(body_st as i64),
                                ty: Ty::Int,
                                span: cond.span,
                            },
                        )],
                    },
                    else_branch: Some(TypedBlock {
                        stmts: vec![self.field_assign(
                            "__state",
                            AssignOp::Assign,
                            TypedExpr {
                                kind: TypedExprKind::IntLit(exit_st as i64),
                                ty: Ty::Int,
                                span: cond.span,
                            },
                        )],
                    }),
                });
                self.emit(TypedStmt::Continue);

                self.loop_stack.push((cond_st, exit_st));
                self.cur_state = body_st;
                self.lower_block(body);
                self.jump_to(cond_st);
                self.loop_stack.pop();

                self.cur_state = exit_st;
            }
            TypedStmt::For {
                init,
                cond,
                step,
                body,
            } => {
                self.scopes.push(HashMap::new());
                if let Some(i) = init {
                    self.lower_stmt(i);
                }
                let cond_st = self.new_state();
                let body_st = self.new_state();
                let step_st = self.new_state();
                let exit_st = self.new_state();

                self.jump_to(cond_st);

                self.cur_state = cond_st;
                if let Some(c) = cond {
                    let cond_e = self.lower_expr(c);
                    self.emit(TypedStmt::If {
                        cond: cond_e,
                        then_branch: TypedBlock {
                            stmts: vec![self.field_assign(
                                "__state",
                                AssignOp::Assign,
                                TypedExpr {
                                    kind: TypedExprKind::IntLit(body_st as i64),
                                    ty: Ty::Int,
                                    span: c.span,
                                },
                            )],
                        },
                        else_branch: Some(TypedBlock {
                            stmts: vec![self.field_assign(
                                "__state",
                                AssignOp::Assign,
                                TypedExpr {
                                    kind: TypedExprKind::IntLit(exit_st as i64),
                                    ty: Ty::Int,
                                    span: c.span,
                                },
                            )],
                        }),
                    });
                    self.emit(TypedStmt::Continue);
                } else {
                    self.jump_to(body_st);
                }

                self.loop_stack.push((step_st, exit_st));
                self.cur_state = body_st;
                self.lower_block(body);
                self.jump_to(step_st);
                self.loop_stack.pop();

                self.cur_state = step_st;
                if let Some(s) = step {
                    self.lower_stmt(s);
                }
                self.jump_to(cond_st);

                self.scopes.pop();
                self.cur_state = exit_st;
            }
            TypedStmt::Break => {
                if let Some(&(_, exit_st)) = self.loop_stack.last() {
                    self.jump_to(exit_st);
                }
            }
            TypedStmt::Continue => {
                if let Some(&(cont_st, _)) = self.loop_stack.last() {
                    self.jump_to(cont_st);
                }
            }
            TypedStmt::Throw(e) => {
                let le = self.lower_expr(e);
                self.emit(TypedStmt::Throw(le));
            }
            TypedStmt::TryCatch {
                try_block,
                catch_ty,
                catch_var,
                catch_block,
                finally_block,
            } => {
                let tb = self.lower_inline_block(try_block);
                let cb = self.lower_inline_block(catch_block);
                let fb = finally_block.as_ref().map(|b| self.lower_inline_block(b));
                self.emit(TypedStmt::TryCatch {
                    try_block: tb,
                    catch_ty: catch_ty.clone(),
                    catch_var: catch_var.clone(),
                    catch_block: cb,
                    finally_block: fb,
                });
            }
        }
    }

    fn lower_inline_block(&mut self, b: &TypedBlock) -> TypedBlock {
        let mut stmts = Vec::new();
        for s in &b.stmts {
            match s {
                TypedStmt::Expr(e) => stmts.push(TypedStmt::Expr(self.lower_expr(e))),
                other => stmts.push(other.clone()),
            }
        }
        TypedBlock { stmts }
    }

    fn lower_expr(&mut self, expr: &TypedExpr) -> TypedExpr {
        let span = expr.span;
        let ty = expr.ty.clone();
        match &expr.kind {
            TypedExprKind::Local(name) => {
                if let Some(slot) = self.lookup_slot(name) {
                    self.read_slot(&slot, span)
                } else {
                    expr.clone()
                }
            }
            TypedExprKind::Await {
                future,
                fut_ty,
                poll_enum_name,
                ready_ty,
            } => {
                let lowered_fut = self.lower_expr(future);
                let fut_field = self.fresh("fut");
                let box_ty = Ty::Box(Box::new(fut_ty.clone()));
                let opt_box_ty = Ty::Nullable(Box::new(box_ty.clone()));
                self.fields.push((fut_field.clone(), opt_box_ty.clone()));

                let res_slot = if *ready_ty != Ty::Void {
                    let rname = self.fresh("res");
                    Some(self.alloc_local(&rname, ready_ty))
                } else {
                    None
                };

                self.emit(self.field_assign(
                    &fut_field,
                    AssignOp::Assign,
                    TypedExpr {
                        kind: TypedExprKind::BoxNew {
                            inner_ty: fut_ty.clone(),
                            value: Box::new(lowered_fut),
                        },
                        ty: box_ty,
                        span,
                    },
                ));

                let poll_st = self.new_state();
                let resume_st = self.new_state();
                self.jump_to(poll_st);

                self.cur_state = poll_st;
                let borrowed_fut = TypedExpr {
                    kind: TypedExprKind::BoxBorrow {
                        mutable: true,
                        inner_ty: fut_ty.clone(),
                        expr: Box::new(self.field_read(&fut_field, &opt_box_ty)),
                    },
                    ty: Ty::Ref {
                        mutable: true,
                        inner: Box::new(fut_ty.clone()),
                    },
                    span,
                };
                let poll_call = match fut_ty {
                    Ty::Class(cls) => TypedExpr {
                        kind: TypedExprKind::MethodCall {
                            class_name: cls.clone(),
                            method_name: "poll".to_string(),
                            kind: MethodKind::MutBorrow,
                            receiver: Box::new(borrowed_fut),
                            receiver_is_ptr: true,
                            args: Vec::new(),
                            throws_ty: None,
                        },
                        ty: Ty::Enum(poll_enum_name.clone()),
                        span,
                    },
                    Ty::Dyn(iface) => TypedExpr {
                        kind: TypedExprKind::DynMethodCall {
                            interface_name: iface.clone(),
                            method_name: "poll".to_string(),
                            kind: MethodKind::MutBorrow,
                            receiver: Box::new(borrowed_fut),
                            args: Vec::new(),
                            throws_ty: None,
                        },
                        ty: Ty::Enum(poll_enum_name.clone()),
                        span,
                    },
                    _ => unreachable!(),
                };

                let p_var = self.fresh("p");
                self.emit(TypedStmt::VarDecl {
                    name: p_var.clone(),
                    ty: Ty::Enum(poll_enum_name.clone()),
                    mutable: false,
                    init: poll_call,
                });

                let v_var = self.fresh("val");
                let mut ready_stmts = Vec::new();
                if let Some(ref slot) = res_slot {
                    ready_stmts.push(self.write_slot(
                        slot,
                        AssignOp::Assign,
                        TypedExpr {
                            kind: TypedExprKind::Local(v_var.clone()),
                            ty: ready_ty.clone(),
                            span,
                        },
                    ));
                }
                let done_var = self.fresh("done");
                ready_stmts.push(TypedStmt::VarDecl {
                    name: done_var,
                    ty: fut_ty.clone(),
                    mutable: false,
                    init: TypedExpr {
                        kind: TypedExprKind::BoxUnbox {
                            inner_ty: fut_ty.clone(),
                            expr: Box::new(self.field_read(&fut_field, &opt_box_ty)),
                            was_nullable: true,
                        },
                        ty: fut_ty.clone(),
                        span,
                    },
                });
                ready_stmts.push(self.field_assign(
                    &fut_field,
                    AssignOp::Assign,
                    TypedExpr {
                        kind: TypedExprKind::Null,
                        ty: opt_box_ty,
                        span,
                    },
                ));
                ready_stmts.push(self.field_assign(
                    "__state",
                    AssignOp::Assign,
                    TypedExpr {
                        kind: TypedExprKind::IntLit(resume_st as i64),
                        ty: Ty::Int,
                        span,
                    },
                ));

                let pending_arm = TypedSwitchArm {
                    pattern: TypedPattern::Unit {
                        variant: "Pending".to_string(),
                    },
                    body: TypedSwitchBody::Block(TypedBlock {
                        stmts: vec![TypedStmt::Return(Some(TypedExpr {
                            kind: TypedExprKind::EnumUnit {
                                enum_name: self.poll_enum_name.clone(),
                                variant: "Pending".to_string(),
                            },
                            ty: Ty::Enum(self.poll_enum_name.clone()),
                            span,
                        }))],
                    }),
                };

                let payload_ty = self
                    .symbols
                    .enums
                    .get(poll_enum_name)
                    .and_then(|e| e.find_variant("Ready"))
                    .and_then(|v| match &v.payload {
                        crate::symbols::VariantPayload::Tuple(fs) => {
                            fs.first().map(|(_, t)| t.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| ready_ty.clone());

                let ready_arm = TypedSwitchArm {
                    pattern: TypedPattern::Tuple {
                        variant: "Ready".to_string(),
                        bindings: vec![(v_var, payload_ty)],
                    },
                    body: TypedSwitchBody::Block(TypedBlock { stmts: ready_stmts }),
                };

                self.emit(TypedStmt::Expr(TypedExpr {
                    kind: TypedExprKind::Switch {
                        kind: TypedSwitchKind::Enum(poll_enum_name.clone()),
                        scrutinee: Box::new(TypedExpr {
                            kind: TypedExprKind::Local(p_var),
                            ty: Ty::Enum(poll_enum_name.clone()),
                            span,
                        }),
                        scrutinee_is_ptr: false,
                        arms: vec![pending_arm, ready_arm],
                    },
                    ty: Ty::Void,
                    span,
                }));
                self.emit(TypedStmt::Continue);

                self.cur_state = resume_st;
                if let Some(slot) = res_slot {
                    self.read_slot(&slot, span)
                } else {
                    TypedExpr {
                        kind: TypedExprKind::BoolLit(true),
                        ty: Ty::Void,
                        span,
                    }
                }
            }
            TypedExprKind::Binary { op, left, right } => {
                let l = self.lower_expr(left);
                let r = self.lower_expr(right);
                TypedExpr {
                    kind: TypedExprKind::Binary {
                        op: *op,
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::StringConcat { left, right } => {
                let l = self.lower_expr(left);
                let r = self.lower_expr(right);
                TypedExpr {
                    kind: TypedExprKind::StringConcat {
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::Unary { op, expr: inner } => {
                let i = self.lower_expr(inner);
                TypedExpr {
                    kind: TypedExprKind::Unary {
                        op: *op,
                        expr: Box::new(i),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::Borrow {
                mutable,
                expr: inner,
            } => {
                if let TypedExprKind::Local(name) = &inner.kind {
                    if let Some(slot) = self.lookup_slot(name) {
                        if !slot.nullable_wrapped {
                            return TypedExpr {
                                kind: TypedExprKind::Borrow {
                                    mutable: *mutable,
                                    expr: Box::new(self.field_read(&slot.field_name, &slot.ty)),
                                },
                                ty,
                                span,
                            };
                        }
                    }
                }
                let i = self.lower_expr(inner);
                TypedExpr {
                    kind: TypedExprKind::Borrow {
                        mutable: *mutable,
                        expr: Box::new(i),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::Cast {
                expr: inner,
                target_ty,
            } => {
                let i = self.lower_expr(inner);
                TypedExpr {
                    kind: TypedExprKind::Cast {
                        expr: Box::new(i),
                        target_ty: target_ty.clone(),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::WrapNullable(inner) => {
                let i = self.lower_expr(inner);
                TypedExpr {
                    kind: TypedExprKind::WrapNullable(Box::new(i)),
                    ty,
                    span,
                }
            }
            TypedExprKind::Elvis { left, right } => {
                let l = self.lower_expr(left);
                let r = self.lower_expr(right);
                TypedExpr {
                    kind: TypedExprKind::Elvis {
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                let c = self.lower_expr(cond);
                let t = self.lower_expr(then_expr);
                let e = self.lower_expr(else_expr);
                TypedExpr {
                    kind: TypedExprKind::Ternary {
                        cond: Box::new(c),
                        then_expr: Box::new(t),
                        else_expr: Box::new(e),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::New {
                class_name,
                ctor_index,
                args,
            } => {
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::New {
                        class_name: class_name.clone(),
                        ctor_index: *ctor_index,
                        args: la,
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::StaticCall {
                class_name,
                method_name,
                args,
                throws_ty,
            } => {
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::StaticCall {
                        class_name: class_name.clone(),
                        method_name: method_name.clone(),
                        args: la,
                        throws_ty: throws_ty.clone(),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::ExternCall {
                c_symbol,
                param_tys,
                args,
                ret_ty,
            } => {
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::ExternCall {
                        c_symbol: c_symbol.clone(),
                        param_tys: param_tys.clone(),
                        args: la,
                        ret_ty: ret_ty.clone(),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::MethodCall {
                class_name,
                method_name,
                kind,
                receiver,
                receiver_is_ptr,
                args,
                throws_ty,
            } => {
                let r = self.lower_expr(receiver);
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::MethodCall {
                        class_name: class_name.clone(),
                        method_name: method_name.clone(),
                        kind: *kind,
                        receiver: Box::new(r),
                        receiver_is_ptr: *receiver_is_ptr,
                        args: la,
                        throws_ty: throws_ty.clone(),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::DynMethodCall {
                interface_name,
                method_name,
                kind,
                receiver,
                args,
                throws_ty,
            } => {
                let r = self.lower_expr(receiver);
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::DynMethodCall {
                        interface_name: interface_name.clone(),
                        method_name: method_name.clone(),
                        kind: *kind,
                        receiver: Box::new(r),
                        args: la,
                        throws_ty: throws_ty.clone(),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::StringMethod {
                method,
                receiver,
                args,
            } => {
                let r = self.lower_expr(receiver);
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::StringMethod {
                        method: *method,
                        receiver: Box::new(r),
                        args: la,
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::IntMethod {
                method,
                receiver,
                args,
            } => {
                let r = self.lower_expr(receiver);
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::IntMethod {
                        method: *method,
                        receiver: Box::new(r),
                        args: la,
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::FloatMethod {
                method,
                receiver,
                args,
            } => {
                let r = self.lower_expr(receiver);
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::FloatMethod {
                        method: *method,
                        receiver: Box::new(r),
                        args: la,
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::VecMethod {
                method,
                inner_ty,
                receiver,
                args,
            } => {
                let r = self.lower_expr(receiver);
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::VecMethod {
                        method: *method,
                        inner_ty: inner_ty.clone(),
                        receiver: Box::new(r),
                        args: la,
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::SysCall { kind, args } => {
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::SysCall {
                        kind: *kind,
                        args: la,
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::FieldAccess {
                object,
                field,
                is_ptr,
            } => {
                let o = self.lower_expr(object);
                TypedExpr {
                    kind: TypedExprKind::FieldAccess {
                        object: Box::new(o),
                        field: field.clone(),
                        is_ptr: *is_ptr,
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::EnumTuple {
                enum_name,
                variant,
                args,
            } => {
                let la = args.iter().map(|a| self.lower_expr(a)).collect();
                TypedExpr {
                    kind: TypedExprKind::EnumTuple {
                        enum_name: enum_name.clone(),
                        variant: variant.clone(),
                        args: la,
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::Index { object, index } => {
                let o = self.lower_expr(object);
                let i = self.lower_expr(index);
                TypedExpr {
                    kind: TypedExprKind::Index {
                        object: Box::new(o),
                        index: Box::new(i),
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::ArrayLit { elem_ty, elems } => {
                let le = elems.iter().map(|e| self.lower_expr(e)).collect();
                TypedExpr {
                    kind: TypedExprKind::ArrayLit {
                        elem_ty: elem_ty.clone(),
                        elems: le,
                    },
                    ty,
                    span,
                }
            }
            TypedExprKind::MakeDyn {
                class_name,
                interface_name,
                expr: inner,
            } => {
                let i = self.lower_expr(inner);
                TypedExpr {
                    kind: TypedExprKind::MakeDyn {
                        class_name: class_name.clone(),
                        interface_name: interface_name.clone(),
                        expr: Box::new(i),
                    },
                    ty,
                    span,
                }
            }
            _ => expr.clone(),
        }
    }

    fn build_ctor_body(&self, params: &[(String, Ty)]) -> TypedBlock {
        let mut stmts = Vec::new();
        let param_names: std::collections::HashSet<&str> =
            params.iter().map(|(n, _)| n.as_str()).collect();
        for (fname, fty) in &self.fields {
            if fname == "__state" {
                stmts.push(self.field_assign(
                    "__state",
                    AssignOp::Assign,
                    TypedExpr {
                        kind: TypedExprKind::IntLit(0),
                        ty: Ty::Int,
                        span: Span::default(),
                    },
                ));
            } else if param_names.contains(fname.as_str()) {
                stmts.push(self.field_assign(
                    fname,
                    AssignOp::Assign,
                    TypedExpr {
                        kind: TypedExprKind::Local(fname.clone()),
                        ty: fty.clone(),
                        span: Span::default(),
                    },
                ));
            } else {
                stmts.push(self.field_assign(
                    fname,
                    AssignOp::Assign,
                    zero_expr(fty, Span::default()),
                ));
            }
        }
        TypedBlock { stmts }
    }

    fn finish_poll_body(mut self) -> TypedBlock {
        let mut chain: Option<TypedBlock> = Some(TypedBlock {
            stmts: vec![TypedStmt::Return(Some(TypedExpr {
                kind: TypedExprKind::EnumUnit {
                    enum_name: self.poll_enum_name.clone(),
                    variant: "Pending".to_string(),
                },
                ty: Ty::Enum(self.poll_enum_name.clone()),
                span: Span::default(),
            }))],
        });

        let states = std::mem::take(&mut self.states);
        for (state_id, stmts) in states.into_iter().enumerate().rev() {
            let cond = TypedExpr {
                kind: TypedExprKind::Binary {
                    op: BinOp::Eq,
                    left: Box::new(self.field_read("__state", &Ty::Int)),
                    right: Box::new(TypedExpr {
                        kind: TypedExprKind::IntLit(state_id as i64),
                        ty: Ty::Int,
                        span: Span::default(),
                    }),
                },
                ty: Ty::Bool,
                span: Span::default(),
            };
            let if_stmt = TypedStmt::If {
                cond,
                then_branch: TypedBlock { stmts },
                else_branch: chain,
            };
            chain = Some(TypedBlock {
                stmts: vec![if_stmt],
            });
        }

        let loop_body = chain.unwrap_or(TypedBlock { stmts: Vec::new() });
        TypedBlock {
            stmts: vec![TypedStmt::While {
                cond: TypedExpr {
                    kind: TypedExprKind::BoolLit(true),
                    ty: Ty::Bool,
                    span: Span::default(),
                },
                body: loop_body,
            }],
        }
    }
}

fn zero_expr(ty: &Ty, span: Span) -> TypedExpr {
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
        Ty::Nullable(_) => TypedExpr {
            kind: TypedExprKind::Null,
            ty: ty.clone(),
            span,
        },
        _ => TypedExpr {
            kind: TypedExprKind::Null,
            ty: ty.clone(),
            span,
        },
    }
}
