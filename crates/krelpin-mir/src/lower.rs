use crate::ir::*;
use krelpin_ast::MethodKind;
use krelpin_sema::{Ty, TypedBlock, TypedExpr, TypedExprKind, TypedProgram, TypedStmt};
use std::collections::{HashMap, HashSet};

pub fn lower_program(typed: &TypedProgram) -> MirProgram {
    let droppable: HashMap<String, bool> = typed
        .classes
        .iter()
        .map(|c| (c.name.clone(), c.has_drop))
        .collect();

    let classes = typed
        .classes
        .iter()
        .map(|c| MirClass {
            name: c.name.clone(),
            implements: c.implements.clone(),
            fields: c.fields.clone(),
            has_drop: c.has_drop,
        })
        .collect();

    let interfaces = typed
        .interfaces
        .iter()
        .map(|i| MirInterface {
            name: i.name.clone(),
            methods: i.methods.clone(),
        })
        .collect();

    let enums = typed
        .enums
        .iter()
        .map(|e| MirEnum {
            name: e.name.clone(),
            variants: e.variants.clone(),
        })
        .collect();

    let mut functions = Vec::new();

    for c in &typed.classes {
        if c.constructors.is_empty() && c.fields.is_empty() {
            functions.push(MirFunction {
                symbol: mangle_ctor(&c.name, 0),
                is_constructor: true,
                owner_class: c.name.clone(),
                receiver: MirReceiver::None,
                params: Vec::new(),
                ret_ty: Ty::Class(c.name.clone()),
                throws_ty: None,
                body: MirBlock { stmts: Vec::new() },
            });
        }
        for (idx, ctor) in c.constructors.iter().enumerate() {
            let mut lowerer = BlockLowerer::new(&droppable);
            let body = lowerer.lower_block(&ctor.body, false);
            functions.push(MirFunction {
                symbol: mangle_ctor(&c.name, idx),
                is_constructor: true,
                owner_class: c.name.clone(),
                receiver: MirReceiver::None,
                params: ctor.params.clone(),
                ret_ty: Ty::Class(c.name.clone()),
                throws_ty: None,
                body,
            });
        }

        for m in &c.methods {
            let mut lowerer = BlockLowerer::new(&droppable);
            let body = lowerer.lower_block(&m.body, false);
            functions.push(MirFunction {
                symbol: mangle_method(&c.name, &m.name),
                is_constructor: false,
                owner_class: c.name.clone(),
                receiver: method_kind_to_receiver(&c.name, m.kind),
                params: m.params.clone(),
                ret_ty: m.ret_ty.clone(),
                throws_ty: m.throws_ty.clone(),
                body,
            });
        }
    }

    for e in &typed.enums {
        for m in &e.methods {
            let mut lowerer = BlockLowerer::new(&droppable);
            let body = lowerer.lower_block(&m.body, false);
            functions.push(MirFunction {
                symbol: mangle_method(&e.name, &m.name),
                is_constructor: false,
                owner_class: e.name.clone(),
                receiver: method_kind_to_receiver(&e.name, m.kind),
                params: m.params.clone(),
                ret_ty: m.ret_ty.clone(),
                throws_ty: m.throws_ty.clone(),
                body,
            });
        }
    }

    let mut static_fields = Vec::new();
    for c in &typed.classes {
        for sf in &c.static_fields {
            static_fields.push(MirStaticField {
                class_name: c.name.clone(),
                name: sf.name.clone(),
                ty: sf.ty.clone(),
                init: sf.init.clone(),
            });
        }
    }

    let mut lambdas = Vec::new();
    for l in &typed.lambdas {
        let mut lowerer = BlockLowerer::new(&droppable);
        let body = lowerer.lower_block(&l.body, false);
        lambdas.push(MirLambdaDef {
            symbol: l.symbol.clone(),
            captures: l.captures.clone(),
            params: l.params.clone(),
            ret_ty: l.ret_ty.clone(),
            body,
        });
    }

    MirProgram {
        entry_class: typed.entry_class.clone(),
        classes,
        interfaces,
        enums,
        extern_fns: typed.extern_fns.clone(),
        link_libs: typed.link_libs.clone(),
        static_fields,
        lambdas,
        functions,
    }
}

