use crate::place::{AccessDepth, BorrowKind, LocalDecl, LocalId, Place, PlaceElem};
use krelpin_ast::{AssignOp, MethodKind};
use krelpin_sema::{
    Ty, TypedAssignTarget, TypedBlock, TypedExpr, TypedExprKind, TypedPattern, TypedStmt,
    TypedSwitchBody,
};
use krelpin_span::Span;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct BasicBlockId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Location {
    pub block: BasicBlockId,
    pub stmt_index: usize,
}

#[derive(Debug, Clone)]
pub(crate) enum CfgStmt {
    StorageDead(LocalId, Span),
    IllegalAccess {
        msg: String,
        note: String,
        span: Span,
    },
    Init {
        place: Place,
    },
    Read {
        place: Place,
        span: Span,
    },
    Mutate {
        place: Place,
        depth: AccessDepth,
        span: Span,
    },
    Move {
        place: Place,
        ty: Ty,
        span: Span,
    },
    Borrow {
        dest: Option<LocalId>,
        kind: BorrowKind,
        borrowed: Place,
        span: Span,
    },
    CopyRef {
        dest: LocalId,
        src: Option<LocalId>,
        from_caller_this: bool,
    },
    UseRef {
        local: LocalId,
    },
    CallBorrows {
        borrows: Vec<(Place, BorrowKind, Span)>,
    },
    ReturnRef {
        src_local: Option<LocalId>,
        origin_place: Option<Place>,
        from_caller_this: bool,
        span: Span,
    },
}

#[derive(Debug, Clone)]
pub(crate) enum Terminator {
    Goto(BasicBlockId),
    Branch(Vec<BasicBlockId>),
    Return(Span),
    Throw(Span),
    Unreachable,
}

