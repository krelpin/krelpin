use crate::emit::{block_terminates, CEmitter, CatchCtx, DropEntry};
use crate::emit_expr::escape_c_str;
use crate::types::{c_mangle_inner, c_result_type, c_type};
use krelpin_ast::AssignOp;
use krelpin_mir::{MirBlock, MirStmt};
use krelpin_sema::{
    Ty, TypedAssignTarget, TypedExpr, TypedExprKind, TypedPattern, TypedStmt, TypedSwitchArm,
    TypedSwitchBody, TypedSwitchKind,
};
use std::fmt::Write;

impl<'a> CEmitter<'a> {
    pub(crate) fn register_droppable(
        &mut self,
        var_name: &str,
        ty: &Ty,
        fields_only: bool,
        level: usize,
    ) {
        if !self.drop_info.needs_drop(ty) {
            return;
        }
        if fields_only {
            if let Ty::Class(cls) = ty {
                let any_field_drops = self
                    .prog
                    .classes
                    .iter()
                    .find(|c| &c.name == cls)
                    .map(|c| {
                        c.fields
                            .iter()
                            .any(|(_, ft)| self.drop_info.needs_drop(ft))
                    })
                    .unwrap_or(false);
                if !any_field_drops {
                    return;
                }
            }
        }
        let flag_name = self.next_tmp("live");
        self.indent(level);
        writeln!(self.out, "bool {} = true;", flag_name).unwrap();
        if let Some(scope) = self.drop_scopes.last_mut() {
            scope.push(DropEntry {
                var_name: var_name.to_string(),
                ty: ty.clone(),
                flag_name,
                fields_only,
            });
        }
    }

    pub(crate) fn mark_local_moved(&mut self, var_name: &str, level: usize) {
        let flag = self.drop_scopes.iter().rev().find_map(|scope| {
            scope
                .iter()
                .rev()
                .find(|e| e.var_name == var_name)
                .map(|e| e.flag_name.clone())
        });
        if let Some(flag_name) = flag {
            self.indent(level);
            writeln!(self.out, "{} = false;", flag_name).unwrap();
        }
    }

    pub(crate) fn find_local_drop(&self, var_name: &str) -> Option<DropEntry> {
        self.drop_scopes.iter().rev().find_map(|scope| {
            scope
                .iter()
                .rev()
                .find(|e| e.var_name == var_name)
                .cloned()
        })
    }