struct BlockLowerer<'a> {
    droppable: &'a HashMap<String, bool>,

    scopes: Vec<Vec<(String, String)>>,

    try_boundaries: Vec<usize>,

    loop_boundaries: Vec<usize>,
    moved: HashSet<String>,
}

impl<'a> BlockLowerer<'a> {
    fn new(droppable: &'a HashMap<String, bool>) -> Self {
        Self {
            droppable,
            scopes: Vec::new(),
            try_boundaries: Vec::new(),
            loop_boundaries: Vec::new(),
            moved: HashSet::new(),
        }
    }

    fn lower_block(&mut self, block: &TypedBlock, emit_drops: bool) -> MirBlock {
        self.scopes.push(Vec::new());
        let mut stmts = Vec::new();
        let mut terminated = false;

        for s in &block.stmts {
            match s {
                TypedStmt::VarDecl { name, ty, init, .. } => {
                    self.record_moves(init);
                    if emit_drops {
                        if let Ty::Class(cls) = ty {
                            if self.droppable.get(cls).copied().unwrap_or(false) {
                                if let Some(scope) = self.scopes.last_mut() {
                                    scope.push((name.clone(), cls.clone()));
                                }
                            }
                        }
                    }
                    stmts.push(MirStmt::VarDecl {
                        name: name.clone(),
                        ty: ty.clone(),
                        init: init.clone(),
                    });
                }
                TypedStmt::Assign { target, op, value } => {
                    self.record_moves(value);
                    stmts.push(MirStmt::Assign {
                        target: target.clone(),
                        op: *op,
                        value: value.clone(),
                    });
                }
                TypedStmt::Return(val) => {
                    if let Some(e) = val {
                        self.record_moves(e);
                    }
                    if emit_drops {
                        self.emit_drops_from(0, &mut stmts);
                    }
                    stmts.push(MirStmt::Return(val.clone()));
                    terminated = true;
                }
                TypedStmt::Throw(val) => {
                    self.record_moves(val);
                    if emit_drops {
                        let start_depth = self.try_boundaries.last().copied().unwrap_or(0);
                        self.emit_drops_from(start_depth, &mut stmts);
                    }
                    stmts.push(MirStmt::Throw(val.clone()));
                    terminated = true;
                }
                TypedStmt::TryCatch {
                    try_block,
                    catch_ty,
                    catch_var,
                    catch_block,
                    finally_block,
                } => {
                    self.try_boundaries.push(self.scopes.len());
                    let try_m = self.lower_block(try_block, emit_drops);
                    self.try_boundaries.pop();
                    let catch_m = self.lower_block(catch_block, emit_drops);
                    let finally_m = finally_block
                        .as_ref()
                        .map(|fb| self.lower_block(fb, emit_drops));
                    stmts.push(MirStmt::TryCatch {
                        try_block: try_m,
                        catch_ty: catch_ty.clone(),
                        catch_var: catch_var.clone(),
                        catch_block: catch_m,
                        finally_block: finally_m,
                    });
                }
                TypedStmt::If {
                    cond,
                    then_branch,
                    else_branch,
                } => {
                    let then_m = self.lower_block(then_branch, emit_drops);
                    let else_m = else_branch
                        .as_ref()
                        .map(|b| self.lower_block(b, emit_drops));
                    stmts.push(MirStmt::If {
                        cond: cond.clone(),
                        then_branch: then_m,
                        else_branch: else_m,
                    });
                }
                TypedStmt::While { cond, body } => {
                    self.loop_boundaries.push(self.scopes.len());
                    let body_m = self.lower_block(body, emit_drops);
                    self.loop_boundaries.pop();
                    stmts.push(MirStmt::While {
                        cond: cond.clone(),
                        body: body_m,
                    });
                }
                TypedStmt::For {
                    init,
                    cond,
                    step,
                    body,
                } => {
                    self.scopes.push(Vec::new());
                    let init_m = init.as_ref().map(|i| {
                        let tmp_blk = self.lower_block(
                            &TypedBlock {
                                stmts: vec![(**i).clone()],
                            },
                            false,
                        );
                        Box::new(
                            tmp_blk
                                .stmts
                                .into_iter()
                                .next()
                                .unwrap_or(MirStmt::Block(MirBlock { stmts: Vec::new() })),
                        )
                    });
                    let step_m = step.as_ref().map(|st| {
                        let tmp_blk = self.lower_block(
                            &TypedBlock {
                                stmts: vec![(**st).clone()],
                            },
                            false,
                        );
                        Box::new(
                            tmp_blk
                                .stmts
                                .into_iter()
                                .next()
                                .unwrap_or(MirStmt::Block(MirBlock { stmts: Vec::new() })),
                        )
                    });
                    self.loop_boundaries.push(self.scopes.len());
                    let body_m = self.lower_block(body, emit_drops);
                    self.loop_boundaries.pop();
                    self.scopes.pop();
                    stmts.push(MirStmt::For {
                        init: init_m,
                        cond: cond.clone(),
                        step: step_m,
                        body: body_m,
                    });
                }
                TypedStmt::Break => {
                    if emit_drops {
                        let start = self.loop_boundaries.last().copied().unwrap_or(0);
                        self.emit_drops_from(start, &mut stmts);
                    }
                    stmts.push(MirStmt::Break);
                    terminated = true;
                }
                TypedStmt::Continue => {
                    if emit_drops {
                        let start = self.loop_boundaries.last().copied().unwrap_or(0);
                        self.emit_drops_from(start, &mut stmts);
                    }
                    stmts.push(MirStmt::Continue);
                    terminated = true;
                }
                TypedStmt::Block(b) => {
                    let inner = self.lower_block(b, emit_drops);
                    stmts.push(MirStmt::Block(inner));
                }
                TypedStmt::Expr(e) => {
                    self.record_moves(e);
                    stmts.push(MirStmt::Expr(e.clone()));
                }
            }
        }

        let locals = self.scopes.pop().unwrap_or_default();
        if emit_drops && !terminated {
            for (var_name, class_name) in locals.into_iter().rev() {
                if !self.moved.contains(&var_name) {
                    stmts.push(MirStmt::Drop {
                        var_name,
                        class_name,
                    });
                }
            }
        }

        MirBlock { stmts }
    }

