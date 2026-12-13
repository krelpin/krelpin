use crate::emit::CEmitter;
use crate::types::c_mangle_inner;
use krelpin_sema::{
    FloatMethodKind, IntMethodKind, MapMethodKind, SetMethodKind, StringMethodKind, SysCallKind,
    Ty, TypedExpr, VecMethodKind,
};
use std::fmt::Write;

impl<'a> CEmitter<'a> {
    fn emit_opt_out(
        &mut self,
        tag: &str,
        c_ty: &str,
        opt_ty: &str,
        fn_name: &str,
        args: &[String],
        level: usize,
    ) -> String {
        let tmp_v = self.next_tmp(tag);
        let tmp_opt = self.next_tmp(&format!("{}opt", tag));
        self.indent(level);
        writeln!(self.out, "{} {};", c_ty, tmp_v).unwrap();
        self.indent(level);
        let mut all = args.to_vec();
        all.push(format!("&{}", tmp_v));
        let val_expr = if opt_ty == "KrpOpt_int" && c_ty == "int64_t" {
            format!("(int32_t){}", tmp_v)
        } else {
            tmp_v.clone()
        };
        writeln!(
            self.out,
            "{0} {1} = {2}({3}) ? (({0}){{ .has_value = true, .value = {4} }}) : (({0}){{ .has_value = false }});",
            opt_ty,
            tmp_opt,
            fn_name,
            all.join(", "),
            val_expr
        )
        .unwrap();
        tmp_opt
    }

    fn emit_opt_bytes_out(
        &mut self,
        tag: &str,
        fn_name: &str,
        args: &[String],
        level: usize,
    ) -> String {
        let d = self.next_tmp(&format!("{}d", tag));
        let l = self.next_tmp(&format!("{}l", tag));
        let c = self.next_tmp(&format!("{}c", tag));
        let opt = self.next_tmp(&format!("{}opt", tag));
        self.indent(level);
        writeln!(
            self.out,
            "uint8_t* {} = NULL; size_t {} = 0, {} = 0;",
            d, l, c
        )
        .unwrap();
        let mut all = args.to_vec();
        all.push(format!("&{}", d));
        all.push(format!("&{}", l));
        all.push(format!("&{}", c));
        self.indent(level);
        writeln!(
            self.out,
            "KrpOpt_Vec_byte {0} = {1}({2}) ? ((KrpOpt_Vec_byte){{ .has_value = true, .value = ((KrpVec_byte){{ {3}, {4}, {5} }}) }}) : ((KrpOpt_Vec_byte){{ .has_value = false }});",
            opt,
            fn_name,
            all.join(", "),
            d,
            l,
            c
        )
        .unwrap();
        opt
    }

    pub(crate) fn emit_int_method(
        &mut self,
        method: IntMethodKind,
        receiver: &TypedExpr,
        args: &[TypedExpr],
        level: usize,
    ) -> String {
        let raw_recv = self.emit_expr(receiver, false, level);
        let recv_c = if matches!(receiver.ty, Ty::Ref { .. }) {
            format!("(*({}))", raw_recv)
        } else {
            raw_recv
        };
        let is_long = *receiver.ty.deref_ty() == Ty::Long;
        match method {
            IntMethodKind::Abs => {
                if is_long {
                    format!("krp_int_abs((int64_t)({}))", recv_c)
                } else {
                    format!("((int32_t)krp_int_abs((int64_t)({})))", recv_c)
                }
            }
            IntMethodKind::Signum => {
                if is_long {
                    format!("krp_int_signum((int64_t)({}))", recv_c)
                } else {
                    format!("((int32_t)krp_int_signum((int64_t)({})))", recv_c)
                }
            }
            IntMethodKind::IsEven => format!("((({}) % 2) == 0)", recv_c),
            IntMethodKind::IsOdd => format!("((({}) % 2) != 0)", recv_c),
            IntMethodKind::IsPowerOfTwo => format!("krp_int_is_pow2((int64_t)({}))", recv_c),
            IntMethodKind::NextPowerOfTwo => {
                if is_long {
                    format!("krp_int_next_pow2((int64_t)({}))", recv_c)
                } else {
                    format!("((int32_t)krp_int_next_pow2((int64_t)({})))", recv_c)
                }
            }
            IntMethodKind::CountOnes => {
                format!("((int32_t)krp_int_count_ones((int64_t)({})))", recv_c)
            }
            IntMethodKind::AbsDiff => {
                let a = self.emit_expr(&args[0], false, level);
                if is_long {
                    format!("krp_int_abs_diff((int64_t)({}), (int64_t)({}))", recv_c, a)
                } else {
                    format!(
                        "((int32_t)krp_int_abs_diff((int64_t)({}), (int64_t)({})))",
                        recv_c, a
                    )
                }
            }
            IntMethodKind::DivCeil => {
                let a = self.emit_expr(&args[0], false, level);
                if is_long {
                    format!("krp_int_div_ceil((int64_t)({}), (int64_t)({}))", recv_c, a)
                } else {
                    format!(
                        "((int32_t)krp_int_div_ceil((int64_t)({}), (int64_t)({})))",
                        recv_c, a
                    )
                }
            }
            IntMethodKind::SaturatingAdd => {
                let a = self.emit_expr(&args[0], false, level);
                if is_long {
                    format!("krp_int_saturating_add({}, {})", recv_c, a)
                } else {
                    format!("krp_i32_saturating_add({}, {})", recv_c, a)
                }
            }
            IntMethodKind::SaturatingSub => {
                let a = self.emit_expr(&args[0], false, level);
                if is_long {
                    format!("krp_int_saturating_sub({}, {})", recv_c, a)
                } else {
                    format!("krp_i32_saturating_sub({}, {})", recv_c, a)
                }
            }
            IntMethodKind::CheckedAdd | IntMethodKind::CheckedSub | IntMethodKind::CheckedDiv => {
                let a = self.emit_expr(&args[0], false, level);
                if is_long {
                    let helper = match method {
                        IntMethodKind::CheckedAdd => "krp_int_checked_add_raw",
                        IntMethodKind::CheckedSub => "krp_int_checked_sub_raw",
                        IntMethodKind::CheckedDiv => "krp_int_checked_div_raw",
                        _ => unreachable!(),
                    };
                    self.emit_opt_out("chk", "int64_t", "KrpOpt_long", helper, &[recv_c, a], level)
                } else {
                    let helper = match method {
                        IntMethodKind::CheckedAdd => "krp_i32_checked_add_raw",
                        IntMethodKind::CheckedSub => "krp_i32_checked_sub_raw",
                        IntMethodKind::CheckedDiv => "krp_i32_checked_div_raw",
                        _ => unreachable!(),
                    };
                    self.emit_opt_out("chk", "int32_t", "KrpOpt_int", helper, &[recv_c, a], level)
                }
            }
        }
    }