impl Terminator {
    pub(crate) fn successors(&self) -> Vec<BasicBlockId> {
        match self {
            Terminator::Goto(bb) => vec![*bb],
            Terminator::Branch(targets) => targets.clone(),
            Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct BasicBlockData {
    pub stmts: Vec<CfgStmt>,
    pub terminator: Terminator,
}

#[derive(Debug, Clone)]
pub(crate) struct CfgBody {
    pub locals: Vec<LocalDecl>,
    pub blocks: Vec<BasicBlockData>,
    pub method_kind: MethodKind,
    pub this_local: Option<LocalId>,
    pub back_edges: HashSet<(BasicBlockId, BasicBlockId)>,
}

impl CfgBody {
    pub(crate) fn predecessors(&self) -> Vec<Vec<BasicBlockId>> {
        let mut preds = vec![Vec::new(); self.blocks.len()];
        for (idx, bb) in self.blocks.iter().enumerate() {
            for succ in bb.terminator.successors() {
                preds[succ.0].push(BasicBlockId(idx));
            }
        }
        preds
    }

    pub(crate) fn reachable_blocks(&self) -> Vec<bool> {
        let mut seen = vec![false; self.blocks.len()];
        if self.blocks.is_empty() {
            return seen;
        }
        let mut stack = vec![BasicBlockId(0)];
        seen[0] = true;
        while let Some(bb) = stack.pop() {
            for succ in self.blocks[bb.0].terminator.successors() {
                if !seen[succ.0] {
                    seen[succ.0] = true;
                    stack.push(succ);
                }
            }
        }
        seen
    }
}

struct LoopTargets {
    continue_bb: BasicBlockId,
    break_bb: BasicBlockId,
    scope_depth: usize,
}

pub(crate) struct CfgBuilder {
    locals: Vec<LocalDecl>,
    blocks: Vec<BasicBlockData>,
    current_bb: BasicBlockId,
    scopes: Vec<HashMap<String, LocalId>>,
    scope_locals: Vec<Vec<LocalId>>,
    loop_stack: Vec<LoopTargets>,
    catch_stack: Vec<BasicBlockId>,
    method_kind: MethodKind,
    this_local: Option<LocalId>,
    back_edges: HashSet<(BasicBlockId, BasicBlockId)>,
    terminated: bool,
}

impl CfgBuilder {
    pub(crate) fn build(
        params: &[(String, Ty)],
        method_kind: MethodKind,
        body: &TypedBlock,
    ) -> CfgBody {
        let mut b = Self {
            locals: Vec::new(),
            blocks: vec![BasicBlockData {
                stmts: Vec::new(),
                terminator: Terminator::Return(Span::new(0, 0)),
            }],
            current_bb: BasicBlockId(0),
            scopes: vec![HashMap::new()],
            scope_locals: vec![Vec::new()],
            loop_stack: Vec::new(),
            catch_stack: Vec::new(),
            method_kind,
            this_local: None,
            back_edges: HashSet::new(),
            terminated: false,
        };

        if method_kind != MethodKind::Static {
            let this_ty = match method_kind {
                MethodKind::Borrow => Ty::Ref {
                    mutable: false,
                    inner: Box::new(Ty::Class("this".to_string())),
                },
                MethodKind::MutBorrow => Ty::Ref {
                    mutable: true,
                    inner: Box::new(Ty::Class("this".to_string())),
                },
                MethodKind::Move => Ty::Class("this".to_string()),
                MethodKind::Static => unreachable!(),
            };
            let id = b.alloc_local(LocalDecl {
                name: "this".to_string(),
                ty: this_ty,
                is_param: true,
                is_this: true,
                is_ref_param: matches!(method_kind, MethodKind::Borrow | MethodKind::MutBorrow),
            });
            b.this_local = Some(id);
            b.emit(CfgStmt::Init {
                place: Place::from_local(id),
            });
        }

        for (pname, pty) in params {
            let is_ref = matches!(pty, Ty::Ref { .. });
            let id = b.alloc_local(LocalDecl {
                name: pname.clone(),
                ty: pty.clone(),
                is_param: true,
                is_this: false,
                is_ref_param: is_ref,
            });
            b.scopes.last_mut().unwrap().insert(pname.clone(), id);
            b.emit(CfgStmt::Init {
                place: Place::from_local(id),
            });
        }

        b.lower_block(body);

        if !b.terminated {
            b.terminate(Terminator::Return(Span::new(0, 0)));
        }

        CfgBody {
            locals: b.locals,
            blocks: b.blocks,
            method_kind: b.method_kind,
            this_local: b.this_local,
            back_edges: b.back_edges,
        }
    }

    fn alloc_local(&mut self, decl: LocalDecl) -> LocalId {
        let id = LocalId(self.locals.len());
        self.locals.push(decl);
        id
    }

    fn new_block(&mut self) -> BasicBlockId {
        let id = BasicBlockId(self.blocks.len());
        self.blocks.push(BasicBlockData {
            stmts: Vec::new(),
            terminator: Terminator::Unreachable,
        });
        id
    }

    fn switch_to(&mut self, bb: BasicBlockId) {
        self.current_bb = bb;
        self.terminated = false;
    }

    fn emit(&mut self, stmt: CfgStmt) {
        if !self.terminated {
            self.blocks[self.current_bb.0].stmts.push(stmt);
        }
    }

    fn terminate(&mut self, term: Terminator) {
        if !self.terminated {
            self.blocks[self.current_bb.0].terminator = term;
            self.terminated = true;
        }
    }

    fn lookup_local(&self, name: &str) -> Option<LocalId> {
        for scope in self.scopes.iter().rev() {
            if let Some(&id) = scope.get(name) {
                return Some(id);
            }
        }
        None
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
        self.scope_locals.push(Vec::new());
    }

    fn pop_scope(&mut self, emit_dead: bool, span: Span) {
        self.scopes.pop();
        if let Some(locals) = self.scope_locals.pop() {
            if emit_dead && !self.terminated {
                for id in locals.into_iter().rev() {
                    self.emit(CfgStmt::StorageDead(id, span));
                }
            }
        }
    }

    fn emit_dead_from_depth(&mut self, from_depth: usize, span: Span) {
        let mut to_kill = Vec::new();
        for scope in self.scope_locals[from_depth..].iter().rev() {
            for &id in scope.iter().rev() {
                to_kill.push(id);
            }
        }
        for id in to_kill {
            self.emit(CfgStmt::StorageDead(id, span));
        }
    }

    fn lower_block(&mut self, block: &TypedBlock) {
        self.push_scope();
        for stmt in &block.stmts {
            if self.terminated {
                break;
            }
            self.lower_stmt(stmt);
        }
        self.pop_scope(true, Span::default());
    }

    fn lower_stmt(&mut self, stmt: &TypedStmt) {
        match stmt {
            TypedStmt::VarDecl { name, ty, init, .. } => {
                let is_ref = matches!(ty, Ty::Ref { .. });
                let id = self.alloc_local(LocalDecl {
                    name: name.clone(),
                    ty: ty.clone(),
                    is_param: false,
                    is_this: false,
                    is_ref_param: false,
                });
                if is_ref {
                    self.lower_ref_init(id, init);
                } else {
                    self.lower_expr(init, true);
                    self.emit(CfgStmt::Init {
                        place: Place::from_local(id),
                    });
                }
                self.scopes.last_mut().unwrap().insert(name.clone(), id);
                self.scope_locals.last_mut().unwrap().push(id);
            }
            TypedStmt::Assign { target, op, value } => {
                match target {
                    TypedAssignTarget::Local(name) => {
                        if let Some(id) = self.lookup_local(name) {
                            let is_ref = matches!(self.locals[id.0].ty, Ty::Ref { .. });
                            if *op == AssignOp::Assign {
                                if is_ref {
                                    self.lower_ref_init(id, value);
                                } else {
                                    self.lower_expr(value, true);
                                    self.emit(CfgStmt::Mutate {
                                        place: Place::from_local(id),
                                        depth: AccessDepth::Deep,
                                        span: value.span,
                                    });
                                    self.emit(CfgStmt::Init {
                                        place: Place::from_local(id),
                                    });
                                }
                            } else {
                                self.lower_expr(value, true);
                                self.emit(CfgStmt::Read {
                                    place: Place::from_local(id),
                                    span: value.span,
                                });
                                self.emit(CfgStmt::Mutate {
                                    place: Place::from_local(id),
                                    depth: AccessDepth::Deep,
                                    span: value.span,
                                });
                            }
                        } else {
                            self.lower_expr(value, true);
                        }
                    }
                    TypedAssignTarget::Field { object, field, .. } => {
                        self.lower_expr(value, true);
                        if let Some(base) = self.expr_to_place(object) {
                            let is_ref_obj = matches!(object.ty, Ty::Ref { .. });
                            if is_ref_obj {
                                if let TypedExprKind::Local(n) = &object.kind {
                                    if let Some(id) = self.lookup_local(n) {
                                        self.emit(CfgStmt::UseRef { local: id });
                                    }
                                }
                            }
                            let place = if is_ref_obj {
                                base.deref().field(field.clone())
                            } else {
                                base.field(field.clone())
                            };
                            if *op != AssignOp::Assign {
                                self.emit(CfgStmt::Read {
                                    place: place.clone(),
                                    span: value.span,
                                });
                            }
                            self.emit(CfgStmt::Mutate {
                                place: place.clone(),
                                depth: AccessDepth::Deep,
                                span: object.span,
                            });
                            if *op == AssignOp::Assign {
                                self.emit(CfgStmt::Init { place });
                            }
                        } else {
                            self.lower_expr(object, false);
                        }
                    }
                    TypedAssignTarget::StaticField { .. } => {
                        self.lower_expr(value, true);
                    }
                    TypedAssignTarget::Index { object, index, .. } => {
                        self.lower_expr(index, false);
                        self.lower_expr(value, true);
                        if let Some(base) = self.expr_to_place(object) {
                            let is_ref_obj = matches!(object.ty, Ty::Ref { .. });
                            let place = if is_ref_obj { base.deref() } else { base };
                            self.emit(CfgStmt::Mutate {
                                place,
                                depth: AccessDepth::Deep,
                                span: object.span,
                            });
                        } else {
                            self.lower_expr(object, false);
                        }
                    }
                }
            }
            TypedStmt::Return(Some(e)) => {
                if matches!(e.ty, Ty::Ref { .. }) {
                    self.lower_return_ref(e);
                } else {
                    self.lower_expr(e, true);
                }
                self.emit_dead_from_depth(0, e.span);
                self.terminate(Terminator::Return(e.span));
            }
            TypedStmt::Return(None) => {
                self.emit_dead_from_depth(0, Span::new(0, 0));
                self.terminate(Terminator::Return(Span::new(0, 0)));
            }
            TypedStmt::Throw(e) => {
                self.lower_expr(e, true);
                if let Some(&catch_bb) = self.catch_stack.last() {
                    self.terminate(Terminator::Goto(catch_bb));
                } else {
                    self.emit_dead_from_depth(0, e.span);
                    self.terminate(Terminator::Throw(e.span));
                }
            }
            TypedStmt::Break => {
                if let Some(t) = self.loop_stack.last() {
                    let break_bb = t.break_bb;
                    let depth = t.scope_depth;
                    self.emit_dead_from_depth(depth, Span::new(0, 0));
                    self.terminate(Terminator::Goto(break_bb));
                }
            }
            TypedStmt::Continue => {
                if let Some(t) = self.loop_stack.last() {
                    let cont_bb = t.continue_bb;
                    let depth = t.scope_depth;
                    self.emit_dead_from_depth(depth, Span::new(0, 0));
                    let from_bb = self.current_bb;
                    self.back_edges.insert((from_bb, cont_bb));
                    self.terminate(Terminator::Goto(cont_bb));
                }
            }
            TypedStmt::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.lower_expr(cond, false);
                let then_bb = self.new_block();
                let else_bb = self.new_block();
                let join_bb = self.new_block();
                self.terminate(Terminator::Branch(vec![then_bb, else_bb]));

                self.switch_to(then_bb);
                self.lower_block(then_branch);
                let then_open = !self.terminated;
                if then_open {
                    self.terminate(Terminator::Goto(join_bb));
                }

                self.switch_to(else_bb);
                if let Some(eb) = else_branch {
                    self.lower_block(eb);
                }
                let else_open = !self.terminated;
                if else_open {
                    self.terminate(Terminator::Goto(join_bb));
                }

                if then_open || else_open {
                    self.switch_to(join_bb);
                } else {
                    self.terminated = true;
                }
            }
            TypedStmt::While { cond, body } => {
                let header_bb = self.new_block();
                let body_bb = self.new_block();
                let exit_bb = self.new_block();
                self.terminate(Terminator::Goto(header_bb));

                self.switch_to(header_bb);
                self.lower_expr(cond, false);
                self.terminate(Terminator::Branch(vec![body_bb, exit_bb]));

                let loop_depth = self.scope_locals.len();
                self.loop_stack.push(LoopTargets {
                    continue_bb: header_bb,
                    break_bb: exit_bb,
                    scope_depth: loop_depth,
                });
                self.switch_to(body_bb);
                self.lower_block(body);
                if !self.terminated {
                    let from_bb = self.current_bb;
                    self.back_edges.insert((from_bb, header_bb));
                    self.terminate(Terminator::Goto(header_bb));
                }
                self.loop_stack.pop();

                self.switch_to(exit_bb);
            }
            TypedStmt::For {
                init,
                cond,
                step,
                body,
            } => {
                self.push_scope();
                if let Some(i) = init {
                    self.lower_stmt(i);
                }
                let header_bb = self.new_block();
                let body_bb = self.new_block();
                let step_bb = self.new_block();
                let exit_bb = self.new_block();
                self.terminate(Terminator::Goto(header_bb));

                self.switch_to(header_bb);
                if let Some(c) = cond {
                    self.lower_expr(c, false);
                    self.terminate(Terminator::Branch(vec![body_bb, exit_bb]));
                } else {
                    self.terminate(Terminator::Goto(body_bb));
                }

                let loop_depth = self.scope_locals.len();
                self.loop_stack.push(LoopTargets {
                    continue_bb: step_bb,
                    break_bb: exit_bb,
                    scope_depth: loop_depth,
                });
                self.switch_to(body_bb);
                self.lower_block(body);
                if !self.terminated {
                    self.terminate(Terminator::Goto(step_bb));
                }
                self.loop_stack.pop();

                self.switch_to(step_bb);
                if let Some(s) = step {
                    self.lower_stmt(s);
                }
                if !self.terminated {
                    let from_bb = self.current_bb;
                    self.back_edges.insert((from_bb, header_bb));
                    self.terminate(Terminator::Goto(header_bb));
                }

                self.switch_to(exit_bb);
                self.pop_scope(true, Span::default());
            }
            TypedStmt::TryCatch {
                try_block,
                catch_ty,
                catch_var,
                catch_block,
                finally_block,
            } => {
                let try_bb = self.new_block();
                let catch_bb = self.new_block();
                let join_bb = self.new_block();
                self.terminate(Terminator::Goto(try_bb));

                self.catch_stack.push(catch_bb);
                self.switch_to(try_bb);
                self.lower_block(try_block);
                let try_open = !self.terminated;
                if try_open {
                    self.terminate(Terminator::Goto(join_bb));
                }
                self.catch_stack.pop();

                self.switch_to(catch_bb);
                self.push_scope();
                let err_id = self.alloc_local(LocalDecl {
                    name: catch_var.clone(),
                    ty: catch_ty.clone(),
                    is_param: false,
                    is_this: false,
                    is_ref_param: false,
                });
                self.emit(CfgStmt::Init {
                    place: Place::from_local(err_id),
                });
                self.scopes
                    .last_mut()
                    .unwrap()
                    .insert(catch_var.clone(), err_id);
                self.scope_locals.last_mut().unwrap().push(err_id);
                for s in &catch_block.stmts {
                    if self.terminated {
                        break;
                    }
                    self.lower_stmt(s);
                }
                self.pop_scope(true, Span::default());
                let catch_open = !self.terminated;
                if catch_open {
                    self.terminate(Terminator::Goto(join_bb));
                }

                if try_open || catch_open {
                    self.switch_to(join_bb);
                    if let Some(fb) = finally_block {
                        self.lower_block(fb);
                    }
                } else {
                    if let Some(fb) = finally_block {
                        self.switch_to(join_bb);
                        self.lower_block(fb);
                    }
                    self.terminated = true;
                }
            }
            TypedStmt::Block(b) => self.lower_block(b),
            TypedStmt::Expr(e) => self.lower_expr(e, false),
        }
    }

    fn lower_ref_init(&mut self, dest: LocalId, expr: &TypedExpr) {
        match &expr.kind {
            TypedExprKind::Borrow { mutable, expr: inner } => {
                let kind = if *mutable {
                    BorrowKind::Mut
                } else {
                    BorrowKind::Shared
                };
                if let Some(place) = self.expr_to_place(inner) {
                    self.emit(CfgStmt::Borrow {
                        dest: Some(dest),
                        kind,
                        borrowed: place,
                        span: expr.span,
                    });
                } else {
                    self.lower_expr(inner, false);
                    self.emit(CfgStmt::CopyRef {
                        dest,
                        src: None,
                        from_caller_this: false,
                    });
                }
            }
            TypedExprKind::Local(name) => {
                let src = self.lookup_local(name);
                if let Some(sid) = src {
                    self.emit(CfgStmt::UseRef { local: sid });
                    if matches!(self.locals[sid.0].ty, Ty::Ref { mutable: true, .. }) {
                        let bk = if matches!(self.locals[dest.0].ty, Ty::Ref { mutable: true, .. }) {
                            BorrowKind::Mut
                        } else {
                            BorrowKind::Shared
                        };
                        self.emit(CfgStmt::Borrow {
                            dest: Some(dest),
                            kind: bk,
                            borrowed: Place::from_local(sid).deref(),
                            span: expr.span,
                        });
                    } else {
                        self.emit(CfgStmt::CopyRef {
                            dest,
                            src: Some(sid),
                            from_caller_this: false,
                        });
                    }
                } else {
                    self.emit(CfgStmt::CopyRef {
                        dest,
                        src: None,
                        from_caller_this: false,
                    });
                }
            }
            TypedExprKind::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                self.lower_expr(cond, false);
                let then_bb = self.new_block();
                let else_bb = self.new_block();
                let join_bb = self.new_block();
                self.terminate(Terminator::Branch(vec![then_bb, else_bb]));
                self.switch_to(then_bb);
                self.lower_ref_init(dest, then_expr);
                if !self.terminated {
                    self.terminate(Terminator::Goto(join_bb));
                }
                self.switch_to(else_bb);
                self.lower_ref_init(dest, else_expr);
                if !self.terminated {
                    self.terminate(Terminator::Goto(join_bb));
                }
                self.switch_to(join_bb);
            }
            TypedExprKind::MethodCall {
                kind,
                receiver,
                args,
                throws_ty,
                ..
            } => {
                self.lower_method_call(*kind, receiver, args, throws_ty.is_some(), expr.span);
                let bk = if matches!(expr.ty, Ty::Ref { mutable: true, .. }) {
                    BorrowKind::Mut
                } else {
                    BorrowKind::Shared
                };
                if let Some(place) = self.expr_to_place(receiver) {
                    self.emit(CfgStmt::Borrow {
                        dest: Some(dest),
                        kind: bk,
                        borrowed: place,
                        span: expr.span,
                    });
                } else {
                    let from_this = matches!(receiver.kind, TypedExprKind::This { .. })
                        && matches!(self.method_kind, MethodKind::Borrow | MethodKind::MutBorrow);
                    self.emit(CfgStmt::CopyRef {
                        dest,
                        src: None,
                        from_caller_this: from_this,
                    });
                }
            }
            TypedExprKind::MakeDyn { expr: inner, .. } => {
                self.lower_ref_init(dest, inner);
            }
            TypedExprKind::BoxBorrow {
                mutable,
                expr: inner,
                ..
            } => {
                let kind = if *mutable {
                    BorrowKind::Mut
                } else {
                    BorrowKind::Shared
                };
                if let Some(place) = self.expr_to_place(inner) {
                    self.emit(CfgStmt::Borrow {
                        dest: Some(dest),
                        kind,
                        borrowed: place,
                        span: expr.span,
                    });
                } else {
                    self.lower_expr(inner, false);
                    let from_this = self.expr_rooted_in_caller_this(inner);
                    self.emit(CfgStmt::CopyRef {
                        dest,
                        src: None,
                        from_caller_this: from_this,
                    });
                }
            }
            _ => {
                self.lower_expr(expr, false);
                self.emit(CfgStmt::CopyRef {
                    dest,
                    src: None,
                    from_caller_this: false,
                });
            }
        }
        self.emit(CfgStmt::Init {
            place: Place::from_local(dest),
        });
    }

    fn lower_return_ref(&mut self, expr: &TypedExpr) {
        match &expr.kind {
            TypedExprKind::Local(name) => {
                let id = self.lookup_local(name);
                if let Some(lid) = id {
                    self.emit(CfgStmt::UseRef { local: lid });
                }
                self.emit(CfgStmt::ReturnRef {
                    src_local: id,
                    origin_place: id.map(Place::from_local),
                    from_caller_this: false,
                    span: expr.span,
                });
            }
            TypedExprKind::Borrow { expr: inner, .. } => {
                let place = self.expr_to_place(inner);
                let from_this = self.expr_rooted_in_caller_this(inner);
                if let Some(ref p) = place {
                    self.emit(CfgStmt::Read {
                        place: p.clone(),
                        span: expr.span,
                    });
                }
                self.emit(CfgStmt::ReturnRef {
                    src_local: None,
                    origin_place: place,
                    from_caller_this: from_this,
                    span: expr.span,
                });
            }
            TypedExprKind::MethodCall {
                kind,
                receiver,
                args,
                throws_ty,
                ..
            } => {
                self.lower_method_call(*kind, receiver, args, throws_ty.is_some(), expr.span);
                let place = self.expr_to_place(receiver);
                let from_this = self.expr_rooted_in_caller_this(receiver);
                let src_local = match &receiver.kind {
                    TypedExprKind::Local(n) => self.lookup_local(n),
                    _ => None,
                };
                self.emit(CfgStmt::ReturnRef {
                    src_local,
                    origin_place: place,
                    from_caller_this: from_this,
                    span: expr.span,
                });
            }
            TypedExprKind::MakeDyn { expr: inner, .. } => {
                self.lower_return_ref(inner);
            }
            TypedExprKind::BoxBorrow { expr: inner, .. } => {
                let place = self.expr_to_place(inner);
                let from_this = self.expr_rooted_in_caller_this(inner);
                if let Some(ref p) = place {
                    self.emit(CfgStmt::Read {
                        place: p.clone(),
                        span: expr.span,
                    });
                }
                self.emit(CfgStmt::ReturnRef {
                    src_local: None,
                    origin_place: place,
                    from_caller_this: from_this,
                    span: expr.span,
                });
            }
            _ => {
                self.lower_expr(expr, false);
                self.emit(CfgStmt::ReturnRef {
                    src_local: None,
                    origin_place: None,
                    from_caller_this: false,
                    span: expr.span,
                });
            }
        }
    }

    fn expr_rooted_in_caller_this(&self, expr: &TypedExpr) -> bool {
        if !matches!(self.method_kind, MethodKind::Borrow | MethodKind::MutBorrow) {
            return false;
        }
        match &expr.kind {
            TypedExprKind::This { .. } => true,
            TypedExprKind::FieldAccess { object, .. } => self.expr_rooted_in_caller_this(object),
            TypedExprKind::Borrow { expr: inner, .. } => self.expr_rooted_in_caller_this(inner),
            TypedExprKind::MethodCall { receiver, .. } => self.expr_rooted_in_caller_this(receiver),
            _ => false,
        }
    }

    fn expr_to_place(&self, expr: &TypedExpr) -> Option<Place> {
        match &expr.kind {
            TypedExprKind::Local(name) => self.lookup_local(name).map(Place::from_local),
            TypedExprKind::This { .. } => self.this_local.map(Place::from_local),
            TypedExprKind::FieldAccess { object, field, .. } => {
                let mut base = self.expr_to_place(object)?;
                if matches!(object.ty, Ty::Ref { .. }) {
                    base.projections.push(PlaceElem::Deref);
                }
                base.projections.push(PlaceElem::Field(field.clone()));
                Some(base)
            }
            TypedExprKind::Borrow { expr: inner, .. } => self.expr_to_place(inner),
            TypedExprKind::Index { object, .. } => self.expr_to_place(object),
            _ => None,
        }
    }

    fn emit_throw_edge_if_needed(&mut self, may_throw: bool) {
        if !may_throw {
            return;
        }
        if let Some(&catch_bb) = self.catch_stack.last() {
            let cont_bb = self.new_block();
            self.terminate(Terminator::Branch(vec![cont_bb, catch_bb]));
            self.switch_to(cont_bb);
        }
    }

    fn lower_method_call(
        &mut self,
        kind: MethodKind,
        receiver: &TypedExpr,
        args: &[TypedExpr],
        may_throw: bool,
        span: Span,
    ) {
        let mut call_borrows = Vec::new();
        if let Some(rplace) = self.expr_to_place(receiver) {
            let is_ref_recv = matches!(receiver.ty, Ty::Ref { .. });
            if is_ref_recv {
                if let TypedExprKind::Local(n) = &receiver.kind {
                    if let Some(lid) = self.lookup_local(n) {
                        self.emit(CfgStmt::UseRef { local: lid });
                    }
                }
            }
            let target_place = if is_ref_recv {
                rplace.clone().deref()
            } else {
                rplace.clone()
            };
            match kind {
                MethodKind::Borrow => {
                    self.emit(CfgStmt::Read {
                        place: target_place.clone(),
                        span: receiver.span,
                    });
                    call_borrows.push((target_place, BorrowKind::Shared, receiver.span));
                }
                MethodKind::MutBorrow => {
                    self.emit(CfgStmt::Mutate {
                        place: target_place.clone(),
                        depth: AccessDepth::Deep,
                        span: receiver.span,
                    });
                    call_borrows.push((target_place, BorrowKind::Mut, receiver.span));
                }
                MethodKind::Move => {
                    self.emit(CfgStmt::Move {
                        place: target_place.clone(),
                        ty: receiver.ty.clone(),
                        span: receiver.span,
                    });
                    if !receiver.ty.is_copy() {
                        call_borrows.push((target_place, BorrowKind::Mut, receiver.span));
                    }
                }
                MethodKind::Static => {}
            }
        } else {
            self.lower_expr(receiver, kind == MethodKind::Move);
        }
        self.lower_call_args(args, &mut call_borrows);
        if call_borrows.len() >= 2 {
            self.emit(CfgStmt::CallBorrows {
                borrows: call_borrows,
            });
        }
        let _ = span;
        self.emit_throw_edge_if_needed(may_throw);
    }

    fn lower_call_args(
        &mut self,
        args: &[TypedExpr],
        call_borrows: &mut Vec<(Place, BorrowKind, Span)>,
    ) {
        for arg in args {
            if let TypedExprKind::Borrow { mutable, expr } = &arg.kind {
                let bk = if *mutable {
                    BorrowKind::Mut
                } else {
                    BorrowKind::Shared
                };
                if let Some(place) = self.expr_to_place(expr) {
                    call_borrows.push((place, bk, arg.span));
                }
            } else if matches!(arg.ty, Ty::Ref { .. }) {
                if let TypedExprKind::Local(n) = &arg.kind {
                    if let Some(lid) = self.lookup_local(n) {
                        let bk = if matches!(arg.ty, Ty::Ref { mutable: true, .. }) {
                            BorrowKind::Mut
                        } else {
                            BorrowKind::Shared
                        };
                        call_borrows.push((Place::from_local(lid).deref(), bk, arg.span));
                    }
                }
            } else if !arg.ty.is_copy() {
                if let Some(place) = self.expr_to_place(arg) {
                    call_borrows.push((place, BorrowKind::Mut, arg.span));
                }
            }
            let consume = !matches!(arg.ty, Ty::Ref { .. });
            self.lower_expr(arg, consume);
        }
    }

    fn lower_expr(&mut self, expr: &TypedExpr, consume: bool) {
        match &expr.kind {
            TypedExprKind::Local(name) => {
                if let Some(id) = self.lookup_local(name) {
                    if matches!(self.locals[id.0].ty, Ty::Ref { .. }) {
                        self.emit(CfgStmt::UseRef { local: id });
                        self.emit(CfgStmt::Read {
                            place: Place::from_local(id),
                            span: expr.span,
                        });
                    } else if consume && !expr.ty.is_copy() {
                        self.emit(CfgStmt::Move {
                            place: Place::from_local(id),
                            ty: expr.ty.clone(),
                            span: expr.span,
                        });
                    } else {
                        self.emit(CfgStmt::Read {
                            place: Place::from_local(id),
                            span: expr.span,
                        });
                    }
                }
            }
            TypedExprKind::FieldAccess { object, field, .. } => {
                if let Some(mut place) = self.expr_to_place(object) {
                    if matches!(object.ty, Ty::Ref { .. }) {
                        if let TypedExprKind::Local(n) = &object.kind {
                            if let Some(lid) = self.lookup_local(n) {
                                self.emit(CfgStmt::UseRef { local: lid });
                            }
                        }
                        place.projections.push(PlaceElem::Deref);
                    }
                    place.projections.push(PlaceElem::Field(field.clone()));
                    if consume && !expr.ty.is_copy() {
                        self.emit(CfgStmt::Move {
                            place,
                            ty: expr.ty.clone(),
                            span: expr.span,
                        });
                    } else {
                        self.emit(CfgStmt::Read {
                            place,
                            span: expr.span,
                        });
                    }
                } else {
                    self.lower_expr(object, false);
                }
            }
            TypedExprKind::Borrow { mutable, expr: inner } => {
                let kind = if *mutable {
                    BorrowKind::Mut
                } else {
                    BorrowKind::Shared
                };
                if let Some(place) = self.expr_to_place(inner) {
                    if matches!(inner.ty, Ty::Ref { .. }) {
                        if let TypedExprKind::Local(n) = &inner.kind {
                            if let Some(lid) = self.lookup_local(n) {
                                self.emit(CfgStmt::UseRef { local: lid });
                            }
                        }
                    }
                    self.emit(CfgStmt::Borrow {
                        dest: None,
                        kind,
                        borrowed: place,
                        span: expr.span,
                    });
                } else {
                    self.lower_expr(inner, false);
                }
            }
            TypedExprKind::MethodCall {
                kind,
                receiver,
                args,
                throws_ty,
                ..
            } => {
                self.lower_method_call(*kind, receiver, args, throws_ty.is_some(), expr.span);
            }
            TypedExprKind::VecNew { .. }
            | TypedExprKind::MapNew { .. }
            | TypedExprKind::SetNew { .. } => {}
            TypedExprKind::VecMethod {
                method,
                receiver,
                args,
                ..
            } => {
                let kind = if method.is_mut() {
                    MethodKind::MutBorrow
                } else {
                    MethodKind::Borrow
                };
                self.lower_method_call(kind, receiver, args, false, expr.span);
            }
            TypedExprKind::MapMethod {
                method,
                receiver,
                args,
                ..
            } => {
                let kind = if method.is_mut() {
                    MethodKind::MutBorrow
                } else {
                    MethodKind::Borrow
                };
                self.lower_method_call(kind, receiver, args, false, expr.span);
            }
            TypedExprKind::SetMethod {
                method,
                receiver,
                args,
                ..
            } => {
                let kind = if method.is_mut() {
                    MethodKind::MutBorrow
                } else {
                    MethodKind::Borrow
                };
                self.lower_method_call(kind, receiver, args, false, expr.span);
            }
            TypedExprKind::IntMethod { receiver, args, .. }
            | TypedExprKind::FloatMethod { receiver, args, .. } => {
                self.lower_method_call(MethodKind::Borrow, receiver, args, false, expr.span);
            }
            TypedExprKind::StringMethod {
                method,
                receiver,
                args,
            } => {
                let kind = if method.is_mut() {
                    MethodKind::MutBorrow
                } else {
                    MethodKind::Borrow
                };
                self.lower_method_call(kind, receiver, args, false, expr.span);
            }
            TypedExprKind::DynMethodCall {
                kind,
                receiver,
                args,
                throws_ty,
                ..
            } => {
                self.lower_method_call(*kind, receiver, args, throws_ty.is_some(), expr.span);
            }
            TypedExprKind::StaticCall {
                args, throws_ty, ..
            } => {
                let mut call_borrows = Vec::new();
                self.lower_call_args(args, &mut call_borrows);
                if call_borrows.len() >= 2 {
                    self.emit(CfgStmt::CallBorrows {
                        borrows: call_borrows,
                    });
                }
                self.emit_throw_edge_if_needed(throws_ty.is_some());
            }
            TypedExprKind::ExternCall { args, .. } => {
                let mut call_borrows = Vec::new();
                self.lower_call_args(args, &mut call_borrows);
                if call_borrows.len() >= 2 {
                    self.emit(CfgStmt::CallBorrows {
                        borrows: call_borrows,
                    });
                }
            }
            TypedExprKind::New { args, .. } | TypedExprKind::EnumTuple { args, .. } => {
                let mut call_borrows = Vec::new();
                self.lower_call_args(args, &mut call_borrows);
                if call_borrows.len() >= 2 {
                    self.emit(CfgStmt::CallBorrows {
                        borrows: call_borrows,
                    });
                }
            }
            TypedExprKind::MakeDyn { expr: inner, .. } => self.lower_expr(inner, false),
            TypedExprKind::BoxNew { value, .. } => self.lower_expr(value, true),
            TypedExprKind::BoxUnbox { expr: inner, .. } => self.lower_expr(inner, true),
            TypedExprKind::BoxBorrow {
                mutable,
                expr: inner,
                ..
            } => {
                let kind = if *mutable {
                    BorrowKind::Mut
                } else {
                    BorrowKind::Shared
                };
                if let Some(place) = self.expr_to_place(inner) {
                    self.emit(CfgStmt::Borrow {
                        dest: None,
                        kind,
                        borrowed: place,
                        span: expr.span,
                    });
                } else {
                    self.lower_expr(inner, false);
                }
            }
            TypedExprKind::SafeFieldAccess { object, .. } => self.lower_expr(object, false),
            TypedExprKind::SysCall { args, .. } => {
                for a in args {
                    self.lower_expr(a, false);
                }
            }
            TypedExprKind::Switch {
                scrutinee,
                scrutinee_is_ptr,
                arms,
                ..
            } => {
                self.lower_expr(scrutinee, !*scrutinee_is_ptr);
                let mut arm_bbs = Vec::with_capacity(arms.len());
                for _ in arms {
                    arm_bbs.push(self.new_block());
                }
                let join_bb = self.new_block();
                self.terminate(Terminator::Branch(arm_bbs.clone()));
                let mut any_open = false;
                for (arm, bb) in arms.iter().zip(arm_bbs.into_iter()) {
                    self.switch_to(bb);
                    self.push_scope();
                    if let TypedPattern::Tuple { bindings, .. } = &arm.pattern {
                        for (bname, bty) in bindings {
                            let bid = self.alloc_local(LocalDecl {
                                name: bname.clone(),
                                ty: bty.clone(),
                                is_param: false,
                                is_this: false,
                                is_ref_param: matches!(bty, Ty::Ref { .. }),
                            });
                            self.emit(CfgStmt::Init {
                                place: Place::from_local(bid),
                            });
                            self.scopes
                                .last_mut()
                                .unwrap()
                                .insert(bname.clone(), bid);
                            self.scope_locals.last_mut().unwrap().push(bid);
                        }
                    }
                    match &arm.body {
                        TypedSwitchBody::Expr(e) => self.lower_expr(e, true),
                        TypedSwitchBody::Block(b) => self.lower_block(b),
                    }
                    self.pop_scope(true, expr.span);
                    if !self.terminated {
                        any_open = true;
                        self.terminate(Terminator::Goto(join_bb));
                    }
                }
                if any_open {
                    self.switch_to(join_bb);
                } else {
                    self.terminated = true;
                }
            }
            TypedExprKind::Index { object, index } => {
                self.lower_expr(object, false);
                self.lower_expr(index, false);
                if consume && !expr.ty.is_copy() {
                    self.emit(CfgStmt::IllegalAccess {
                        msg: format!(
                            "cannot move out of index of '{}' (type '{}' is not Copy)",
                            object.ty, expr.ty
                        ),
                        note: "borrow the element or use '.remove(i)' / '.pop()' to take ownership".to_string(),
                        span: expr.span,
                    });
                }
            }
            TypedExprKind::ArrayLit { elems, .. } => {
                for e in elems {
                    self.lower_expr(e, true);
                }
            }
            TypedExprKind::Await { future, .. } => {
                self.lower_expr(future, true);
            }
            TypedExprKind::Lambda { captures, .. } => {
                for (cname, cty) in captures {
                    if let Some(id) = self.lookup_local(cname) {
                        if matches!(cty, Ty::Ref { .. }) {
                            self.emit(CfgStmt::IllegalAccess {
                                msg: format!(
                                    "closure cannot capture borrowed reference '{}' of type '{}'",
                                    cname, cty
                                ),
                                note: "closures may outlive the current stack frame; pass or capture an owned value instead".to_string(),
                                span: expr.span,
                            });
                        } else if !cty.is_copy() {
                            self.emit(CfgStmt::Move {
                                place: Place::from_local(id),
                                ty: cty.clone(),
                                span: expr.span,
                            });
                        } else {
                            self.emit(CfgStmt::Read {
                                place: Place::from_local(id),
                                span: expr.span,
                            });
                        }
                    }
                }
            }
            TypedExprKind::FnCall { callee, args } => {
                self.lower_expr(callee, false);
                let mut call_borrows = Vec::new();
                self.lower_call_args(args, &mut call_borrows);
                if call_borrows.len() >= 2 {
                    self.emit(CfgStmt::CallBorrows {
                        borrows: call_borrows,
                    });
                }
            }
            TypedExprKind::Unary { expr: inner, .. }
            | TypedExprKind::Cast { expr: inner, .. } => self.lower_expr(inner, false),
            TypedExprKind::WrapNullable(inner) => self.lower_expr(inner, consume),
            TypedExprKind::Binary { left, right, .. }
            | TypedExprKind::StringConcat { left, right } => {
                self.lower_expr(left, false);
                self.lower_expr(right, false);
            }
            TypedExprKind::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                self.lower_expr(cond, false);
                let then_bb = self.new_block();
                let else_bb = self.new_block();
                let join_bb = self.new_block();
                self.terminate(Terminator::Branch(vec![then_bb, else_bb]));
                self.switch_to(then_bb);
                self.lower_expr(then_expr, consume);
                let t_open = !self.terminated;
                if t_open {
                    self.terminate(Terminator::Goto(join_bb));
                }
                self.switch_to(else_bb);
                self.lower_expr(else_expr, consume);
                let e_open = !self.terminated;
                if e_open {
                    self.terminate(Terminator::Goto(join_bb));
                }
                if t_open || e_open {
                    self.switch_to(join_bb);
                } else {
                    self.terminated = true;
                }
            }
            TypedExprKind::Elvis { left, right } => {
                let consume_left = consume && !matches!(left.ty, Ty::Ref { .. }) && !left.ty.is_copy();
                self.lower_expr(left, consume_left);
                let right_bb = self.new_block();
                let join_bb = self.new_block();
                self.terminate(Terminator::Branch(vec![right_bb, join_bb]));
                self.switch_to(right_bb);
                self.lower_expr(right, consume);
                if !self.terminated {
                    self.terminate(Terminator::Goto(join_bb));
                }
                self.switch_to(join_bb);
            }
            TypedExprKind::IntLit(_)
            | TypedExprKind::FloatLit(_)
            | TypedExprKind::BoolLit(_)
            | TypedExprKind::StringLit(_)
            | TypedExprKind::Null
            | TypedExprKind::This { .. }
            | TypedExprKind::StaticField { .. }
            | TypedExprKind::EnumUnit { .. } => {}
        }
    }
}