    fn emit_drops_from(&self, min_depth: usize, out: &mut Vec<MirStmt>) {
        for scope in self.scopes[min_depth..].iter().rev() {
            for (var_name, class_name) in scope.iter().rev() {
                if !self.moved.contains(var_name) {
                    out.push(MirStmt::Drop {
                        var_name: var_name.clone(),
                        class_name: class_name.clone(),
                    });
                }
            }
        }
    }

    fn record_moves(&mut self, expr: &TypedExpr) {
        match &expr.kind {
            TypedExprKind::MethodCall {
                kind: MethodKind::Move,
                receiver,
                args,
                ..
            } => {
                if let TypedExprKind::Local(name) = &receiver.kind {
                    self.moved.insert(name.clone());
                }
                for a in args {
                    self.record_moves(a);
                }
            }
            TypedExprKind::New { args, .. }
            | TypedExprKind::StaticCall { args, .. }
            | TypedExprKind::ExternCall { args, .. }
            | TypedExprKind::EnumTuple { args, .. } => {
                for a in args {
                    if let TypedExprKind::Local(name) = &a.kind {
                        if !a.ty.is_copy() {
                            self.moved.insert(name.clone());
                        }
                    }
                    self.record_moves(a);
                }
            }
            TypedExprKind::Local(name) if !expr.ty.is_copy() => {
                self.moved.insert(name.clone());
            }
            _ => {}
        }
    }
}