    pub(crate) fn emit_float_method(
        &mut self,
        method: FloatMethodKind,
        receiver: &TypedExpr,
        args: &[TypedExpr],
        level: usize,
    ) -> String {
        let raw_recv = self.emit_expr(receiver, false, level);
        let recv_c = if matches!(receiver.ty, Ty::Ref { .. }) {
            format!("(*({}))", raw_recv)
        } else {
            raw_recv
        };
        match method {
            FloatMethodKind::Abs => format!("krp_f64_abs({})", recv_c),
            FloatMethodKind::Floor => format!("krp_f64_floor({})", recv_c),
            FloatMethodKind::Ceil => format!("krp_f64_ceil({})", recv_c),
            FloatMethodKind::Round => format!("krp_f64_round({})", recv_c),
            FloatMethodKind::Sqrt => format!("krp_f64_sqrt({})", recv_c),
            FloatMethodKind::Pow => {
                let a = self.emit_expr(&args[0], false, level);
                format!("krp_f64_pow({}, {})", recv_c, a)
            }
            FloatMethodKind::Sin => format!("krp_f64_sin({})", recv_c),
            FloatMethodKind::Cos => format!("krp_f64_cos({})", recv_c),
            FloatMethodKind::Tan => format!("krp_f64_tan({})", recv_c),
            FloatMethodKind::Atan2 => {
                let a = self.emit_expr(&args[0], false, level);
                format!("krp_f64_atan2({}, {})", recv_c, a)
            }
            FloatMethodKind::Log => format!("krp_f64_log({})", recv_c),
            FloatMethodKind::Log10 => format!("krp_f64_log10({})", recv_c),
            FloatMethodKind::Exp => format!("krp_f64_exp({})", recv_c),
            FloatMethodKind::IsNaN => format!("krp_f64_isnan({})", recv_c),
            FloatMethodKind::IsInfinite => format!("krp_f64_isinf({})", recv_c),
        }
    }