    pub(crate) fn emit_drop_entry(&mut self, entry: &DropEntry, level: usize) {
        if entry.fields_only {
            if let Ty::Class(cls) = &entry.ty {
                let field_drops: Vec<String> = self
                    .prog
                    .classes
                    .iter()
                    .find(|c| &c.name == cls)
                    .map(|c| {
                        c.fields
                            .iter()
                            .filter_map(|(fname, fty)| {
                                self.drop_info
                                    .drop_call(fty, &format!("&{}.{}", entry.var_name, fname))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !field_drops.is_empty() {
                    self.indent(level);
                    writeln!(self.out, "if ({}) {{", entry.flag_name).unwrap();
                    self.indent(level + 1);
                    writeln!(self.out, "{} = false;", entry.flag_name).unwrap();
                    for dc in field_drops {
                        self.indent(level + 1);
                        writeln!(self.out, "{};", dc).unwrap();
                    }
                    self.indent(level);
                    writeln!(self.out, "}}").unwrap();
                }
                return;
            }
        }
        if let Some(dc) = self
            .drop_info
            .drop_call(&entry.ty, &format!("&{}", entry.var_name))
        {
            self.indent(level);
            writeln!(
                self.out,
                "if ({0}) {{ {0} = false; {1}; }}",
                entry.flag_name, dc
            )
            .unwrap();
        }
    }

    pub(crate) fn emit_drops_from(&mut self, start_depth: usize, level: usize) {
        if start_depth >= self.drop_scopes.len() {
            return;
        }
        let entries: Vec<DropEntry> = self.drop_scopes[start_depth..]
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev().cloned())
            .collect();
        for entry in entries {
            self.emit_drop_entry(&entry, level);
        }
    }

    pub(crate) fn emit_top_scope_drops(&mut self, level: usize) {
        if let Some(last_idx) = self.drop_scopes.len().checked_sub(1) {
            self.emit_drops_from(last_idx, level);
        }
    }

    pub(crate) fn emit_block_stmts(&mut self, block: &MirBlock, level: usize) {
        self.drop_scopes.push(Vec::new());
        for stmt in &block.stmts {
            self.emit_stmt(stmt, level);
        }
        if !block_terminates(block) {
            self.emit_top_scope_drops(level);
        }
        self.drop_scopes.pop();
    }

    pub(crate) fn emit_active_unwind_drops(&mut self, level: usize) {
        let start = self.try_drop_depths.last().copied().unwrap_or(0);
        self.emit_drops_from(start, level);
    }

    fn emit_stmt(&mut self, stmt: &MirStmt, level: usize) {
        match stmt {
            MirStmt::VarDecl { name, ty, init } => {
                if let TypedExprKind::Switch {
                    kind,
                    scrutinee,
                    scrutinee_is_ptr,
                    arms,
                } = &init.kind
                {
                    self.indent(level);
                    writeln!(self.out, "{} {};", c_type(ty), name).unwrap();
                    self.drop_scopes.push(Vec::new());
                    self.emit_switch_stmt(
                        kind,
                        scrutinee,
                        *scrutinee_is_ptr,
                        arms,
                        Some(name),
                        level,
                    );
                    self.emit_top_scope_drops(level);
                    self.drop_scopes.pop();
                    self.register_droppable(name, ty, false, level);
                    return;
                }
                let is_ref_decl = matches!(ty, Ty::Ref { .. });
                if !is_ref_decl {
                    self.drop_scopes.push(Vec::new());
                }
                let val_c = self.emit_expr(init, true, level);
                self.indent(level);
                writeln!(self.out, "{} {} = {};", c_type(ty), name, val_c).unwrap();
                if !is_ref_decl {
                    self.emit_top_scope_drops(level);
                    self.drop_scopes.pop();
                }
                self.register_droppable(name, ty, false, level);
            }
            MirStmt::Assign { target, op, value } => {
                self.drop_scopes.push(Vec::new());
                let is_plain_assign = *op == AssignOp::Assign;
                let val_needs_drop = is_plain_assign && self.drop_info.needs_drop(&value.ty);

                let val_c = if let TypedExprKind::Switch {
                    kind,
                    scrutinee,
                    scrutinee_is_ptr,
                    arms,
                } = &value.kind
                {
                    let tmp = self.next_tmp("asw");
                    self.indent(level);
                    writeln!(self.out, "{} {};", c_type(&value.ty), tmp).unwrap();
                    self.emit_switch_stmt(
                        kind,
                        scrutinee,
                        *scrutinee_is_ptr,
                        arms,
                        Some(&tmp),
                        level,
                    );
                    tmp
                } else {
                    let raw = self.emit_expr(value, is_plain_assign, level);
                    if val_needs_drop {
                        let tmp = self.next_tmp("aval");
                        self.indent(level);
                        writeln!(self.out, "{} {} = {};", c_type(&value.ty), tmp, raw).unwrap();
                        tmp
                    } else {
                        raw
                    }
                };

                if *op == AssignOp::AddAssign && value.ty.deref_ty() == &Ty::String {
                    let target_c = self.emit_assign_target_expr(target, level);
                    let rhs_str = if matches!(value.ty, Ty::Ref { .. }) {
                        format!("(*({}))", val_c)
                    } else {
                        val_c
                    };
                    self.indent(level);
                    writeln!(self.out, "krp_str_push(&({}), {});", target_c, rhs_str).unwrap();
                    self.emit_top_scope_drops(level);
                    self.drop_scopes.pop();
                    return;
                }
                if *op == AssignOp::DivAssign && value.ty.is_integer() {
                    let target_c = self.emit_assign_target_expr(target, level);
                    self.indent(level);
                    if value.ty == Ty::Long {
                        writeln!(self.out, "{0} = krp_div_i64({0}, {1});", target_c, val_c).unwrap();
                    } else {
                        writeln!(self.out, "{0} = krp_div_i32({0}, {1});", target_c, val_c).unwrap();
                    }
                    self.emit_top_scope_drops(level);
                    self.drop_scopes.pop();
                    return;
                }
                if *op == AssignOp::ModAssign && value.ty.is_integer() {
                    let target_c = self.emit_assign_target_expr(target, level);
                    self.indent(level);
                    if value.ty == Ty::Long {
                        writeln!(self.out, "{0} = krp_mod_i64({0}, {1});", target_c, val_c).unwrap();
                    } else {
                        writeln!(self.out, "{0} = krp_mod_i32({0}, {1});", target_c, val_c).unwrap();
                    }
                    self.emit_top_scope_drops(level);
                    self.drop_scopes.pop();
                    return;
                }
                if *op == AssignOp::ModAssign && value.ty.is_float() {
                    let target_c = self.emit_assign_target_expr(target, level);
                    self.indent(level);
                    writeln!(self.out, "{0} = krp_f64_fmod({0}, {1});", target_c, val_c).unwrap();
                    self.emit_top_scope_drops(level);
                    self.drop_scopes.pop();
                    return;
                }

                if is_plain_assign {
                    match target {
                        TypedAssignTarget::Local(n) => {
                            if let Some(entry) = self.find_local_drop(n) {
                                if let Some(dc) =
                                    self.drop_info.drop_call(&entry.ty, &format!("&{}", n))
                                {
                                    self.indent(level);
                                    writeln!(self.out, "if ({}) {{ {}; }}", entry.flag_name, dc)
                                        .unwrap();
                                }
                                self.indent(level);
                                writeln!(self.out, "{} = {};", n, val_c).unwrap();
                                self.indent(level);
                                writeln!(self.out, "{} = true;", entry.flag_name).unwrap();
                            } else {
                                self.indent(level);
                                writeln!(self.out, "{} = {};", n, val_c).unwrap();
                            }
                        }
                        TypedAssignTarget::Field {
                            object,
                            field,
                            is_ptr,
                        } => {
                            let obj_c = self.emit_expr(object, false, level);
                            let sep = if *is_ptr { "->" } else { "." };
                            let target_c = format!("{}{}{}", obj_c, sep, field);
                            if val_needs_drop {
                                if let Some(dc) = self
                                    .drop_info
                                    .drop_call(&value.ty, &format!("&({})", target_c))
                                {
                                    self.indent(level);
                                    writeln!(self.out, "{};", dc).unwrap();
                                }
                            }
                            self.indent(level);
                            writeln!(self.out, "{} = {};", target_c, val_c).unwrap();
                        }
                        TypedAssignTarget::StaticField {
                            class_name,
                            field_name,
                        } => {
                            let target_c = format!("Krp_static_{}_{}", class_name, field_name);
                            if val_needs_drop {
                                if let Some(dc) = self
                                    .drop_info
                                    .drop_call(&value.ty, &format!("&{}", target_c))
                                {
                                    self.indent(level);
                                    writeln!(self.out, "{};", dc).unwrap();
                                }
                            }
                            self.indent(level);
                            writeln!(self.out, "{} = {};", target_c, val_c).unwrap();
                        }
                        TypedAssignTarget::Index {
                            object,
                            index,
                            inner_ty,
                        } => {
                            let obj_raw = self.emit_expr(object, false, level);
                            let obj_ptr = if matches!(object.ty, Ty::Ref { .. }) {
                                obj_raw
                            } else {
                                format!("(&({}))", obj_raw)
                            };
                            let idx_c = self.emit_expr(index, false, level);
                            let slot = self.next_tmp("slot");
                            self.indent(level);
                            writeln!(
                                self.out,
                                "{}* {} = krp_vec_{}_index_ptr({}, {});",
                                c_type(inner_ty),
                                slot,
                                c_mangle_inner(inner_ty),
                                obj_ptr,
                                idx_c
                            )
                            .unwrap();
                            if let Some(dc) = self.drop_info.drop_call(inner_ty, &slot) {
                                self.indent(level);
                                writeln!(self.out, "{};", dc).unwrap();
                            }
                            self.indent(level);
                            writeln!(self.out, "*{} = {};", slot, val_c).unwrap();
                        }
                    }
                } else {
                    let target_c = self.emit_assign_target_expr(target, level);
                    let op_c = match op {
                        AssignOp::Assign => "=",
                        AssignOp::AddAssign => "+=",
                        AssignOp::SubAssign => "-=",
                        AssignOp::MulAssign => "*=",
                        AssignOp::DivAssign => "/=",
                        AssignOp::ModAssign => "%=",
                        AssignOp::BitAndAssign => "&=",
                        AssignOp::BitOrAssign => "|=",
                        AssignOp::BitXorAssign => "^=",
                        AssignOp::ShlAssign => "<<=",
                        AssignOp::ShrAssign => ">>=",
                    };
                    self.indent(level);
                    writeln!(self.out, "{} {} {};", target_c, op_c, val_c).unwrap();
                }

                self.emit_top_scope_drops(level);
                self.drop_scopes.pop();
            }
            MirStmt::Return(None) => {
                let fin_blocks = self.finally_stack.clone();
                for fb in fin_blocks.iter().rev() {
                    self.emit_block_stmts(fb, level);
                }
                self.emit_drops_from(0, level);
                self.indent(level);
                if let Some(err_ty) = &self.current_throws_ty {
                    let res_c = c_result_type(&self.current_ret_ty, err_ty);
                    writeln!(self.out, "return (({}){{ .is_ok = true }});", res_c).unwrap();
                } else {
                    writeln!(self.out, "return;").unwrap();
                }
            }
            MirStmt::Return(Some(expr)) => {
                self.drop_scopes.push(Vec::new());
                let val_c = if let TypedExprKind::Switch {
                    kind,
                    scrutinee,
                    scrutinee_is_ptr,
                    arms,
                } = &expr.kind
                {
                    let tmp = self.next_tmp("ret");
                    self.indent(level);
                    writeln!(self.out, "{} {};", c_type(&expr.ty), tmp).unwrap();
                    self.emit_switch_stmt(
                        kind,
                        scrutinee,
                        *scrutinee_is_ptr,
                        arms,
                        Some(&tmp),
                        level,
                    );
                    tmp
                } else {
                    self.emit_expr(expr, true, level)
                };
                let saved = self.next_tmp("rval");
                self.indent(level);
                writeln!(self.out, "{} {} = {};", c_type(&expr.ty), saved, val_c).unwrap();
                self.emit_top_scope_drops(level);
                self.drop_scopes.pop();

                let fin_blocks = self.finally_stack.clone();
                for fb in fin_blocks.iter().rev() {
                    self.emit_block_stmts(fb, level);
                }
                self.emit_drops_from(0, level);

                self.indent(level);
                if let Some(err_ty) = &self.current_throws_ty {
                    let res_c = c_result_type(&self.current_ret_ty, err_ty);
                    writeln!(
                        self.out,
                        "return (({}){{ .is_ok = true, .data.ok = {} }});",
                        res_c, saved
                    )
                    .unwrap();
                } else {
                    writeln!(self.out, "return {};", saved).unwrap();
                }
            }
            MirStmt::Throw(expr) => {
                self.drop_scopes.push(Vec::new());
                let err_c = self.emit_expr(expr, true, level);
                let err_saved = self.next_tmp("thrw");
                self.indent(level);
                writeln!(self.out, "{} {} = {};", c_type(&expr.ty), err_saved, err_c).unwrap();
                self.emit_top_scope_drops(level);
                self.drop_scopes.pop();

                self.emit_active_unwind_drops(level);
                self.emit_throw_transfer(&err_saved, level);
            }
            MirStmt::TryCatch {
                try_block,
                catch_ty,
                catch_var,
                catch_block,
                finally_block,
            } => {
                let label = self.next_tmp("catch");
                let err_slot = self.next_tmp("err");
                let caught_flag = self.next_tmp("caught");

                self.indent(level);
                writeln!(self.out, "{{").unwrap();
                self.indent(level + 1);
                writeln!(self.out, "bool {} = false;", caught_flag).unwrap();
                self.indent(level + 1);
                writeln!(self.out, "{} {};", c_type(catch_ty), err_slot).unwrap();

                if let Some(fb) = finally_block {
                    self.finally_stack.push(fb.clone());
                }
                self.catch_stack.push(CatchCtx {
                    label: label.clone(),
                    err_var: err_slot.clone(),
                    caught_flag: caught_flag.clone(),
                });
                self.try_drop_depths.push(self.drop_scopes.len());
                self.emit_block_stmts(try_block, level + 1);
                self.try_drop_depths.pop();
                self.catch_stack.pop();

                self.indent(level + 1);
                writeln!(self.out, "{}:;", label).unwrap();
                self.indent(level + 1);
                writeln!(self.out, "if ({}) {{", caught_flag).unwrap();
                self.drop_scopes.push(Vec::new());
                self.indent(level + 2);
                writeln!(self.out, "{} {} = {};", c_type(catch_ty), catch_var, err_slot).unwrap();
                self.register_droppable(catch_var, catch_ty, false, level + 2);
                self.emit_block_stmts(catch_block, level + 2);
                if !block_terminates(catch_block) {
                    self.emit_top_scope_drops(level + 2);
                }
                self.drop_scopes.pop();
                self.indent(level + 1);
                writeln!(self.out, "}}").unwrap();
                if let Some(fb) = finally_block {
                    self.finally_stack.pop();
                    self.emit_block_stmts(fb, level + 1);
                }
                self.indent(level);
                writeln!(self.out, "}}").unwrap();
            }
            MirStmt::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.drop_scopes.push(Vec::new());
                let cond_c = self.emit_expr(cond, false, level);
                let cond_tmp = self.next_tmp("cond");
                self.indent(level);
                writeln!(self.out, "bool {} = {};", cond_tmp, cond_c).unwrap();
                self.emit_top_scope_drops(level);
                self.drop_scopes.pop();

                self.indent(level);
                writeln!(self.out, "if ({}) {{", cond_tmp).unwrap();
                self.emit_block_stmts(then_branch, level + 1);
                if let Some(eb) = else_branch {
                    self.indent(level);
                    writeln!(self.out, "}} else {{").unwrap();
                    self.emit_block_stmts(eb, level + 1);
                }
                self.indent(level);
                writeln!(self.out, "}}").unwrap();
            }
            MirStmt::While { cond, body } => {
                self.indent(level);
                writeln!(self.out, "while (true) {{").unwrap();
                if !matches!(cond.kind, TypedExprKind::BoolLit(true)) {
                    self.drop_scopes.push(Vec::new());
                    let cond_c = self.emit_expr(cond, false, level + 1);
                    let cond_tmp = self.next_tmp("wcond");
                    self.indent(level + 1);
                    writeln!(self.out, "bool {} = {};", cond_tmp, cond_c).unwrap();
                    self.emit_top_scope_drops(level + 1);
                    self.drop_scopes.pop();
                    self.indent(level + 1);
                    writeln!(self.out, "if (!({})) break;", cond_tmp).unwrap();
                }

                self.loop_drop_depths.push(self.drop_scopes.len());
                self.emit_block_stmts(body, level + 1);
                self.loop_drop_depths.pop();

                self.indent(level);
                writeln!(self.out, "}}").unwrap();
            }
            MirStmt::For {
                init,
                cond,
                step,
                body,
            } => {
                let first_flag = self.next_tmp("ff");
                self.indent(level);
                writeln!(self.out, "{{").unwrap();
                self.drop_scopes.push(Vec::new());
                if let Some(i) = init {
                    self.emit_stmt(i, level + 1);
                }
                self.indent(level + 1);
                writeln!(self.out, "bool {} = true;", first_flag).unwrap();
                self.indent(level + 1);
                writeln!(self.out, "while (true) {{").unwrap();
                if let Some(s) = step {
                    self.indent(level + 2);
                    writeln!(self.out, "if (!{}) {{", first_flag).unwrap();
                    self.emit_stmt(s, level + 3);
                    self.indent(level + 2);
                    writeln!(self.out, "}}").unwrap();
                }
                self.indent(level + 2);
                writeln!(self.out, "{} = false;", first_flag).unwrap();
                if let Some(c) = cond {
                    self.drop_scopes.push(Vec::new());
                    let cond_c = self.emit_expr(c, false, level + 2);
                    let cond_tmp = self.next_tmp("fcond");
                    self.indent(level + 2);
                    writeln!(self.out, "bool {} = {};", cond_tmp, cond_c).unwrap();
                    self.emit_top_scope_drops(level + 2);
                    self.drop_scopes.pop();
                    self.indent(level + 2);
                    writeln!(self.out, "if (!({})) break;", cond_tmp).unwrap();
                }
                self.loop_drop_depths.push(self.drop_scopes.len());
                self.emit_block_stmts(body, level + 2);
                self.loop_drop_depths.pop();
                self.indent(level + 1);
                writeln!(self.out, "}}").unwrap();
                self.emit_top_scope_drops(level + 1);
                self.drop_scopes.pop();
                self.indent(level);
                writeln!(self.out, "}}").unwrap();
            }
            MirStmt::Break => {
                if let Some(&depth) = self.loop_drop_depths.last() {
                    self.emit_drops_from(depth, level);
                }
                self.indent(level);
                writeln!(self.out, "break;").unwrap();
            }
            MirStmt::Continue => {
                if let Some(&depth) = self.loop_drop_depths.last() {
                    self.emit_drops_from(depth, level);
                }
                self.indent(level);
                writeln!(self.out, "continue;").unwrap();
            }
            MirStmt::Block(b) => {
                self.indent(level);
                writeln!(self.out, "{{").unwrap();
                self.emit_block_stmts(b, level + 1);
                self.indent(level);
                writeln!(self.out, "}}").unwrap();
            }
            MirStmt::Expr(expr) => {
                if let TypedExprKind::Switch {
                    kind,
                    scrutinee,
                    scrutinee_is_ptr,
                    arms,
                } = &expr.kind
                {
                    self.drop_scopes.push(Vec::new());
                    self.emit_switch_stmt(kind, scrutinee, *scrutinee_is_ptr, arms, None, level);
                    self.emit_top_scope_drops(level);
                    self.drop_scopes.pop();
                    return;
                }
                self.drop_scopes.push(Vec::new());
                let expr_c = self.emit_expr(expr, true, level);
                if self.drop_info.needs_drop(&expr.ty) {
                    let disc = self.next_tmp("disc");
                    self.indent(level);
                    writeln!(self.out, "{} {} = {};", c_type(&expr.ty), disc, expr_c).unwrap();
                    if let Some(dc) = self.drop_info.drop_call(&expr.ty, &format!("&{}", disc)) {
                        self.indent(level);
                        writeln!(self.out, "{};", dc).unwrap();
                    }
                } else {
                    self.indent(level);
                    writeln!(self.out, "{};", expr_c).unwrap();
                }
                self.emit_top_scope_drops(level);
                self.drop_scopes.pop();
            }
            MirStmt::Drop { .. } => {}
        }
    }

    fn emit_assign_target_expr(&mut self, target: &TypedAssignTarget, level: usize) -> String {
        match target {
            TypedAssignTarget::Local(n) => n.clone(),
            TypedAssignTarget::Field {
                object,
                field,
                is_ptr,
            } => {
                let obj_c = self.emit_expr(object, false, level);
                let sep = if *is_ptr { "->" } else { "." };
                format!("{}{}{}", obj_c, sep, field)
            }
            TypedAssignTarget::StaticField {
                class_name,
                field_name,
            } => format!("Krp_static_{}_{}", class_name, field_name),
            TypedAssignTarget::Index {
                object,
                index,
                inner_ty,
            } => {
                let obj_raw = self.emit_expr(object, false, level);
                let obj_ptr = if matches!(object.ty, Ty::Ref { .. }) {
                    obj_raw
                } else {
                    format!("(&({}))", obj_raw)
                };
                let idx_c = self.emit_expr(index, false, level);
                format!(
                    "(*krp_vec_{}_index_ptr({}, {}))",
                    c_mangle_inner(inner_ty),
                    obj_ptr,
                    idx_c
                )
            }
        }
    }

    pub(crate) fn emit_switch_stmt(
        &mut self,
        kind: &TypedSwitchKind,
        scrutinee: &TypedExpr,
        scrutinee_is_ptr: bool,
        arms: &[TypedSwitchArm],
        dest_var: Option<&str>,
        level: usize,
    ) {
        let consume_scrut = !scrutinee_is_ptr;
        let scrut_raw = self.emit_expr(scrutinee, consume_scrut, level);
        let scrut_c = if scrutinee_is_ptr {
            format!("(*({}))", scrut_raw)
        } else {
            scrut_raw
        };
        let tmp_scrut = self.next_tmp("switch");
        match kind {
            TypedSwitchKind::Enum(enum_name) => {
                self.indent(level);
                writeln!(self.out, "Krp_{} {} = {};", enum_name, tmp_scrut, scrut_c).unwrap();
                self.indent(level);
                writeln!(self.out, "switch ({}.tag) {{", tmp_scrut).unwrap();
                for arm in arms {
                    self.drop_scopes.push(Vec::new());
                    match &arm.pattern {
                        TypedPattern::Wildcard => {
                            self.indent(level + 1);
                            writeln!(self.out, "default: {{").unwrap();
                            if !scrutinee_is_ptr {
                                self.register_droppable(
                                    &tmp_scrut,
                                    &Ty::Enum(enum_name.clone()),
                                    false,
                                    level + 2,
                                );
                            }
                        }
                        TypedPattern::Unit { variant } => {
                            self.indent(level + 1);
                            writeln!(self.out, "case Krp_{}_Tag_{}: {{", enum_name, variant)
                                .unwrap();
                        }
                        TypedPattern::Tuple { variant, bindings } => {
                            self.indent(level + 1);
                            writeln!(self.out, "case Krp_{}_Tag_{}: {{", enum_name, variant)
                                .unwrap();
                            for (i, (bname, bty)) in bindings.iter().enumerate() {
                                let cname = if bname == "_" {
                                    self.next_tmp("wild")
                                } else {
                                    bname.clone()
                                };
                                let field_expr = format!("{}.data.{}._{}", tmp_scrut, variant, i);
                                let rhs = if scrutinee_is_ptr {
                                    self.drop_info.clone_expr(bty, &field_expr)
                                } else {
                                    field_expr
                                };
                                self.indent(level + 2);
                                writeln!(self.out, "{} {} = {};", c_type(bty), cname, rhs).unwrap();
                                if !scrutinee_is_ptr || self.drop_info.can_clone(bty) {
                                    self.register_droppable(&cname, bty, false, level + 2);
                                }
                            }
                        }
                        _ => {
                            self.indent(level + 1);
                            writeln!(self.out, "default: {{").unwrap();
                        }
                    }
                    let arm_term = self.emit_switch_arm_body(&arm.body, dest_var, level + 2);
                    if !arm_term {
                        self.emit_top_scope_drops(level + 2);
                    }
                    self.drop_scopes.pop();
                    self.indent(level + 2);
                    writeln!(self.out, "break;").unwrap();
                    self.indent(level + 1);
                    writeln!(self.out, "}}").unwrap();
                }
                self.indent(level);
                writeln!(self.out, "}}").unwrap();
            }
            TypedSwitchKind::Int | TypedSwitchKind::Bool => {
                let cty = if matches!(kind, TypedSwitchKind::Int) {
                    "int64_t"
                } else {
                    "bool"
                };
                self.indent(level);
                writeln!(self.out, "{} {} = {};", cty, tmp_scrut, scrut_c).unwrap();
                self.indent(level);
                writeln!(self.out, "switch ({}) {{", tmp_scrut).unwrap();
                for arm in arms {
                    self.drop_scopes.push(Vec::new());
                    match &arm.pattern {
                        TypedPattern::IntLit(v) => {
                            self.indent(level + 1);
                            writeln!(self.out, "case {}LL: {{", v).unwrap();
                        }
                        TypedPattern::BoolLit(b) => {
                            self.indent(level + 1);
                            writeln!(self.out, "case {}: {{", if *b { 1 } else { 0 }).unwrap();
                        }
                        _ => {
                            self.indent(level + 1);
                            writeln!(self.out, "default: {{").unwrap();
                        }
                    }
                    let arm_term = self.emit_switch_arm_body(&arm.body, dest_var, level + 2);
                    if !arm_term {
                        self.emit_top_scope_drops(level + 2);
                    }
                    self.drop_scopes.pop();
                    self.indent(level + 2);
                    writeln!(self.out, "break;").unwrap();
                    self.indent(level + 1);
                    writeln!(self.out, "}}").unwrap();
                }
                self.indent(level);
                writeln!(self.out, "}}").unwrap();
            }
            TypedSwitchKind::String => {
                self.drop_scopes.push(Vec::new());
                self.indent(level);
                writeln!(self.out, "KrpString {} = {};", tmp_scrut, scrut_c).unwrap();
                if !scrutinee_is_ptr {
                    self.register_droppable(&tmp_scrut, &Ty::String, false, level);
                }
                let mut first = true;
                for arm in arms {
                    self.indent(level);
                    match &arm.pattern {
                        TypedPattern::StringLit(s) => {
                            let kw = if first { "if" } else { "else if" };
                            first = false;
                            writeln!(
                                self.out,
                                "{} (krp_str_eq({}, krp_str_lit(\"{}\"))) {{",
                                kw,
                                tmp_scrut,
                                escape_c_str(s)
                            )
                            .unwrap();
                        }
                        _ => {
                            if first {
                                first = false;
                                writeln!(self.out, "{{").unwrap();
                            } else {
                                writeln!(self.out, "else {{").unwrap();
                            }
                        }
                    }
                    self.drop_scopes.push(Vec::new());
                    let arm_term = self.emit_switch_arm_body(&arm.body, dest_var, level + 1);
                    if !arm_term {
                        self.emit_top_scope_drops(level + 1);
                    }
                    self.drop_scopes.pop();
                    self.indent(level);
                    writeln!(self.out, "}}").unwrap();
                }
                self.emit_top_scope_drops(level);
                self.drop_scopes.pop();
            }
        }
    }

    fn emit_switch_arm_body(
        &mut self,
        body: &TypedSwitchBody,
        dest_var: Option<&str>,
        level: usize,
    ) -> bool {
        match body {
            TypedSwitchBody::Expr(e) => {
                self.drop_scopes.push(Vec::new());
                let body_c = self.emit_expr(e, true, level);
                if let Some(dest) = dest_var {
                    self.indent(level);
                    writeln!(self.out, "{} = {};", dest, body_c).unwrap();
                } else if self.drop_info.needs_drop(&e.ty) {
                    let disc = self.next_tmp("sdisc");
                    self.indent(level);
                    writeln!(self.out, "{} {} = {};", c_type(&e.ty), disc, body_c).unwrap();
                    if let Some(dc) = self.drop_info.drop_call(&e.ty, &format!("&{}", disc)) {
                        self.indent(level);
                        writeln!(self.out, "{};", dc).unwrap();
                    }
                } else {
                    self.indent(level);
                    writeln!(self.out, "{};", body_c).unwrap();
                }
                self.emit_top_scope_drops(level);
                self.drop_scopes.pop();
                false
            }
            TypedSwitchBody::Block(b) => {
                let mir_b = MirBlock {
                    stmts: b.stmts.iter().map(typed_stmt_to_mir_shallow).collect(),
                };
                self.emit_block_stmts(&mir_b, level);
                block_terminates(&mir_b)
            }
        }
    }

    pub(crate) fn emit_throw_transfer(&mut self, err_expr_c: &str, level: usize) {
        if let Some(ctx) = self.catch_stack.last().cloned() {
            self.indent(level);
            writeln!(self.out, "{} = {};", ctx.err_var, err_expr_c).unwrap();
            self.indent(level);
            writeln!(self.out, "{} = true;", ctx.caught_flag).unwrap();
            self.indent(level);
            writeln!(self.out, "goto {};", ctx.label).unwrap();
        } else if let Some(err_ty) = self.current_throws_ty.clone() {
            let res_c = c_result_type(&self.current_ret_ty, &err_ty);
            self.indent(level);
            if self.current_ret_ty == Ty::Void {
                writeln!(
                    self.out,
                    "return (({}){{ .is_ok = false, .err = {} }});",
                    res_c, err_expr_c
                )
                .unwrap();
            } else {
                writeln!(
                    self.out,
                    "return (({}){{ .is_ok = false, .data.err = {} }});",
                    res_c, err_expr_c
                )
                .unwrap();
            }
        }
    }
}

fn typed_stmt_to_mir_shallow(stmt: &TypedStmt) -> MirStmt {
    match stmt {
        TypedStmt::VarDecl { name, ty, init, .. } => MirStmt::VarDecl {
            name: name.clone(),
            ty: ty.clone(),
            init: init.clone(),
        },
        TypedStmt::Assign { target, op, value } => MirStmt::Assign {
            target: target.clone(),
            op: *op,
            value: value.clone(),
        },
        TypedStmt::Return(v) => MirStmt::Return(v.clone()),
        TypedStmt::Throw(e) => MirStmt::Throw(e.clone()),
        TypedStmt::TryCatch {
            try_block,
            catch_ty,
            catch_var,
            catch_block,
            finally_block,
        } => MirStmt::TryCatch {
            try_block: MirBlock {
                stmts: try_block.stmts.iter().map(typed_stmt_to_mir_shallow).collect(),
            },
            catch_ty: catch_ty.clone(),
            catch_var: catch_var.clone(),
            catch_block: MirBlock {
                stmts: catch_block
                    .stmts
                    .iter()
                    .map(typed_stmt_to_mir_shallow)
                    .collect(),
            },
            finally_block: finally_block.as_ref().map(|fb| MirBlock {
                stmts: fb.stmts.iter().map(typed_stmt_to_mir_shallow).collect(),
            }),
        },
        TypedStmt::If {
            cond,
            then_branch,
            else_branch,
        } => MirStmt::If {
            cond: cond.clone(),
            then_branch: MirBlock {
                stmts: then_branch
                    .stmts
                    .iter()
                    .map(typed_stmt_to_mir_shallow)
                    .collect(),
            },
            else_branch: else_branch.as_ref().map(|eb| MirBlock {
                stmts: eb.stmts.iter().map(typed_stmt_to_mir_shallow).collect(),
            }),
        },
        TypedStmt::While { cond, body } => MirStmt::While {
            cond: cond.clone(),
            body: MirBlock {
                stmts: body.stmts.iter().map(typed_stmt_to_mir_shallow).collect(),
            },
        },
        TypedStmt::For {
            init,
            cond,
            step,
            body,
        } => MirStmt::For {
            init: init.as_ref().map(|i| Box::new(typed_stmt_to_mir_shallow(i))),
            cond: cond.clone(),
            step: step.as_ref().map(|s| Box::new(typed_stmt_to_mir_shallow(s))),
            body: MirBlock {
                stmts: body.stmts.iter().map(typed_stmt_to_mir_shallow).collect(),
            },
        },
        TypedStmt::Break => MirStmt::Break,
        TypedStmt::Continue => MirStmt::Continue,
        TypedStmt::Block(b) => MirStmt::Block(MirBlock {
            stmts: b.stmts.iter().map(typed_stmt_to_mir_shallow).collect(),
        }),
        TypedStmt::Expr(e) => MirStmt::Expr(e.clone()),
    }
}
