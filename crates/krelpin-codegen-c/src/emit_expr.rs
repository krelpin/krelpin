use crate::emit::CEmitter;
use crate::types::{c_mangle_fn, c_mangle_inner, c_result_type, c_type};
use krelpin_ast::{BinOp, MethodKind, UnaryOp};
use krelpin_mir::{mangle_ctor, mangle_method};
use krelpin_sema::{Ty, TypedExpr, TypedExprKind};
use std::fmt::Write;

impl<'a> CEmitter<'a> {
    pub(crate) fn emit_expr(&mut self, expr: &TypedExpr, consume: bool, level: usize) -> String {
        let raw = self.emit_expr_inner(expr, consume, level);
        if !consume && self.drop_info.needs_drop(&expr.ty) && !is_non_owning_or_place(expr) {
            let tmp = self.next_tmp("tmp");
            self.indent(level);
            writeln!(self.out, "{} {} = {};", c_type(&expr.ty), tmp, raw).unwrap();
            self.register_droppable(&tmp, &expr.ty, false, level);
            tmp
        } else {
            raw
        }
    }

    fn emit_expr_inner(&mut self, expr: &TypedExpr, consume: bool, level: usize) -> String {
        match &expr.kind {
            TypedExprKind::IntLit(v) => match expr.ty {
                Ty::Byte => format!("((uint8_t){}U)", v),
                Ty::Char => format!("((uint32_t){}U)", v),
                Ty::Int => format!("((int32_t){}LL)", v),
                _ => format!("((int64_t){}LL)", v),
            },
            TypedExprKind::FloatLit(v) => match expr.ty {
                Ty::Float32 => format!("((float){:.17e})", v),
                _ => format!("((double){:.17e})", v),
            },
            TypedExprKind::BoolLit(b) => if *b { "true" } else { "false" }.to_string(),
            TypedExprKind::StringLit(s) => format!("krp_str_lit(\"{}\")", escape_c_str(s)),
            TypedExprKind::Null => {
                if let Ty::Nullable(inner) = &expr.ty {
                    if matches!(inner.as_ref(), Ty::Box(_)) {
                        "NULL".to_string()
                    } else {
                        format!(
                            "((KrpOpt_{}){{ .has_value = false }})",
                            c_mangle_inner(inner)
                        )
                    }
                } else {
                    "NULL".to_string()
                }
            }
            TypedExprKind::WrapNullable(inner) => {
                let inner_c = self.emit_expr(inner, true, level);
                if matches!(inner.ty, Ty::Box(_)) {
                    inner_c
                } else {
                    let mangled = c_mangle_inner(&inner.ty);
                    format!(
                        "((KrpOpt_{}){{ .has_value = true, .value = {} }})",
                        mangled, inner_c
                    )
                }
            }
            TypedExprKind::Local(name) => {
                if consume && !expr.ty.is_copy() {
                    self.mark_local_moved(name, level);
                }
                name.clone()
            }
            TypedExprKind::This { .. } => {
                if consume && !expr.ty.is_copy() {
                    self.mark_local_moved("self", level);
                }
                "self".to_string()
            }
            TypedExprKind::New {
                class_name,
                ctor_index,
                args,
            } => {
                let arg_strs: Vec<String> = args
                    .iter()
                    .map(|a| self.emit_expr(a, !matches!(a.ty, Ty::Ref { .. }), level))
                    .collect();
                format!(
                    "{}({})",
                    mangle_ctor(class_name, *ctor_index),
                    arg_strs.join(", ")
                )
            }
            TypedExprKind::BoxNew { inner_ty, value } => {
                let val_c = self.emit_expr(value, true, level);
                let inner_c = c_type(inner_ty);
                let tmp = self.next_tmp("box");
                self.indent(level);
                writeln!(
                    self.out,
                    "{0}* {1} = ({0}*)krp_alloc(sizeof({0}));",
                    inner_c, tmp
                )
                .unwrap();
                self.indent(level);
                writeln!(self.out, "*{} = {};", tmp, val_c).unwrap();
                tmp
            }
            TypedExprKind::Await { .. } => "((void)0)".to_string(),
            TypedExprKind::Lambda {
                symbol,
                captures,
                params,
                ret_ty,
            } => {
                let fn_c = format!("KrpFn_{}", c_mangle_fn(params, ret_ty));
                if captures.is_empty() {
                    format!("(({}){{ .fn = {}, .__env = NULL }})", fn_c, symbol)
                } else {
                    let env_tmp = self.next_tmp("env");
                    self.indent(level);
                    writeln!(
                        self.out,
                        "KrpEnv_{0}* {1} = (KrpEnv_{0}*)krp_alloc(sizeof(KrpEnv_{0}));",
                        symbol, env_tmp
                    )
                    .unwrap();
                    for (cname, cty) in captures {
                        self.indent(level);
                        writeln!(self.out, "{}->{} = {};", env_tmp, cname, cname).unwrap();
                        if !cty.is_copy() {
                            self.mark_local_moved(cname, level);
                        }
                    }
                    format!(
                        "(({}){{ .fn = {}, .__env = (void*){} }})",
                        fn_c, symbol, env_tmp
                    )
                }
            }
            TypedExprKind::FnCall { callee, args } => {
                let callee_c = self.emit_expr(callee, false, level);
                let fn_tmp = self.next_tmp("fn");
                self.indent(level);
                writeln!(self.out, "{} {} = {};", c_type(&callee.ty), fn_tmp, callee_c).unwrap();
                let mut all_args = vec![format!("{}.__env", fn_tmp)];
                for a in args {
                    all_args.push(self.emit_expr(a, !matches!(a.ty, Ty::Ref { .. }), level));
                }
                format!("{}.fn({})", fn_tmp, all_args.join(", "))
            }
            TypedExprKind::BoxUnbox {
                inner_ty,
                expr: inner,
                ..
            } => {
                let ptr_c = self.emit_expr(inner, true, level);
                let inner_c = c_type(inner_ty);
                let ptr_tmp = self.next_tmp("ubp");
                let val_tmp = self.next_tmp("ubv");
                self.indent(level);
                writeln!(self.out, "{}* {} = {};", inner_c, ptr_tmp, ptr_c).unwrap();
                self.indent(level);
                writeln!(self.out, "{} {} = *{};", inner_c, val_tmp, ptr_tmp).unwrap();
                self.indent(level);
                writeln!(self.out, "krp_free({});", ptr_tmp).unwrap();
                val_tmp
            }
            TypedExprKind::BoxBorrow { expr: inner, .. } => {
                let ptr_c = self.emit_expr(inner, false, level);
                if matches!(inner.ty, Ty::Ref { .. }) {
                    format!("(*({}))", ptr_c)
                } else {
                    ptr_c
                }
            }
            TypedExprKind::SafeFieldAccess {
                object,
                field,
                inner_ty,
            } => {
                let obj_c = self.emit_expr(object, false, level);
                let tmp = self.next_tmp("safe");
                self.indent(level);
                writeln!(self.out, "{} {} = {};", c_type(&object.ty), tmp, obj_c).unwrap();
                let field_val = format!("{}.value.{}", tmp, field);
                let cloned_field = self.drop_info.clone_expr(inner_ty, &field_val);
                if inner_ty.is_nullable() {
                    let res_c = c_type(&expr.ty);
                    format!(
                        "({0}.has_value ? {1} : (({2}){{ .has_value = false }}))",
                        tmp, cloned_field, res_c
                    )
                } else {
                    let mangled = c_mangle_inner(inner_ty);
                    format!(
                        "({0}.has_value ? ((KrpOpt_{2}){{ .has_value = true, .value = {1} }}) : ((KrpOpt_{2}){{ .has_value = false }}))",
                        tmp, cloned_field, mangled
                    )
                }
            }
            TypedExprKind::FieldAccess {
                object,
                field,
                is_ptr,
            } => {
                let obj_c = self.emit_expr(object, false, level);
                let sep = if *is_ptr { "->" } else { "." };
                let access = format!("({}{}{})", obj_c, sep, field);
                if consume && self.drop_info.needs_drop(&expr.ty) {
                    let cty = c_type(&expr.ty);
                    let mp = self.next_tmp("mp");
                    let mv = self.next_tmp("mv");
                    self.indent(level);
                    writeln!(self.out, "{}* {} = &{};", cty, mp, access).unwrap();
                    self.indent(level);
                    writeln!(self.out, "{} {} = *{};", cty, mv, mp).unwrap();
                    self.indent(level);
                    writeln!(self.out, "krp_memset({}, 0, sizeof({}));", mp, cty).unwrap();
                    mv
                } else {
                    access
                }
            }
            TypedExprKind::StaticField {
                class_name,
                field_name,
            } => format!("Krp_static_{}_{}", class_name, field_name),
            TypedExprKind::MethodCall {
                class_name,
                method_name,
                kind,
                receiver,
                receiver_is_ptr,
                args,
                throws_ty,
            } => {
                let recv_consume = *kind == MethodKind::Move;
                let recv_c = self.emit_expr(receiver, recv_consume, level);
                let self_arg = match kind {
                    MethodKind::Borrow | MethodKind::MutBorrow => {
                        if *receiver_is_ptr {
                            recv_c
                        } else if self.is_lvalue_after_borrowed_emit(receiver) {
                            format!("&({})", recv_c)
                        } else {
                            let tmp = self.next_tmp("recv");
                            self.indent(level);
                            writeln!(self.out, "{} {} = {};", c_type(&receiver.ty), tmp, recv_c)
                                .unwrap();
                            format!("&{}", tmp)
                        }
                    }
                    MethodKind::Move => {
                        if *receiver_is_ptr {
                            format!("(*({}))", recv_c)
                        } else {
                            recv_c
                        }
                    }
                    MethodKind::Static => recv_c,
                };
                let mut all_args = vec![self_arg];
                for a in args {
                    all_args.push(self.emit_expr(a, !matches!(a.ty, Ty::Ref { .. }), level));
                }
                let raw_call = format!(
                    "{}({})",
                    mangle_method(class_name, method_name),
                    all_args.join(", ")
                );
                if let Some(err_ty) = throws_ty {
                    self.emit_unwrap_throwing_call(&raw_call, &expr.ty, err_ty, level)
                } else {
                    raw_call
                }
            }
            TypedExprKind::MakeDyn {
                class_name,
                interface_name,
                expr: inner,
            } => {
                let ptr_c = self.emit_expr(inner, false, level);
                format!(
                    "((KrpDyn_{0}){{ .data = (void*)({1}), .vtable = &Krp_vtable_{2}_{0} }})",
                    interface_name, ptr_c, class_name
                )
            }
            TypedExprKind::DynMethodCall {
                method_name,
                receiver,
                args,
                throws_ty,
                ..
            } => {
                let recv_c = self.emit_expr(receiver, false, level);
                let mut all_args = vec![format!("({}).data", recv_c)];
                for a in args {
                    all_args.push(self.emit_expr(a, !matches!(a.ty, Ty::Ref { .. }), level));
                }
                let raw_call = format!(
                    "({}).vtable->{}({})",
                    recv_c,
                    method_name,
                    all_args.join(", ")
                );
                if let Some(err_ty) = throws_ty {
                    self.emit_unwrap_throwing_call(&raw_call, &expr.ty, err_ty, level)
                } else {
                    raw_call
                }
            }
            TypedExprKind::StaticCall {
                class_name,
                method_name,
                args,
                throws_ty,
            } => {
                let arg_strs: Vec<String> = args
                    .iter()
                    .map(|a| self.emit_expr(a, !matches!(a.ty, Ty::Ref { .. }), level))
                    .collect();
                let raw_call = format!(
                    "{}({})",
                    mangle_method(class_name, method_name),
                    arg_strs.join(", ")
                );
                if let Some(err_ty) = throws_ty {
                    self.emit_unwrap_throwing_call(&raw_call, &expr.ty, err_ty, level)
                } else {
                    raw_call
                }
            }
            TypedExprKind::ExternCall {
                c_symbol,
                param_tys,
                args,
                ret_ty,
            } => {
                let mut arg_strs = Vec::with_capacity(args.len());
                let mut temp_cstrs = Vec::new();
                for (a, pty) in args.iter().zip(param_tys.iter()) {
                    let raw = self.emit_expr(a, false, level);
                    if *pty == Ty::String
                        || matches!(pty, Ty::Ref { inner, .. } if **inner == Ty::String)
                    {
                        let s_expr = if matches!(a.ty, Ty::Ref { .. }) {
                            format!("(*({}))", raw)
                        } else {
                            raw
                        };
                        let tmp = self.next_tmp("cstr");
                        self.indent(level);
                        writeln!(self.out, "char* {} = krp_str_cstr({});", tmp, s_expr).unwrap();
                        temp_cstrs.push(tmp.clone());
                        arg_strs.push(tmp);
                    } else if matches!(pty, Ty::Ref { inner, .. } if matches!(inner.as_ref(), Ty::Vec(e) if **e == Ty::Byte))
                    {
                        let ptr_expr = if matches!(a.ty, Ty::Ref { .. }) {
                            format!("({})->data", raw)
                        } else {
                            format!("({}).data", raw)
                        };
                        arg_strs.push(ptr_expr);
                    } else {
                        arg_strs.push(raw);
                    }
                }
                let raw_call = format!("{}({})", c_symbol, arg_strs.join(", "));
                let result_expr = if *ret_ty == Ty::Void {
                    self.indent(level);
                    writeln!(self.out, "{};", raw_call).unwrap();
                    for c in &temp_cstrs {
                        self.indent(level);
                        writeln!(self.out, "krp_free({});", c).unwrap();
                    }
                    "(void)0".to_string()
                } else if *ret_ty == Ty::String {
                    let raw_tmp = self.next_tmp("extstr");
                    self.indent(level);
                    writeln!(self.out, "const char* {} = {};", raw_tmp, raw_call).unwrap();
                    let res_tmp = self.next_tmp("extkstr");
                    self.indent(level);
                    writeln!(
                        self.out,
                        "KrpString {} = krp_str_from_cstr({});",
                        res_tmp, raw_tmp
                    )
                    .unwrap();
                    for c in &temp_cstrs {
                        self.indent(level);
                        writeln!(self.out, "krp_free({});", c).unwrap();
                    }
                    res_tmp
                } else if matches!(ret_ty, Ty::Nullable(inner) if **inner == Ty::String) {
                    let raw_tmp = self.next_tmp("extopt");
                    self.indent(level);
                    writeln!(self.out, "const char* {} = {};", raw_tmp, raw_call).unwrap();
                    let res_tmp = self.next_tmp("extkopt");
                    self.indent(level);
                    writeln!(
                        self.out,
                        "KrpOpt_String {0} = ({1} != NULL) ? ((KrpOpt_String){{ .has_value = true, .value = krp_str_from_cstr({1}) }}) : ((KrpOpt_String){{ .has_value = false }});",
                        res_tmp, raw_tmp
                    )
                    .unwrap();
                    for c in &temp_cstrs {
                        self.indent(level);
                        writeln!(self.out, "krp_free({});", c).unwrap();
                    }
                    res_tmp
                } else if !temp_cstrs.is_empty() {
                    let res_tmp = self.next_tmp("extret");
                    self.indent(level);
                    writeln!(self.out, "{} {} = {};", c_type(ret_ty), res_tmp, raw_call).unwrap();
                    for c in &temp_cstrs {
                        self.indent(level);
                        writeln!(self.out, "krp_free({});", c).unwrap();
                    }
                    res_tmp
                } else {
                    raw_call
                };
                result_expr
            }
            TypedExprKind::IntMethod {
                method,
                receiver,
                args,
            } => self.emit_int_method(*method, receiver, args, level),
            TypedExprKind::FloatMethod {
                method,
                receiver,
                args,
            } => self.emit_float_method(*method, receiver, args, level),
            TypedExprKind::VecNew { inner_ty } => {
                format!("krp_vec_{}_new()", c_mangle_inner(inner_ty))
            }
            TypedExprKind::VecMethod {
                method,
                inner_ty,
                receiver,
                args,
            } => self.emit_vec_method(*method, inner_ty, &expr.ty, receiver, args, level),
            TypedExprKind::MapNew { key_ty, val_ty } => format!(
                "krp_map_{}_{}_new()",
                c_mangle_inner(key_ty),
                c_mangle_inner(val_ty)
            ),
            TypedExprKind::MapMethod {
                method,
                key_ty,
                val_ty,
                receiver,
                args,
            } => self.emit_map_method(*method, key_ty, val_ty, receiver, args, level),
            TypedExprKind::SetNew { inner_ty } => {
                format!("krp_set_{}_new()", c_mangle_inner(inner_ty))
            }
            TypedExprKind::SetMethod {
                method,
                inner_ty,
                receiver,
                args,
            } => self.emit_set_method(*method, inner_ty, receiver, args, level),
            TypedExprKind::StringMethod {
                method,
                receiver,
                args,
            } => self.emit_string_method(*method, receiver, args, level),
            TypedExprKind::SysCall { kind, args } => self.emit_sys_call(*kind, args, level),
            TypedExprKind::EnumUnit { enum_name, variant } => format!(
                "((Krp_{}){{ .tag = Krp_{}_Tag_{} }})",
                enum_name, enum_name, variant
            ),
            TypedExprKind::EnumTuple {
                enum_name,
                variant,
                args,
            } => {
                let mut parts = Vec::new();
                for (i, a) in args.iter().enumerate() {
                    let ac = self.emit_expr(a, !matches!(a.ty, Ty::Ref { .. }), level);
                    parts.push(format!("._{} = {}", i, ac));
                }
                format!(
                    "((Krp_{}){{ .tag = Krp_{}_Tag_{}, .data.{} = {{ {} }} }})",
                    enum_name,
                    enum_name,
                    variant,
                    variant,
                    parts.join(", ")
                )
            }
            TypedExprKind::Switch {
                kind,
                scrutinee,
                scrutinee_is_ptr,
                arms,
            } => {
                let tmp = self.next_tmp("sres");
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
            }
            TypedExprKind::Index { object, index } => {
                let idx_c = self.emit_expr(index, false, level);
                if object.ty.deref_ty() == &Ty::String {
                    let s_c = self.emit_to_string(object, level);
                    format!("krp_str_index({}, {})", s_c, idx_c)
                } else if let Ty::Vec(inner) = object.ty.deref_ty() {
                    let obj_raw = self.emit_expr(object, false, level);
                    let obj_ptr = if matches!(object.ty, Ty::Ref { .. }) {
                        obj_raw
                    } else if self.is_lvalue_after_borrowed_emit(object) {
                        format!("(&({}))", obj_raw)
                    } else {
                        let tmp = self.next_tmp("vidx");
                        self.indent(level);
                        writeln!(self.out, "{} {} = {};", c_type(&object.ty), tmp, obj_raw)
                            .unwrap();
                        format!("(&{})", tmp)
                    };
                    format!(
                        "krp_vec_{}_index({}, {})",
                        c_mangle_inner(inner),
                        obj_ptr,
                        idx_c
                    )
                } else {
                    "0".to_string()
                }
            }
            TypedExprKind::ArrayLit { elem_ty, elems } => {
                let m = c_mangle_inner(elem_ty);
                let tmp = self.next_tmp("arr");
                self.indent(level);
                writeln!(self.out, "KrpVec_{0} {1} = krp_vec_{0}_new();", m, tmp).unwrap();
                if !elems.is_empty() {
                    self.indent(level);
                    writeln!(
                        self.out,
                        "krp_vec_{}_reserve(&{}, {});",
                        m,
                        tmp,
                        elems.len()
                    )
                    .unwrap();
                    for e in elems {
                        let ec = self.emit_expr(e, true, level);
                        self.indent(level);
                        writeln!(self.out, "krp_vec_{}_push(&{}, {});", m, tmp, ec).unwrap();
                    }
                }
                tmp
            }
            TypedExprKind::Borrow {
                mutable,
                expr: inner,
            } => {
                if let TypedExprKind::Index { object, index } = &inner.kind {
                    if let Ty::Vec(elem_ty) = object.ty.deref_ty() {
                        let idx_c = self.emit_expr(index, false, level);
                        let obj_raw = self.emit_expr(object, false, level);
                        let obj_ptr = if matches!(object.ty, Ty::Ref { .. }) {
                            obj_raw
                        } else if self.is_lvalue_after_borrowed_emit(object) {
                            format!("(&({}))", obj_raw)
                        } else {
                            let tmp = self.next_tmp("vidx");
                            self.indent(level);
                            writeln!(self.out, "{} {} = {};", c_type(&object.ty), tmp, obj_raw)
                                .unwrap();
                            format!("(&{})", tmp)
                        };
                        let fn_name = if *mutable {
                            format!("krp_vec_{}_index_ptr", c_mangle_inner(elem_ty))
                        } else {
                            format!("krp_vec_{}_index_cptr", c_mangle_inner(elem_ty))
                        };
                        return format!("{}({}, {})", fn_name, obj_ptr, idx_c);
                    }
                }
                let inner_c = self.emit_expr(inner, false, level);
                if matches!(inner.ty, Ty::Ref { .. }) {
                    inner_c
                } else if self.is_lvalue_after_borrowed_emit(inner) {
                    format!("(&({}))", inner_c)
                } else {
                    let tmp = self.next_tmp("ref");
                    self.indent(level);
                    writeln!(self.out, "{} {} = {};", c_type(&inner.ty), tmp, inner_c).unwrap();
                    format!("(&{})", tmp)
                }
            }
            TypedExprKind::Unary { op, expr: inner } => {
                let ic = self.emit_expr(inner, false, level);
                match op {
                    UnaryOp::Neg => format!("(-({}))", ic),
                    UnaryOp::Not => format!("(!({}))", ic),
                    UnaryOp::BitNot => format!("(~({}))", ic),
                }
            }
            TypedExprKind::Cast {
                expr: inner,
                target_ty,
            } => {
                let ic = self.emit_expr(inner, false, level);
                match target_ty {
                    Ty::Float => format!("((double)({}))", ic),
                    Ty::Float32 => format!("((float)({}))", ic),
                    Ty::Byte => format!("((uint8_t)({}))", ic),
                    Ty::Char => format!("((uint32_t)({}))", ic),
                    Ty::Int => format!("((int32_t)({}))", ic),
                    Ty::Long => format!("((int64_t)({}))", ic),
                    Ty::Bool => format!("((bool)(({}) != 0))", ic),
                    _ => format!("(({})({}))", c_type(target_ty), ic),
                }
            }
            TypedExprKind::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                let cond_c = self.emit_expr(cond, false, level);
                let tmp = self.next_tmp("tern");
                if expr.ty == Ty::Void {
                    self.indent(level);
                    writeln!(self.out, "if ({}) {{", cond_c).unwrap();
                    self.drop_scopes.push(Vec::new());
                    let tc = self.emit_expr(then_expr, true, level + 1);
                    self.indent(level + 1);
                    writeln!(self.out, "{};", tc).unwrap();
                    self.emit_top_scope_drops(level + 1);
                    self.drop_scopes.pop();
                    self.indent(level);
                    writeln!(self.out, "}} else {{").unwrap();
                    self.drop_scopes.push(Vec::new());
                    let ec = self.emit_expr(else_expr, true, level + 1);
                    self.indent(level + 1);
                    writeln!(self.out, "{};", ec).unwrap();
                    self.emit_top_scope_drops(level + 1);
                    self.drop_scopes.pop();
                    self.indent(level);
                    writeln!(self.out, "}}").unwrap();
                    "(void)0".to_string()
                } else {
                    self.indent(level);
                    writeln!(self.out, "{} {};", c_type(&expr.ty), tmp).unwrap();
                    self.indent(level);
                    writeln!(self.out, "if ({}) {{", cond_c).unwrap();
                    self.drop_scopes.push(Vec::new());
                    let tc = self.emit_expr(then_expr, true, level + 1);
                    self.indent(level + 1);
                    writeln!(self.out, "{} = {};", tmp, tc).unwrap();
                    self.emit_top_scope_drops(level + 1);
                    self.drop_scopes.pop();
                    self.indent(level);
                    writeln!(self.out, "}} else {{").unwrap();
                    self.drop_scopes.push(Vec::new());
                    let ec = self.emit_expr(else_expr, true, level + 1);
                    self.indent(level + 1);
                    writeln!(self.out, "{} = {};", tmp, ec).unwrap();
                    self.emit_top_scope_drops(level + 1);
                    self.drop_scopes.pop();
                    self.indent(level);
                    writeln!(self.out, "}}").unwrap();
                    tmp
                }
            }
            TypedExprKind::StringConcat { left, right } => {
                let lc = self.emit_to_string(left, level);
                let rc = self.emit_to_string(right, level);
                format!("krp_str_concat({}, {})", lc, rc)
            }
            TypedExprKind::Binary { op, left, right } => self.emit_binary(*op, left, right, level),
            TypedExprKind::Elvis { left, right } => {
                let left_is_ref = matches!(left.ty, Ty::Ref { .. });
                let consume_left = !left_is_ref && !left.ty.is_copy();
                let lc_raw = self.emit_expr(left, consume_left, level);
                let lc = if left_is_ref {
                    format!("(*({}))", lc_raw)
                } else {
                    lc_raw
                };
                let opt_ty = left.ty.deref_ty();
                let tmp_opt = self.next_tmp("opt");
                let res_tmp = self.next_tmp("elvis");
                self.indent(level);
                writeln!(self.out, "{} {} = {};", c_type(opt_ty), tmp_opt, lc).unwrap();
                self.indent(level);
                writeln!(self.out, "{} {};", c_type(&expr.ty), res_tmp).unwrap();
                let is_box = matches!(opt_ty.unwrap_nullable(), Some(Ty::Box(_)));
                let has_cond = if is_box {
                    format!("{} != NULL", tmp_opt)
                } else {
                    format!("{}.has_value", tmp_opt)
                };
                let val_expr = if is_box {
                    tmp_opt.clone()
                } else {
                    format!("{}.value", tmp_opt)
                };
                let taken_val = if left_is_ref {
                    self.drop_info.clone_expr(&expr.ty, &val_expr)
                } else {
                    val_expr
                };
                self.indent(level);
                writeln!(self.out, "if ({}) {{", has_cond).unwrap();
                self.indent(level + 1);
                writeln!(self.out, "{} = {};", res_tmp, taken_val).unwrap();
                self.indent(level);
                writeln!(self.out, "}} else {{").unwrap();
                self.drop_scopes.push(Vec::new());
                let rc = self.emit_expr(right, true, level + 1);
                self.indent(level + 1);
                writeln!(self.out, "{} = {};", res_tmp, rc).unwrap();
                self.emit_top_scope_drops(level + 1);
                self.drop_scopes.pop();
                self.indent(level);
                writeln!(self.out, "}}").unwrap();
                res_tmp
            }
        }
    }

    fn emit_binary(
        &mut self,
        op: BinOp,
        left: &TypedExpr,
        right: &TypedExpr,
        level: usize,
    ) -> String {
        if op == BinOp::And {
            let lc = self.emit_expr(left, false, level);
            let res = self.next_tmp("and");
            self.indent(level);
            writeln!(self.out, "bool {} = {};", res, lc).unwrap();
            self.indent(level);
            writeln!(self.out, "if ({}) {{", res).unwrap();
            self.drop_scopes.push(Vec::new());
            let rc = self.emit_expr(right, false, level + 1);
            self.indent(level + 1);
            writeln!(self.out, "{} = {};", res, rc).unwrap();
            self.emit_top_scope_drops(level + 1);
            self.drop_scopes.pop();
            self.indent(level);
            writeln!(self.out, "}}").unwrap();
            return res;
        }
        if op == BinOp::Or {
            let lc = self.emit_expr(left, false, level);
            let res = self.next_tmp("or");
            self.indent(level);
            writeln!(self.out, "bool {} = {};", res, lc).unwrap();
            self.indent(level);
            writeln!(self.out, "if (!{}) {{", res).unwrap();
            self.drop_scopes.push(Vec::new());
            let rc = self.emit_expr(right, false, level + 1);
            self.indent(level + 1);
            writeln!(self.out, "{} = {};", res, rc).unwrap();
            self.emit_top_scope_drops(level + 1);
            self.drop_scopes.pop();
            self.indent(level);
            writeln!(self.out, "}}").unwrap();
            return res;
        }
        if matches!(op, BinOp::Eq | BinOp::Neq) {
            if left.ty.deref_ty().is_nullable() && matches!(right.kind, TypedExprKind::Null) {
                let lc_raw = self.emit_expr(left, false, level);
                let lc = if matches!(left.ty, Ty::Ref { .. }) {
                    format!("(*({}))", lc_raw)
                } else {
                    lc_raw
                };
                if matches!(left.ty.deref_ty().unwrap_nullable(), Some(Ty::Box(_))) {
                    return if op == BinOp::Eq {
                        format!("(({}) == NULL)", lc)
                    } else {
                        format!("(({}) != NULL)", lc)
                    };
                }
                return if op == BinOp::Eq {
                    format!("(!({}).has_value)", lc)
                } else {
                    format!("(({}).has_value)", lc)
                };
            }
            if left.ty.deref_ty() == &Ty::String && right.ty.deref_ty() == &Ty::String {
                let lc = self.emit_to_string(left, level);
                let rc = self.emit_to_string(right, level);
                return if op == BinOp::Eq {
                    format!("krp_str_eq({}, {})", lc, rc)
                } else {
                    format!("(!krp_str_eq({}, {}))", lc, rc)
                };
            }
            if matches!(left.ty.deref_ty(), Ty::Enum(_)) && left.ty.deref_ty() == right.ty.deref_ty()
            {
                let lc_raw = self.emit_expr(left, false, level);
                let rc_raw = self.emit_expr(right, false, level);
                let lc = if matches!(left.ty, Ty::Ref { .. }) {
                    format!("({})->tag", lc_raw)
                } else {
                    format!("({}).tag", lc_raw)
                };
                let rc = if matches!(right.ty, Ty::Ref { .. }) {
                    format!("({})->tag", rc_raw)
                } else {
                    format!("({}).tag", rc_raw)
                };
                return if op == BinOp::Eq {
                    format!("({} == {})", lc, rc)
                } else {
                    format!("({} != {})", lc, rc)
                };
            }
        }
        let lc = self.emit_expr(left, false, level);
        let rc = self.emit_expr(right, false, level);
        if op == BinOp::Div
            && !left.ty.deref_ty().is_float()
            && !right.ty.deref_ty().is_float()
        {
            return if *left.ty.deref_ty() == Ty::Long || *right.ty.deref_ty() == Ty::Long {
                format!("krp_div_i64((int64_t)({}), (int64_t)({}))", lc, rc)
            } else {
                format!("krp_div_i32((int32_t)({}), (int32_t)({}))", lc, rc)
            };
        }
        if op == BinOp::Mod
            && !left.ty.deref_ty().is_float()
            && !right.ty.deref_ty().is_float()
        {
            return if *left.ty.deref_ty() == Ty::Long || *right.ty.deref_ty() == Ty::Long {
                format!("krp_mod_i64((int64_t)({}), (int64_t)({}))", lc, rc)
            } else {
                format!("krp_mod_i32((int32_t)({}), (int32_t)({}))", lc, rc)
            };
        }
        if op == BinOp::Mod
            && (left.ty.deref_ty().is_float() || right.ty.deref_ty().is_float())
        {
            return format!("krp_f64_fmod((double)({}), (double)({}))", lc, rc);
        }
        let op_c = match op {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::BitAnd => "&",
            BinOp::BitOr => "|",
            BinOp::BitXor => "^",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
            BinOp::Eq => "==",
            BinOp::Neq => "!=",
            BinOp::Lt => "<",
            BinOp::Lte => "<=",
            BinOp::Gt => ">",
            BinOp::Gte => ">=",
            BinOp::And => "&&",
            BinOp::Or => "||",
        };
        format!("({} {} {})", lc, op_c, rc)
    }

    fn emit_unwrap_throwing_call(
        &mut self,
        raw_call: &str,
        ret_ty: &Ty,
        err_ty: &Ty,
        level: usize,
    ) -> String {
        let tmp = self.next_tmp("res");
        let res_c = c_result_type(ret_ty, err_ty);
        self.indent(level);
        writeln!(self.out, "{} {} = {};", res_c, tmp, raw_call).unwrap();
        self.indent(level);
        writeln!(self.out, "if (!{}.is_ok) {{", tmp).unwrap();
        let err_access = if *ret_ty == Ty::Void {
            format!("{}.err", tmp)
        } else {
            format!("{}.data.err", tmp)
        };
        self.emit_active_unwind_drops(level + 1);
        self.emit_throw_transfer(&err_access, level + 1);
        self.indent(level);
        writeln!(self.out, "}}").unwrap();
        if *ret_ty == Ty::Void {
            "(void)0".to_string()
        } else {
            format!("{}.data.ok", tmp)
        }
    }

    pub(crate) fn emit_to_string(&mut self, expr: &TypedExpr, level: usize) -> String {
        let raw = self.emit_expr(expr, false, level);
        let val = if matches!(expr.ty, Ty::Ref { .. }) {
            format!("(*({}))", raw)
        } else {
            raw
        };
        match expr.ty.deref_ty() {
            Ty::String => val,
            Ty::Char => {
                let tmp = self.next_tmp("cstr");
                self.indent(level);
                writeln!(
                    self.out,
                    "KrpString {} = krp_char_to_str((uint32_t)({}));",
                    tmp, val
                )
                .unwrap();
                self.register_droppable(&tmp, &Ty::String, false, level);
                tmp
            }
            Ty::Byte | Ty::Int | Ty::Long => {
                let tmp = self.next_tmp("istr");
                self.indent(level);
                writeln!(
                    self.out,
                    "KrpString {} = krp_int_to_str((int64_t)({}));",
                    tmp, val
                )
                .unwrap();
                self.register_droppable(&tmp, &Ty::String, false, level);
                tmp
            }
            Ty::Float32 | Ty::Float => {
                let tmp = self.next_tmp("dstr");
                self.indent(level);
                writeln!(
                    self.out,
                    "KrpString {} = krp_double_to_str((double)({}));",
                    tmp, val
                )
                .unwrap();
                self.register_droppable(&tmp, &Ty::String, false, level);
                tmp
            }
            Ty::Bool => format!("krp_bool_to_str({})", val),
            Ty::Nullable(inner) if !matches!(inner.as_ref(), Ty::Box(_)) => {
                let tmp = self.next_tmp("optstr");
                self.indent(level);
                writeln!(self.out, "{} {} = {};", c_type(expr.ty.deref_ty()), tmp, val).unwrap();
                let allocs_inner = matches!(
                    inner.as_ref(),
                    Ty::Byte | Ty::Char | Ty::Int | Ty::Long | Ty::Float32 | Ty::Float
                );
                let inner_fmt = match inner.as_ref() {
                    Ty::String => format!("{}.value", tmp),
                    Ty::Char => format!("krp_char_to_str((uint32_t)({}.value))", tmp),
                    Ty::Byte | Ty::Int | Ty::Long => {
                        format!("krp_int_to_str((int64_t)({}.value))", tmp)
                    }
                    Ty::Float32 | Ty::Float => {
                        format!("krp_double_to_str((double)({}.value))", tmp)
                    }
                    Ty::Bool => format!("krp_bool_to_str({}.value)", tmp),
                    _ => "krp_str_lit(\"<value>\")".to_string(),
                };
                let res = format!(
                    "({}.has_value ? {} : krp_str_lit(\"null\"))",
                    tmp, inner_fmt
                );
                if allocs_inner {
                    let s_tmp = self.next_tmp("nstr");
                    self.indent(level);
                    writeln!(self.out, "KrpString {} = {};", s_tmp, res).unwrap();
                    self.register_droppable(&s_tmp, &Ty::String, false, level);
                    s_tmp
                } else {
                    res
                }
            }
            _ => val,
        }
    }
    pub(crate) fn is_lvalue_after_borrowed_emit(&self, expr: &TypedExpr) -> bool {
        is_addressable_expr(expr)
            || (self.drop_info.needs_drop(&expr.ty) && !is_non_owning_or_place(expr))
    }
}

pub(crate) fn is_addressable_expr(expr: &TypedExpr) -> bool {
    matches!(
        expr.kind,
        TypedExprKind::Local(_)
            | TypedExprKind::FieldAccess { .. }
            | TypedExprKind::This { .. }
            | TypedExprKind::StaticField { .. }
    )
}

fn is_non_owning_or_place(expr: &TypedExpr) -> bool {
    matches!(
        expr.kind,
        TypedExprKind::Local(_)
            | TypedExprKind::FieldAccess { .. }
            | TypedExprKind::This { .. }
            | TypedExprKind::StaticField { .. }
            | TypedExprKind::Index { .. }
            | TypedExprKind::StringLit(_)
            | TypedExprKind::Null
            | TypedExprKind::Borrow { .. }
            | TypedExprKind::BoxBorrow { .. }
    )
}

pub(crate) fn escape_c_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}