    pub(crate) fn emit_string_method(
        &mut self,
        method: StringMethodKind,
        receiver: &TypedExpr,
        args: &[TypedExpr],
        level: usize,
    ) -> String {
        if method.is_mut() {
            let recv_raw = self.emit_expr(receiver, false, level);
            let recv_ptr = if matches!(receiver.ty, Ty::Ref { .. }) {
                recv_raw
            } else {
                format!("(&({}))", recv_raw)
            };
            return match method {
                StringMethodKind::Push => {
                    let arg_c = self.emit_to_string(&args[0], level);
                    format!("krp_str_push({}, {})", recv_ptr, arg_c)
                }
                StringMethodKind::PushInt => {
                    let arg_c = self.emit_expr(&args[0], false, level);
                    format!("krp_str_push_int({}, {})", recv_ptr, arg_c)
                }
                StringMethodKind::PushByte => {
                    let arg_c = self.emit_expr(&args[0], false, level);
                    format!("krp_str_push_byte({}, {})", recv_ptr, arg_c)
                }
                StringMethodKind::PushLine => {
                    let arg_c = self.emit_to_string(&args[0], level);
                    format!("krp_str_push_line({}, {})", recv_ptr, arg_c)
                }
                StringMethodKind::Clear => format!("krp_str_clear({})", recv_ptr),
                StringMethodKind::Reserve => {
                    let arg_c = self.emit_expr(&args[0], false, level);
                    format!("krp_str_reserve({}, {})", recv_ptr, arg_c)
                }
                _ => unreachable!(),
            };
        }

        let recv_c = self.emit_to_string(receiver, level);
        match method {
            StringMethodKind::Len => format!("((int32_t)({}).len)", recv_c),
            StringMethodKind::IsEmpty => format!("(({}).len == 0)", recv_c),
            StringMethodKind::Capacity => format!("((int32_t)({}).cap)", recv_c),
            StringMethodKind::Repeat => {
                let count_c = args
                    .first()
                    .map(|a| self.emit_expr(a, false, level))
                    .unwrap_or_else(|| "0".to_string());
                format!("krp_str_repeat({}, {})", recv_c, count_c)
            }
            StringMethodKind::StartsWith => {
                let arg_c = self.emit_to_string(&args[0], level);
                format!("krp_str_starts_with({}, {})", recv_c, arg_c)
            }
            StringMethodKind::EndsWith => {
                let arg_c = self.emit_to_string(&args[0], level);
                format!("krp_str_ends_with({}, {})", recv_c, arg_c)
            }
            StringMethodKind::Contains => {
                let arg_c = self.emit_to_string(&args[0], level);
                format!("krp_str_contains({}, {})", recv_c, arg_c)
            }
            StringMethodKind::Trim => format!("krp_str_trim({})", recv_c),
            StringMethodKind::ToUpper => format!("krp_str_to_upper({})", recv_c),
            StringMethodKind::ToLower => format!("krp_str_to_lower({})", recv_c),
            StringMethodKind::Replace => {
                let from_c = self.emit_to_string(&args[0], level);
                let to_c = self.emit_to_string(&args[1], level);
                format!("krp_str_replace({}, {}, {})", recv_c, from_c, to_c)
            }
            StringMethodKind::IndexOf => {
                let arg_c = self.emit_to_string(&args[0], level);
                self.emit_opt_out(
                    "idx",
                    "int64_t",
                    "KrpOpt_int",
                    "krp_str_index_of_raw",
                    &[recv_c, arg_c],
                    level,
                )
            }
            StringMethodKind::LastIndexOf => {
                let arg_c = self.emit_to_string(&args[0], level);
                self.emit_opt_out(
                    "lidx",
                    "int64_t",
                    "KrpOpt_int",
                    "krp_str_last_index_of_raw",
                    &[recv_c, arg_c],
                    level,
                )
            }
            StringMethodKind::Slice => {
                let start_c = self.emit_expr(&args[0], false, level);
                let end_c = self.emit_expr(&args[1], false, level);
                format!("krp_str_slice({}, {}, {})", recv_c, start_c, end_c)
            }
            StringMethodKind::ByteAt => {
                let arg_c = self.emit_expr(&args[0], false, level);
                self.emit_opt_out(
                    "by",
                    "int64_t",
                    "KrpOpt_int",
                    "krp_str_byte_at_raw",
                    &[recv_c, arg_c],
                    level,
                )
            }
            StringMethodKind::ToBytes => {
                let d = self.next_tmp("sbd");
                let l = self.next_tmp("sbl");
                let c = self.next_tmp("sbc");
                let v = self.next_tmp("sbv");
                self.indent(level);
                writeln!(
                    self.out,
                    "uint8_t* {} = NULL; size_t {} = 0, {} = 0;",
                    d, l, c
                )
                .unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "krp_str_to_bytes_raw({}, &{}, &{}, &{});",
                    recv_c, d, l, c
                )
                .unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "KrpVec_byte {} = ((KrpVec_byte){{ {}, {}, {} }});",
                    v, d, l, c
                )
                .unwrap();
                v
            }
            StringMethodKind::Split => {
                let arg_c = self.emit_to_string(&args[0], level);
                format!("krp_str_split({}, {})", recv_c, arg_c)
            }
            _ => unreachable!(),
        }
    }

    pub(crate) fn emit_vec_method(
        &mut self,
        method: VecMethodKind,
        inner_ty: &Ty,
        ret_ty: &Ty,
        receiver: &TypedExpr,
        args: &[TypedExpr],
        level: usize,
    ) -> String {
        let m = c_mangle_inner(inner_ty);
        let recv_raw = self.emit_expr(receiver, false, level);
        let recv_ptr = if matches!(receiver.ty, Ty::Ref { .. }) {
            recv_raw
        } else if self.is_lvalue_after_borrowed_emit(receiver) {
            format!("(&({}))", recv_raw)
        } else {
            let tmp = self.next_tmp("vec");
            self.indent(level);
            writeln!(
                self.out,
                "{} {} = {};",
                crate::types::c_type(&receiver.ty),
                tmp,
                recv_raw
            )
            .unwrap();
            format!("(&{})", tmp)
        };
        match method {
            VecMethodKind::Push => {
                let a = self.emit_expr(&args[0], true, level);
                format!("krp_vec_{}_push({}, {})", m, recv_ptr, a)
            }
            VecMethodKind::Pop => format!("krp_vec_{}_pop({})", m, recv_ptr),
            VecMethodKind::Get => {
                let a = self.emit_expr(&args[0], false, level);
                format!("krp_vec_{}_get({}, {})", m, recv_ptr, a)
            }
            VecMethodKind::Set => {
                let i = self.emit_expr(&args[0], false, level);
                let v = self.emit_expr(&args[1], true, level);
                format!("krp_vec_{}_set({}, {}, {})", m, recv_ptr, i, v)
            }
            VecMethodKind::First => format!("krp_vec_{}_get({}, 0)", m, recv_ptr),
            VecMethodKind::Last => {
                format!(
                    "krp_vec_{}_get({}, (int64_t)({})->len - 1)",
                    m, recv_ptr, recv_ptr
                )
            }
            VecMethodKind::Remove => {
                let i = self.emit_expr(&args[0], false, level);
                format!("krp_vec_{}_remove({}, {})", m, recv_ptr, i)
            }
            VecMethodKind::Insert => {
                let i = self.emit_expr(&args[0], false, level);
                let v = self.emit_expr(&args[1], true, level);
                format!("krp_vec_{}_insert({}, {}, {})", m, recv_ptr, i, v)
            }
            VecMethodKind::Slice => {
                let s = self.emit_expr(&args[0], false, level);
                let e = self.emit_expr(&args[1], false, level);
                format!("krp_vec_{}_slice({}, {}, {})", m, recv_ptr, s, e)
            }
            VecMethodKind::Contains => {
                let raw_target = self.emit_expr(&args[0], false, level);
                let target = if matches!(args[0].ty, Ty::Ref { .. }) {
                    format!("(*({}))", raw_target)
                } else {
                    raw_target
                };
                let res = self.next_tmp("has");
                let vp = self.next_tmp("vp");
                let idx = self.next_tmp("i");
                self.indent(level);
                writeln!(self.out, "const KrpVec_{}* {} = {};", m, vp, recv_ptr).unwrap();
                self.indent(level);
                writeln!(self.out, "bool {} = false;", res).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "for (size_t {0} = 0; {0} < {1}->len; {0}++) {{",
                    idx, vp
                )
                .unwrap();
                self.indent(level + 1);
                if *inner_ty == Ty::String {
                    writeln!(
                        self.out,
                        "if (krp_str_eq({}->data[{}], {})) {{ {} = true; break; }}",
                        vp, idx, target, res
                    )
                    .unwrap();
                } else {
                    writeln!(
                        self.out,
                        "if ({}->data[{}] == ({})) {{ {} = true; break; }}",
                        vp, idx, target, res
                    )
                    .unwrap();
                }
                self.indent(level);
                writeln!(self.out, "}}").unwrap();
                res
            }
            VecMethodKind::ForEach => {
                let fn_c = self.emit_expr(&args[0], false, level);
                let vp = self.next_tmp("vp");
                let fn_v = self.next_tmp("fn");
                let idx = self.next_tmp("i");
                let elem_arg = self
                    .drop_info
                    .clone_expr(inner_ty, &format!("{}->data[{}]", vp, idx));
                self.indent(level);
                writeln!(self.out, "const KrpVec_{}* {} = {};", m, vp, recv_ptr).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "{} {} = {};",
                    crate::types::c_type(&args[0].ty),
                    fn_v,
                    fn_c
                )
                .unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "for (size_t {0} = 0; {0} < {1}->len; {0}++) {{ {2}.fn({2}.__env, {3}); }}",
                    idx, vp, fn_v, elem_arg
                )
                .unwrap();
                "(void)0".to_string()
            }
            VecMethodKind::Map => {
                let out_inner = match ret_ty {
                    Ty::Vec(u) => (**u).clone(),
                    _ => inner_ty.clone(),
                };
                let out_m = c_mangle_inner(&out_inner);
                let fn_c = self.emit_expr(&args[0], false, level);
                let vp = self.next_tmp("vp");
                let fn_v = self.next_tmp("fn");
                let out_v = self.next_tmp("mapped");
                let idx = self.next_tmp("i");
                let elem_arg = self
                    .drop_info
                    .clone_expr(inner_ty, &format!("{}->data[{}]", vp, idx));
                self.indent(level);
                writeln!(self.out, "const KrpVec_{}* {} = {};", m, vp, recv_ptr).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "{} {} = {};",
                    crate::types::c_type(&args[0].ty),
                    fn_v,
                    fn_c
                )
                .unwrap();
                self.indent(level);
                writeln!(self.out, "KrpVec_{0} {1} = krp_vec_{0}_new();", out_m, out_v).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "krp_vec_{}_reserve(&{}, (int64_t){}->len);",
                    out_m, out_v, vp
                )
                .unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "for (size_t {0} = 0; {0} < {1}->len; {0}++) {{ krp_vec_{2}_push(&{3}, {4}.fn({4}.__env, {5})); }}",
                    idx, vp, out_m, out_v, fn_v, elem_arg
                )
                .unwrap();
                out_v
            }
            VecMethodKind::Filter => {
                let fn_c = self.emit_expr(&args[0], false, level);
                let vp = self.next_tmp("vp");
                let fn_v = self.next_tmp("fn");
                let out_v = self.next_tmp("filt");
                let idx = self.next_tmp("i");
                let pred_arg = self
                    .drop_info
                    .clone_expr(inner_ty, &format!("{}->data[{}]", vp, idx));
                let push_arg = self
                    .drop_info
                    .clone_expr(inner_ty, &format!("{}->data[{}]", vp, idx));
                self.indent(level);
                writeln!(self.out, "const KrpVec_{}* {} = {};", m, vp, recv_ptr).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "{} {} = {};",
                    crate::types::c_type(&args[0].ty),
                    fn_v,
                    fn_c
                )
                .unwrap();
                self.indent(level);
                writeln!(self.out, "KrpVec_{0} {1} = krp_vec_{0}_new();", m, out_v).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "for (size_t {0} = 0; {0} < {1}->len; {0}++) {{ if ({2}.fn({2}.__env, {5})) krp_vec_{3}_push(&{4}, {6}); }}",
                    idx, vp, fn_v, m, out_v, pred_arg, push_arg
                )
                .unwrap();
                out_v
            }
            VecMethodKind::Any => {
                let fn_c = self.emit_expr(&args[0], false, level);
                let vp = self.next_tmp("vp");
                let fn_v = self.next_tmp("fn");
                let res = self.next_tmp("any");
                let idx = self.next_tmp("i");
                let elem_arg = self
                    .drop_info
                    .clone_expr(inner_ty, &format!("{}->data[{}]", vp, idx));
                self.indent(level);
                writeln!(self.out, "const KrpVec_{}* {} = {};", m, vp, recv_ptr).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "{} {} = {};",
                    crate::types::c_type(&args[0].ty),
                    fn_v,
                    fn_c
                )
                .unwrap();
                self.indent(level);
                writeln!(self.out, "bool {} = false;", res).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "for (size_t {0} = 0; {0} < {1}->len; {0}++) {{ if ({2}.fn({2}.__env, {4})) {{ {3} = true; break; }} }}",
                    idx, vp, fn_v, res, elem_arg
                )
                .unwrap();
                res
            }
            VecMethodKind::All => {
                let fn_c = self.emit_expr(&args[0], false, level);
                let vp = self.next_tmp("vp");
                let fn_v = self.next_tmp("fn");
                let res = self.next_tmp("all");
                let idx = self.next_tmp("i");
                let elem_arg = self
                    .drop_info
                    .clone_expr(inner_ty, &format!("{}->data[{}]", vp, idx));
                self.indent(level);
                writeln!(self.out, "const KrpVec_{}* {} = {};", m, vp, recv_ptr).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "{} {} = {};",
                    crate::types::c_type(&args[0].ty),
                    fn_v,
                    fn_c
                )
                .unwrap();
                self.indent(level);
                writeln!(self.out, "bool {} = true;", res).unwrap();
                self.indent(level);
                writeln!(
                    self.out,
                    "for (size_t {0} = 0; {0} < {1}->len; {0}++) {{ if (!{2}.fn({2}.__env, {4})) {{ {3} = false; break; }} }}",
                    idx, vp, fn_v, res, elem_arg
                )
                .unwrap();
                res
            }
            VecMethodKind::Len => format!("((int64_t)({})->len)", recv_ptr),
            VecMethodKind::Capacity => format!("((int64_t)({})->cap)", recv_ptr),
            VecMethodKind::IsEmpty => format!("(({})->len == 0)", recv_ptr),
            VecMethodKind::Clear => format!("krp_vec_{}_clear({})", m, recv_ptr),
            VecMethodKind::Reserve => {
                let a = self.emit_expr(&args[0], false, level);
                format!("krp_vec_{}_reserve({}, {})", m, recv_ptr, a)
            }
            VecMethodKind::Swap => {
                let i = self.emit_expr(&args[0], false, level);
                let j = self.emit_expr(&args[1], false, level);
                format!("krp_vec_{}_swap({}, {}, {})", m, recv_ptr, i, j)
            }
            VecMethodKind::Reverse => format!("krp_vec_{}_reverse({})", m, recv_ptr),
        }
    }

    pub(crate) fn emit_map_method(
        &mut self,
        method: MapMethodKind,
        key_ty: &Ty,
        val_ty: &Ty,
        receiver: &TypedExpr,
        args: &[TypedExpr],
        level: usize,
    ) -> String {
        let m = format!("{}_{}", c_mangle_inner(key_ty), c_mangle_inner(val_ty));
        let recv_raw = self.emit_expr(receiver, false, level);
        let recv_ptr = if matches!(receiver.ty, Ty::Ref { .. }) {
            recv_raw
        } else if self.is_lvalue_after_borrowed_emit(receiver) {
            format!("(&({}))", recv_raw)
        } else {
            let tmp = self.next_tmp("map");
            self.indent(level);
            writeln!(
                self.out,
                "{} {} = {};",
                crate::types::c_type(&receiver.ty),
                tmp,
                recv_raw
            )
            .unwrap();
            format!("(&{})", tmp)
        };
        let emit_borrowed_key = |this: &mut Self, a: &TypedExpr| -> String {
            let raw = this.emit_expr(a, false, level);
            if matches!(a.ty, Ty::Ref { .. }) {
                format!("(*({}))", raw)
            } else {
                raw
            }
        };
        match method {
            MapMethodKind::Put => {
                let k = if matches!(args[0].ty, Ty::Ref { .. }) {
                    let raw = self.emit_expr(&args[0], false, level);
                    self.drop_info.clone_expr(key_ty, &format!("(*({}))", raw))
                } else {
                    self.emit_expr(&args[0], true, level)
                };
                let v = self.emit_expr(&args[1], true, level);
                format!("krp_map_{}_put({}, {}, {})", m, recv_ptr, k, v)
            }
            MapMethodKind::Get => {
                let k = emit_borrowed_key(self, &args[0]);
                format!("krp_map_{}_get({}, {})", m, recv_ptr, k)
            }
            MapMethodKind::ContainsKey => {
                let k = emit_borrowed_key(self, &args[0]);
                format!("krp_map_{}_contains({}, {})", m, recv_ptr, k)
            }
            MapMethodKind::Remove => {
                let k = emit_borrowed_key(self, &args[0]);
                format!("krp_map_{}_remove({}, {})", m, recv_ptr, k)
            }
            MapMethodKind::Len => format!("((int64_t)({})->len)", recv_ptr),
            MapMethodKind::IsEmpty => format!("(({})->len == 0)", recv_ptr),
            MapMethodKind::Clear => format!("krp_map_{}_clear({})", m, recv_ptr),
            MapMethodKind::Keys => format!("krp_map_{}_keys({})", m, recv_ptr),
            MapMethodKind::Values => format!("krp_map_{}_values({})", m, recv_ptr),
        }
    }

    pub(crate) fn emit_set_method(
        &mut self,
        method: SetMethodKind,
        inner_ty: &Ty,
        receiver: &TypedExpr,
        args: &[TypedExpr],
        level: usize,
    ) -> String {
        let m = c_mangle_inner(inner_ty);
        let recv_raw = self.emit_expr(receiver, false, level);
        let recv_ptr = if matches!(receiver.ty, Ty::Ref { .. }) {
            recv_raw
        } else if self.is_lvalue_after_borrowed_emit(receiver) {
            format!("(&({}))", recv_raw)
        } else {
            let tmp = self.next_tmp("set");
            self.indent(level);
            writeln!(
                self.out,
                "{} {} = {};",
                crate::types::c_type(&receiver.ty),
                tmp,
                recv_raw
            )
            .unwrap();
            format!("(&{})", tmp)
        };
        let emit_borrowed_elem = |this: &mut Self, a: &TypedExpr| -> String {
            let raw = this.emit_expr(a, false, level);
            if matches!(a.ty, Ty::Ref { .. }) {
                format!("(*({}))", raw)
            } else {
                raw
            }
        };
        match method {
            SetMethodKind::Insert => {
                let e = if matches!(args[0].ty, Ty::Ref { .. }) {
                    let raw = self.emit_expr(&args[0], false, level);
                    self.drop_info.clone_expr(inner_ty, &format!("(*({}))", raw))
                } else {
                    self.emit_expr(&args[0], true, level)
                };
                format!("krp_set_{}_insert({}, {})", m, recv_ptr, e)
            }
            SetMethodKind::Contains => {
                let e = emit_borrowed_elem(self, &args[0]);
                format!("krp_set_{}_contains({}, {})", m, recv_ptr, e)
            }
            SetMethodKind::Remove => {
                let e = emit_borrowed_elem(self, &args[0]);
                format!("krp_set_{}_remove({}, {})", m, recv_ptr, e)
            }
            SetMethodKind::Len => format!("((int64_t)({})->len)", recv_ptr),
            SetMethodKind::IsEmpty => format!("(({})->len == 0)", recv_ptr),
            SetMethodKind::Clear => format!("krp_set_{}_clear({})", m, recv_ptr),
            SetMethodKind::ToVec => format!("krp_set_{}_to_vec({})", m, recv_ptr),
        }
    }

    pub(crate) fn emit_sys_call(
        &mut self,
        kind: SysCallKind,
        args: &[TypedExpr],
        level: usize,
    ) -> String {
        let mut ac: Vec<String> = Vec::with_capacity(args.len());
        for a in args {
            let raw = self.emit_expr(a, false, level);
            if matches!(a.ty, Ty::Ref { .. }) {
                ac.push(format!("(*({}))", raw));
            } else {
                ac.push(raw);
            }
        }
        match kind {
            SysCallKind::WriteStdout => format!("krp_sys_write_stdout({})", ac[0]),
            SysCallKind::WriteStderr => format!("krp_sys_write_stderr({})", ac[0]),
            SysCallKind::FlushStdout => "krp_sys_flush_stdout()".to_string(),
            SysCallKind::ReadLine => "krp_sys_read_line()".to_string(),
            SysCallKind::FileExists => format!("krp_sys_file_exists({})", ac[0]),
            SysCallKind::WriteFile => format!("krp_sys_write_file({}, {})", ac[0], ac[1]),
            SysCallKind::ReadBytes => self.emit_opt_bytes_out(
                "rb",
                "krp_sys_read_bytes_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::WriteBytes => {
                let tmp = self.next_tmp("wb");
                self.indent(level);
                writeln!(self.out, "KrpVec_byte {} = {};", tmp, ac[1]).unwrap();
                format!("krp_sys_write_bytes({}, {}.data, {}.len)", ac[0], tmp, tmp)
            }
            SysCallKind::StringFromBytes => {
                let tmp = self.next_tmp("sfb");
                self.indent(level);
                writeln!(self.out, "KrpVec_byte {} = {};", tmp, ac[0]).unwrap();
                format!("krp_str_from_bytes({}.data, {}.len)", tmp, tmp)
            }
            SysCallKind::AppendFile => format!("krp_sys_append_file({}, {})", ac[0], ac[1]),
            SysCallKind::DeleteFile => format!("krp_sys_delete_file({})", ac[0]),
            SysCallKind::RenameFile => format!("krp_sys_rename_file({}, {})", ac[0], ac[1]),
            SysCallKind::DirExists => format!("krp_sys_dir_exists({})", ac[0]),
            SysCallKind::CreateDir => format!("krp_sys_create_dir({})", ac[0]),
            SysCallKind::RemoveDir => format!("krp_sys_remove_dir({})", ac[0]),
            SysCallKind::DirOpen => format!("krp_sys_dir_open({})", ac[0]),
            SysCallKind::DirNext => self.emit_opt_out(
                "dn",
                "KrpString",
                "KrpOpt_String",
                "krp_sys_dir_next_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::DirClose => format!("krp_sys_dir_close({})", ac[0]),
            SysCallKind::ArgCount => "krp_sys_arg_count()".to_string(),
            SysCallKind::ArgAt => self.emit_opt_out(
                "arg",
                "KrpString",
                "KrpOpt_String",
                "krp_sys_arg_at_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::CurrentDir => "krp_sys_current_dir()".to_string(),
            SysCallKind::TempDir => "krp_sys_temp_dir()".to_string(),
            SysCallKind::OsName => "krp_sys_os_name()".to_string(),
            SysCallKind::EnvSet => format!("krp_sys_env_set({}, {})", ac[0], ac[1]),
            SysCallKind::EnvRemove => format!("krp_sys_env_remove({})", ac[0]),
            SysCallKind::NowMillis => "krp_sys_now_millis()".to_string(),
            SysCallKind::MonotonicMillis => "krp_sys_monotonic_millis()".to_string(),
            SysCallKind::SleepMillis => format!("krp_sys_sleep_millis({})", ac[0]),
            SysCallKind::ExecStatus => format!("krp_sys_exec_status({})", ac[0]),
            SysCallKind::TcpBind => format!("krp_sys_tcp_bind({}, {})", ac[0], ac[1]),
            SysCallKind::TcpAccept => format!("krp_sys_tcp_accept({})", ac[0]),
            SysCallKind::TcpConnect => format!("krp_sys_tcp_connect({}, {})", ac[0], ac[1]),
            SysCallKind::TcpWrite => format!("((int32_t)krp_sys_tcp_write({}, {}))", ac[0], ac[1]),
            SysCallKind::TcpWriteBytes => {
                let tmp = self.next_tmp("twb");
                self.indent(level);
                writeln!(self.out, "KrpVec_byte {} = {};", tmp, ac[1]).unwrap();
                format!(
                    "((int32_t)krp_sys_tcp_write_bytes({}, {}.data, {}.len))",
                    ac[0], tmp, tmp
                )
            }
            SysCallKind::TcpReadBytes => self.emit_opt_bytes_out(
                "trb",
                "krp_sys_tcp_read_bytes_raw",
                &[ac[0].clone(), ac[1].clone()],
                level,
            ),
            SysCallKind::UdpBind => format!("((int32_t)krp_sys_udp_bind({}, {}))", ac[0], ac[1]),
            SysCallKind::UdpSendTo => format!(
                "((int32_t)krp_sys_udp_send_to({}, {}, {}, {}))",
                ac[0], ac[1], ac[2], ac[3]
            ),
            SysCallKind::UdpSendBytesTo => {
                let tmp = self.next_tmp("usb");
                self.indent(level);
                writeln!(self.out, "KrpVec_byte {} = {};", tmp, ac[3]).unwrap();
                format!(
                    "((int32_t)krp_sys_udp_send_bytes_to({}, {}, {}, {}.data, {}.len))",
                    ac[0], ac[1], ac[2], tmp, tmp
                )
            }
            SysCallKind::UdpRecvBytes => self.emit_opt_bytes_out(
                "urb",
                "krp_sys_udp_recv_bytes_raw",
                &[ac[0].clone(), ac[1].clone()],
                level,
            ),
            SysCallKind::SocketSetNonBlocking => {
                format!("krp_sys_socket_set_nonblocking({}, {})", ac[0], ac[1])
            }
            SysCallKind::SocketLocalPort => {
                format!("((int32_t)krp_sys_socket_local_port({}))", ac[0])
            }
            SysCallKind::SocketClose => format!("krp_sys_socket_close({})", ac[0]),
            SysCallKind::ThreadSpawn => {
                let fn_tmp = self.next_tmp("tfn");
                self.indent(level);
                writeln!(
                    self.out,
                    "{} {} = {};",
                    crate::types::c_type(&args[0].ty),
                    fn_tmp,
                    ac[0]
                )
                .unwrap();
                format!("krp_sys_thread_spawn({0}.fn, {0}.__env)", fn_tmp)
            }
            SysCallKind::ThreadJoin => format!("krp_sys_thread_join({})", ac[0]),
            SysCallKind::ThreadYield => "krp_sys_thread_yield()".to_string(),
            SysCallKind::MutexNew => "krp_sys_mutex_new()".to_string(),
            SysCallKind::MutexLock => format!("krp_sys_mutex_lock({})", ac[0]),
            SysCallKind::MutexUnlock => format!("krp_sys_mutex_unlock({})", ac[0]),
            SysCallKind::MutexFree => format!("krp_sys_mutex_free({})", ac[0]),
            SysCallKind::AtomicNew => format!("krp_sys_atomic_new({})", ac[0]),
            SysCallKind::AtomicLoad => format!("krp_sys_atomic_load({})", ac[0]),
            SysCallKind::AtomicStore => format!("krp_sys_atomic_store({}, {})", ac[0], ac[1]),
            SysCallKind::AtomicFetchAdd => {
                format!("krp_sys_atomic_fetch_add({}, {})", ac[0], ac[1])
            }
            SysCallKind::AtomicFetchSub => {
                format!("krp_sys_atomic_fetch_sub({}, {})", ac[0], ac[1])
            }
            SysCallKind::AtomicCas => {
                format!("krp_sys_atomic_cas({}, {}, {})", ac[0], ac[1], ac[2])
            }
            SysCallKind::AtomicFree => format!("krp_sys_atomic_free({})", ac[0]),
            SysCallKind::ChanNew => "krp_sys_chan_new()".to_string(),
            SysCallKind::ChanSendInt => format!("krp_sys_chan_send_int({}, {})", ac[0], ac[1]),
            SysCallKind::ChanRecvInt => self.emit_opt_out(
                "cri",
                "int64_t",
                "KrpOpt_int",
                "krp_sys_chan_recv_int_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::ChanTryRecvInt => self.emit_opt_out(
                "ctri",
                "int64_t",
                "KrpOpt_int",
                "krp_sys_chan_try_recv_int_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::ChanSendStr => format!("krp_sys_chan_send_str({}, {})", ac[0], ac[1]),
            SysCallKind::ChanRecvStr => self.emit_opt_out(
                "crs",
                "KrpString",
                "KrpOpt_String",
                "krp_sys_chan_recv_str_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::ChanTryRecvStr => self.emit_opt_out(
                "ctrs",
                "KrpString",
                "KrpOpt_String",
                "krp_sys_chan_try_recv_str_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::ChanClose => format!("krp_sys_chan_close({})", ac[0]),
            SysCallKind::ChanLen => format!("krp_sys_chan_len({})", ac[0]),
            SysCallKind::ChanFree => format!("krp_sys_chan_free({})", ac[0]),
            SysCallKind::LiveAllocs => "krp_sys_live_allocs()".to_string(),
            SysCallKind::Exit => format!("krp_sys_exit({})", ac[0]),
            SysCallKind::FileSize => self.emit_opt_out(
                "fsz",
                "int64_t",
                "KrpOpt_long",
                "krp_sys_file_size_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::ParseInt => self.emit_opt_out(
                "pi",
                "int64_t",
                "KrpOpt_int",
                "krp_sys_parse_int_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::ParseDouble => self.emit_opt_out(
                "pd",
                "double",
                "KrpOpt_double",
                "krp_sys_parse_double_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::ReadFile => self.emit_opt_out(
                "rf",
                "KrpString",
                "KrpOpt_String",
                "krp_sys_read_file_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::EnvGet => self.emit_opt_out(
                "env",
                "KrpString",
                "KrpOpt_String",
                "krp_sys_env_get_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::ExecOutput => self.emit_opt_out(
                "eo",
                "KrpString",
                "KrpOpt_String",
                "krp_sys_exec_output_raw",
                &[ac[0].clone()],
                level,
            ),
            SysCallKind::TcpRead => self.emit_opt_out(
                "tr",
                "KrpString",
                "KrpOpt_String",
                "krp_sys_tcp_read_raw",
                &[ac[0].clone(), ac[1].clone()],
                level,
            ),
            SysCallKind::UdpRecv => self.emit_opt_out(
                "ur",
                "KrpString",
                "KrpOpt_String",
                "krp_sys_udp_recv_raw",
                &[ac[0].clone(), ac[1].clone()],
                level,
            ),
        }
    }
}
