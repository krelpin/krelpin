use crate::drop_glue::DropInfo;
use crate::prelude::emit_c_prelude;
use crate::types::{
    c_mangle_inner, c_result_type, c_type, collect_fn_types, collect_map_types,
    collect_nullable_types, collect_result_types, collect_set_types, collect_vec_types,
};
use krelpin_ast::MethodKind;
use krelpin_mir::{
    mangle_method, MirBlock, MirClass, MirEnum, MirFunction, MirProgram, MirReceiver, MirStmt,
};
use krelpin_sema::{Ty, VariantPayload};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

pub fn emit_c(prog: &MirProgram) -> String {
    let drop_info = DropInfo::analyze(prog);
    let mut emitter = CEmitter {
        prog,
        drop_info,
        out: String::new(),
        tmp_counter: 0,
        current_ret_ty: Ty::Void,
        current_throws_ty: None,
        catch_stack: Vec::new(),
        drop_scopes: Vec::new(),
        try_drop_depths: Vec::new(),
        loop_drop_depths: Vec::new(),
        finally_stack: Vec::new(),
    };
    emitter.emit_program();
    emitter.out
}

#[derive(Debug, Clone)]
pub(crate) struct CatchCtx {
    pub(crate) label: String,
    pub(crate) err_var: String,
    pub(crate) caught_flag: String,
}

#[derive(Debug, Clone)]
pub(crate) struct DropEntry {
    pub(crate) var_name: String,
    pub(crate) ty: Ty,
    pub(crate) flag_name: String,
    pub(crate) fields_only: bool,
}

pub(crate) struct CEmitter<'a> {
    pub(crate) prog: &'a MirProgram,
    pub(crate) drop_info: DropInfo,
    pub(crate) out: String,
    pub(crate) tmp_counter: usize,
    pub(crate) current_ret_ty: Ty,
    pub(crate) current_throws_ty: Option<Ty>,
    pub(crate) catch_stack: Vec<CatchCtx>,
    pub(crate) drop_scopes: Vec<Vec<DropEntry>>,
    pub(crate) try_drop_depths: Vec<usize>,
    pub(crate) loop_drop_depths: Vec<usize>,
    pub(crate) finally_stack: Vec<MirBlock>,
}

impl<'a> CEmitter<'a> {
    pub(crate) fn next_tmp(&mut self, prefix: &str) -> String {
        let id = self.tmp_counter;
        self.tmp_counter += 1;
        format!("__krp_{}_{}", prefix, id)
    }

    pub(crate) fn indent(&mut self, level: usize) {
        for _ in 0..level {
            self.out.push_str("    ");
        }
    }

    fn emit_program(&mut self) {
        emit_c_prelude(&mut self.out);
        self.emit_extern_prototypes();

        self.emit_forward_decls();
        self.emit_vec_struct_decls(false);
        self.emit_nullable_typedefs(true);
        self.emit_map_struct_decls(false);
        self.emit_set_struct_decls(false);
        self.emit_fn_typedefs(false);
        self.emit_types_topo();
        self.emit_nullable_typedefs(false);
        self.emit_fn_typedefs(true);
        self.emit_map_struct_decls(true);
        self.emit_set_struct_decls(true);
        self.emit_vec_struct_decls(true);
        self.emit_result_typedefs();
        self.emit_interface_typedefs();
        self.drop_info.emit_drop_glue_decls(self.prog, &mut self.out);
        self.emit_vec_helpers();
        self.emit_map_helpers();
        self.emit_set_helpers();
        self.emit_static_fields();
        self.emit_function_prototypes();
        self.drop_info.emit_drop_glue_defs(self.prog, &mut self.out);
        self.emit_lambdas();
        self.emit_function_definitions();
        self.emit_vtables();
        self.emit_static_init_fn();
        self.emit_entry_point();
    }

    fn emit_extern_prototypes(&mut self) {
        if self.prog.extern_fns.is_empty() {
            return;
        }
        self.out.push_str("\n/* === Extern FFI Declarations === */\n");
        let mut seen = std::collections::BTreeSet::new();
        for ext in &self.prog.extern_fns {
            if !seen.insert(ext.c_symbol.clone()) {
                continue;
            }
            let ret_c = c_extern_ret_type(&ext.ret_ty);
            let params_c: Vec<String> = if ext.params.is_empty() {
                vec!["void".to_string()]
            } else {
                ext.params
                    .iter()
                    .map(|(_, t)| c_extern_param_type(t))
                    .collect()
            };
            writeln!(
                self.out,
                "extern {} {}({});",
                ret_c,
                ext.c_symbol,
                params_c.join(", ")
            )
            .unwrap();
        }
    }

    fn emit_fn_typedefs(&mut self, late_only: bool) {
        let fns = collect_fn_types(self.prog);
        let filtered: Vec<_> = fns
            .into_iter()
            .filter(|(_, params, ret)| {
                let needs_late = |t: &Ty| {
                    matches!(t, Ty::Nullable(inner) if !inner.is_primitive_scalar())
                        || matches!(t, Ty::Dyn(_))
                };
                let is_late = params.iter().any(needs_late) || needs_late(ret);
                is_late == late_only
            })
            .collect();
        if filtered.is_empty() {
            return;
        }
        self.out.push_str("\n/* === Function Types === */\n");
        for (mangled, params, ret) in &filtered {
            let mut c_params = vec!["void*".to_string()];
            for p in params {
                c_params.push(c_type(p));
            }
            writeln!(
                self.out,
                "typedef struct {{ {} (*fn)({}); void* __env; }} KrpFn_{};",
                c_type(ret),
                c_params.join(", "),
                mangled
            )
            .unwrap();
        }
    }

    fn emit_lambdas(&mut self) {
        if self.prog.lambdas.is_empty() {
            return;
        }
        self.out.push_str("\n/* === Lambdas === */\n");
        for lam in &self.prog.lambdas {
            if !lam.captures.is_empty() {
                writeln!(self.out, "typedef struct {{").unwrap();
                for (cname, cty) in &lam.captures {
                    writeln!(self.out, "    {} {};", c_type(cty), cname).unwrap();
                }
                writeln!(self.out, "}} KrpEnv_{};", lam.symbol).unwrap();
            }
            let mut c_params = vec!["void* __raw_env".to_string()];
            for (pname, pty) in &lam.params {
                c_params.push(format!("{} {}", c_type(pty), pname));
            }
            writeln!(
                self.out,
                "static {} {}({}) {{",
                c_type(&lam.ret_ty),
                lam.symbol,
                c_params.join(", ")
            )
            .unwrap();
            if lam.captures.is_empty() {
                writeln!(self.out, "    (void)__raw_env;").unwrap();
            } else {
                writeln!(
                    self.out,
                    "    KrpEnv_{0}* __env = (KrpEnv_{0}*)__raw_env;",
                    lam.symbol
                )
                .unwrap();
                for (cname, cty) in &lam.captures {
                    writeln!(self.out, "    {} {} = __env->{};", c_type(cty), cname, cname)
                        .unwrap();
                }
            }
            self.current_ret_ty = lam.ret_ty.clone();
            self.current_throws_ty = None;
            self.catch_stack.clear();
            self.drop_scopes.clear();
            self.try_drop_depths.clear();
            self.loop_drop_depths.clear();
            self.finally_stack.clear();

            self.drop_scopes.push(Vec::new());
            for (pname, pty) in &lam.params {
                self.register_droppable(pname, pty, false, 1);
            }
            self.emit_block_stmts(&lam.body, 1);
            if !block_terminates(&lam.body) {
                self.emit_drops_from(0, 1);
            }
            self.drop_scopes.pop();
            writeln!(self.out, "}}\n").unwrap();
        }
    }

    fn emit_static_fields(&mut self) {
        if self.prog.static_fields.is_empty() {
            return;
        }
        self.out.push_str("/* === Static Fields === */\n");
        for sf in &self.prog.static_fields {
            writeln!(
                self.out,
                "static {} Krp_static_{}_{};",
                c_type(&sf.ty),
                sf.class_name,
                sf.name
            )
            .unwrap();
        }
        self.out.push('\n');
    }

    fn emit_static_init_fn(&mut self) {
        self.out.push_str("static void __krp_init_statics(void) {\n");
        self.current_ret_ty = Ty::Void;
        self.current_throws_ty = None;
        self.catch_stack.clear();
        self.drop_scopes.clear();
        self.try_drop_depths.clear();
        self.loop_drop_depths.clear();
        self.finally_stack.clear();
        for sf in &self.prog.static_fields {
            self.drop_scopes.push(Vec::new());
            let val_c = self.emit_expr(&sf.init, true, 1);
            writeln!(
                self.out,
                "    Krp_static_{}_{} = {};",
                sf.class_name, sf.name, val_c
            )
            .unwrap();
            self.emit_top_scope_drops(1);
            self.drop_scopes.pop();
        }
        self.out.push_str("}\n");
    }

    fn emit_forward_decls(&mut self) {
        self.out.push_str("\n/* === Forward Declarations === */\n");
        for c in &self.prog.classes {
            writeln!(self.out, "typedef struct Krp_{0} Krp_{0};", c.name).unwrap();
        }
        for e in &self.prog.enums {
            writeln!(self.out, "typedef struct Krp_{0} Krp_{0};", e.name).unwrap();
        }
    }

    fn emit_vec_struct_decls(&mut self, late_only: bool) {
        let vecs = collect_vec_types(self.prog);
        let filtered: Vec<_> = vecs
            .into_iter()
            .filter(|(_, inner)| {
                let is_late = matches!(
                    inner,
                    Ty::Nullable(_) | Ty::Map(_, _) | Ty::Set(_) | Ty::Fn { .. }
                );
                is_late == late_only
            })
            .collect();
        if filtered.is_empty() {
            return;
        }
        self.out.push_str("\n/* === Vec Struct Declarations === */\n");
        for (mangled, inner) in &filtered {
            writeln!(
                self.out,
                "typedef struct {{ {}* data; size_t len; size_t cap; }} KrpVec_{};",
                c_type(inner),
                mangled
            )
            .unwrap();
        }
    }

    fn emit_map_struct_decls(&mut self, late_only: bool) {
        let maps = collect_map_types(self.prog);
        let filtered: Vec<_> = maps
            .into_iter()
            .filter(|(_, k, v)| {
                let is_late = matches!(k, Ty::Nullable(_) | Ty::Fn { .. })
                    || matches!(v, Ty::Nullable(_) | Ty::Fn { .. });
                is_late == late_only
            })
            .collect();
        if filtered.is_empty() {
            return;
        }
        self.out.push_str("\n/* === HashMap Struct Declarations === */\n");
        for (mangled, k_ty, v_ty) in &filtered {
            writeln!(
                self.out,
                "typedef struct {{ uint8_t* states; {}* keys; {}* vals; size_t len; size_t cap; }} KrpMap_{};",
                c_type(k_ty),
                c_type(v_ty),
                mangled
            )
            .unwrap();
        }
    }

    fn emit_set_struct_decls(&mut self, late_only: bool) {
        let sets = collect_set_types(self.prog);
        let filtered: Vec<_> = sets
            .into_iter()
            .filter(|(_, inner)| {
                let is_late = matches!(inner, Ty::Nullable(_) | Ty::Fn { .. });
                is_late == late_only
            })
            .collect();
        if filtered.is_empty() {
            return;
        }
        self.out.push_str("\n/* === HashSet Struct Declarations === */\n");
        for (mangled, inner) in &filtered {
            writeln!(
                self.out,
                "typedef struct {{ uint8_t* states; {}* elems; size_t len; size_t cap; }} KrpSet_{};",
                c_type(inner),
                mangled
            )
            .unwrap();
        }
    }

    fn emit_nullable_typedefs(&mut self, primitives_only: bool) {
        let nullables = collect_nullable_types(self.prog);
        let filtered: Vec<_> = nullables
            .into_iter()
            .filter(|(_, inner)| {
                let is_prim = inner.is_primitive_scalar();
                is_prim == primitives_only
            })
            .collect();
        if filtered.is_empty() {
            return;
        }
        self.out.push_str("\n/* === Nullable Types === */\n");
        for (mangled, inner) in &filtered {
            writeln!(
                self.out,
                "typedef struct {{ bool has_value; {} value; }} KrpOpt_{};",
                c_type(inner),
                mangled
            )
            .unwrap();
        }
    }

    fn emit_vec_helpers(&mut self) {
        let vecs = collect_vec_types(self.prog);
        if vecs.is_empty() {
            return;
        }
        self.out.push_str("\n/* === Vec Helpers === */\n");
        for (mangled, inner) in &vecs {
            let elem_c = c_type(inner);
            let opt_c = c_type(&Ty::Nullable(Box::new(inner.clone())));
            let is_box = matches!(inner, Ty::Box(_));
            let none_expr = if is_box {
                "NULL".to_string()
            } else {
                format!("(({}){{ .has_value = false }})", opt_c)
            };
            let cloned_get = self.drop_info.clone_expr(inner, "v->data[idx]");
            let some_expr = if is_box {
                cloned_get
            } else {
                format!("(({}){{ .has_value = true, .value = {} }})", opt_c, cloned_get)
            };
            let some_pop = if is_box {
                "v->data[v->len]".to_string()
            } else {
                format!(
                    "(({}){{ .has_value = true, .value = v->data[v->len] }})",
                    opt_c
                )
            };
            let some_removed = if is_box {
                "removed".to_string()
            } else {
                format!("(({}){{ .has_value = true, .value = removed }})", opt_c)
            };
            let drop_val_oob = self
                .drop_info
                .drop_call(inner, "&val")
                .map(|c| format!("{}; ", c))
                .unwrap_or_default();
            let drop_old_set = self
                .drop_info
                .drop_call(inner, "&v->data[idx]")
                .map(|c| format!("{}; ", c))
                .unwrap_or_default();
            let clear_loop = self
                .drop_info
                .drop_call(inner, "&v->data[i]")
                .map(|c| format!("for (size_t i = 0; i < v->len; i++) {{ {}; }} ", c))
                .unwrap_or_default();
            let slice_elem = self.drop_info.clone_expr(inner, "v->data[k]");

            writeln!(
                self.out,
                "static inline KrpVec_{1} krp_vec_{1}_new(void) {{ return (KrpVec_{1}){{ NULL, 0, 0 }}; }}\n\
                 static inline void krp_vec_{1}_reserve(KrpVec_{1}* v, int64_t add) {{\n\
                     if (add <= 0) return;\n\
                     size_t need = v->len + (size_t)add;\n\
                     if (v->cap >= need) return;\n\
                     size_t ncap = v->cap == 0 ? 8 : v->cap * 2;\n\
                     while (ncap < need) ncap *= 2;\n\
                     v->data = ({0}*)krp_realloc(v->data, ncap * sizeof({0}));\n\
                     v->cap = ncap;\n\
                 }}\n\
                 static inline void krp_vec_{1}_push(KrpVec_{1}* v, {0} val) {{\n\
                     krp_vec_{1}_reserve(v, 1);\n\
                     v->data[v->len++] = val;\n\
                 }}\n\
                 static inline {2} krp_vec_{1}_pop(KrpVec_{1}* v) {{\n\
                     if (v->len == 0) return {3};\n\
                     v->len--;\n\
                     return {5};\n\
                 }}\n\
                 static inline {2} krp_vec_{1}_get(const KrpVec_{1}* v, int64_t idx) {{\n\
                     if (idx < 0 || (size_t)idx >= v->len) return {3};\n\
                     return {4};\n\
                 }}\n\
                 static inline bool krp_vec_{1}_set(KrpVec_{1}* v, int64_t idx, {0} val) {{\n\
                     if (idx < 0 || (size_t)idx >= v->len) {{ {7}return false; }}\n\
                     {8}v->data[idx] = val;\n\
                     return true;\n\
                 }}\n\
                 static inline void krp_vec_{1}_swap(KrpVec_{1}* v, int64_t i, int64_t j) {{\n\
                     if (i < 0 || j < 0 || (size_t)i >= v->len || (size_t)j >= v->len) return;\n\
                     {0} tmp = v->data[i]; v->data[i] = v->data[j]; v->data[j] = tmp;\n\
                 }}\n\
                 static inline void krp_vec_{1}_reverse(KrpVec_{1}* v) {{\n\
                     size_t l = 0, r = v->len;\n\
                     while (l + 1 < r) {{ {0} tmp = v->data[l]; v->data[l] = v->data[r - 1]; v->data[r - 1] = tmp; l++; r--; }}\n\
                 }}\n\
                 static inline {0} krp_vec_{1}_index(const KrpVec_{1}* v, int64_t idx) {{\n\
                     if (idx < 0 || (size_t)idx >= v->len) krp_exception(\"Vec index out of bounds\");\n\
                     return v->data[idx];\n\
                 }}\n\
                 static inline {0}* krp_vec_{1}_index_ptr(KrpVec_{1}* v, int64_t idx) {{\n\
                     if (idx < 0 || (size_t)idx >= v->len) krp_exception(\"Vec index out of bounds\");\n\
                     return &v->data[idx];\n\
                 }}\n\
                 static inline const {0}* krp_vec_{1}_index_cptr(const KrpVec_{1}* v, int64_t idx) {{\n\
                     if (idx < 0 || (size_t)idx >= v->len) krp_exception(\"Vec index out of bounds\");\n\
                     return &v->data[idx];\n\
                 }}\n\
                 static inline {2} krp_vec_{1}_remove(KrpVec_{1}* v, int64_t idx) {{\n\
                     if (idx < 0 || (size_t)idx >= v->len) return {3};\n\
                     {0} removed = v->data[idx];\n\
                     for (size_t k = (size_t)idx; k + 1 < v->len; k++) v->data[k] = v->data[k + 1];\n\
                     v->len--;\n\
                     return {6};\n\
                 }}\n\
                 static inline void krp_vec_{1}_insert(KrpVec_{1}* v, int64_t idx, {0} val) {{\n\
                     if (idx < 0) idx = 0;\n\
                     if ((size_t)idx > v->len) idx = (int64_t)v->len;\n\
                     krp_vec_{1}_reserve(v, 1);\n\
                     for (size_t k = v->len; k > (size_t)idx; k--) v->data[k] = v->data[k - 1];\n\
                     v->data[idx] = val;\n\
                     v->len++;\n\
                 }}\n\
                 static inline KrpVec_{1} krp_vec_{1}_slice(const KrpVec_{1}* v, int64_t start, int64_t end) {{\n\
                     KrpVec_{1} out = krp_vec_{1}_new();\n\
                     if (start < 0) start = 0;\n\
                     if (end < 0) end = 0;\n\
                     if ((size_t)start > v->len) start = (int64_t)v->len;\n\
                     if ((size_t)end > v->len) end = (int64_t)v->len;\n\
                     if (end <= start) return out;\n\
                     krp_vec_{1}_reserve(&out, end - start);\n\
                     for (int64_t k = start; k < end; k++) krp_vec_{1}_push(&out, {10});\n\
                     return out;\n\
                 }}\n\
                 static inline void krp_vec_{1}_clear(KrpVec_{1}* v) {{ {9}v->len = 0; }}",
                elem_c,
                mangled,
                opt_c,
                none_expr,
                some_expr,
                some_pop,
                some_removed,
                drop_val_oob,
                drop_old_set,
                clear_loop,
                slice_elem
            )
            .unwrap();

            if *inner == Ty::String {
                self.out.push_str(
                    "static inline KrpVec_String krp_str_split(KrpString s, KrpString delim) {\n\
                         KrpVec_String out = krp_vec_String_new();\n\
                         if (delim.len == 0) { krp_vec_String_push(&out, krp_str_clone(s)); return out; }\n\
                         size_t start = 0;\n\
                         for (size_t i = 0; i + delim.len <= s.len; ) {\n\
                             KrpString win = (KrpString){ s.data + i, delim.len, 0 };\n\
                             if (krp_str_eq(win, delim)) {\n\
                                 krp_vec_String_push(&out, krp_str_slice(s, (int64_t)start, (int64_t)i));\n\
                                 i += delim.len;\n\
                                 start = i;\n\
                             } else {\n\
                                 i++;\n\
                             }\n\
                         }\n\
                         krp_vec_String_push(&out, krp_str_slice(s, (int64_t)start, (int64_t)s.len));\n\
                         return out;\n\
                     }\n",
                );
            }
        }
    }

    fn emit_map_helpers(&mut self) {
        let maps = collect_map_types(self.prog);
        if maps.is_empty() {
            return;
        }
        self.out.push_str("\n/* === HashMap Helpers === */\n");
        for (mangled, k_ty, v_ty) in &maps {
            let kc = c_type(k_ty);
            let vc = c_type(v_ty);
            let km = c_mangle_inner(k_ty);
            let vm = c_mangle_inner(v_ty);
            let opt_v = c_type(&Ty::Nullable(Box::new(v_ty.clone())));
            let is_box_v = matches!(v_ty, Ty::Box(_));
            let none_v = if is_box_v {
                "NULL".to_string()
            } else {
                format!("(({}){{ .has_value = false }})", opt_v)
            };
            let wrap_v = |expr: &str| {
                if is_box_v {
                    expr.to_string()
                } else {
                    format!("(({}){{ .has_value = true, .value = {} }})", opt_v, expr)
                }
            };
            let get_val = wrap_v(&self.drop_info.clone_expr(v_ty, "m->vals[idx]"));
            let remove_val = wrap_v("removed_v");
            let drop_dup_k = self
                .drop_info
                .drop_call(k_ty, "&k")
                .map(|c| format!("{}; ", c))
                .unwrap_or_default();
            let drop_old_v = self
                .drop_info
                .drop_call(v_ty, "&m->vals[idx]")
                .map(|c| format!("{}; ", c))
                .unwrap_or_default();
            let drop_rem_k = self
                .drop_info
                .drop_call(k_ty, "&m->keys[idx]")
                .map(|c| format!("{}; ", c))
                .unwrap_or_default();
            let clear_drop = {
                let kd = self.drop_info.drop_call(k_ty, "&m->keys[i]");
                let vd = self.drop_info.drop_call(v_ty, "&m->vals[i]");
                if kd.is_some() || vd.is_some() {
                    let mut body = String::new();
                    if let Some(c) = kd {
                        body.push_str(&format!("{}; ", c));
                    }
                    if let Some(c) = vd {
                        body.push_str(&format!("{}; ", c));
                    }
                    format!(
                        "for (size_t i = 0; i < m->cap; i++) {{ if (m->states && m->states[i] == 1) {{ {} }} }} ",
                        body
                    )
                } else {
                    String::new()
                }
            };
            let clone_k = self.drop_info.clone_expr(k_ty, "m->keys[i]");
            let clone_v = self.drop_info.clone_expr(v_ty, "m->vals[i]");
            let hash_expr = c_hash_expr(k_ty, "k");
            let eq_expr = c_eq_expr(k_ty, "a", "b");

            writeln!(
                self.out,
                "static inline uint64_t krp_map_{2}_hash({0} k) {{ return {3}; }}\n\
                 static inline bool krp_map_{2}_eq({0} a, {0} b) {{ return {4}; }}\n\
                 static inline KrpMap_{2} krp_map_{2}_new(void) {{ return (KrpMap_{2}){{ NULL, NULL, NULL, 0, 0 }}; }}\n\
                 static inline void krp_map_{2}_grow(KrpMap_{2}* m, size_t ncap) {{\n\
                     uint8_t* nst = (uint8_t*)krp_alloc(ncap);\n\
                     krp_memset(nst, 0, ncap);\n\
                     {0}* nks = ({0}*)krp_alloc(ncap * sizeof({0}));\n\
                     {1}* nvs = ({1}*)krp_alloc(ncap * sizeof({1}));\n\
                     size_t mask = ncap - 1;\n\
                     for (size_t i = 0; i < m->cap; i++) {{\n\
                         if (m->states[i] == 1) {{\n\
                             size_t idx = (size_t)(krp_map_{2}_hash(m->keys[i]) & mask);\n\
                             while (nst[idx] == 1) idx = (idx + 1) & mask;\n\
                             nst[idx] = 1; nks[idx] = m->keys[i]; nvs[idx] = m->vals[i];\n\
                         }}\n\
                     }}\n\
                     krp_free(m->states); krp_free(m->keys); krp_free(m->vals);\n\
                     m->states = nst; m->keys = nks; m->vals = nvs; m->cap = ncap;\n\
                 }}\n\
                 static inline bool krp_map_{2}_put(KrpMap_{2}* m, {0} k, {1} v) {{\n\
                     if (m->cap == 0 || (m->len + 1) * 10 >= m->cap * 7) krp_map_{2}_grow(m, m->cap == 0 ? 16 : m->cap * 2);\n\
                     size_t mask = m->cap - 1;\n\
                     size_t idx = (size_t)(krp_map_{2}_hash(k) & mask);\n\
                     size_t first_tomb = m->cap;\n\
                     for (size_t step = 0; step < m->cap; step++) {{\n\
                         uint8_t st = m->states[idx];\n\
                         if (st == 0) {{\n\
                             size_t dst = first_tomb < m->cap ? first_tomb : idx;\n\
                             m->states[dst] = 1; m->keys[dst] = k; m->vals[dst] = v; m->len++;\n\
                             return true;\n\
                         }} else if (st == 1 && krp_map_{2}_eq(m->keys[idx], k)) {{\n\
                             {10}{11}m->vals[idx] = v; return false;\n\
                         }} else if (st == 2 && first_tomb == m->cap) {{ first_tomb = idx; }}\n\
                         idx = (idx + 1) & mask;\n\
                     }}\n\
                     if (first_tomb < m->cap) {{ m->states[first_tomb] = 1; m->keys[first_tomb] = k; m->vals[first_tomb] = v; m->len++; }}\n\
                     return true;\n\
                 }}\n\
                 static inline {5} krp_map_{2}_get(const KrpMap_{2}* m, {0} k) {{\n\
                     if (m->cap == 0) return {6};\n\
                     size_t mask = m->cap - 1;\n\
                     size_t idx = (size_t)(krp_map_{2}_hash(k) & mask);\n\
                     for (size_t step = 0; step < m->cap; step++) {{\n\
                         uint8_t st = m->states[idx];\n\
                         if (st == 0) return {6};\n\
                         if (st == 1 && krp_map_{2}_eq(m->keys[idx], k)) return {7};\n\
                         idx = (idx + 1) & mask;\n\
                     }}\n\
                     return {6};\n\
                 }}\n\
                 static inline bool krp_map_{2}_contains(const KrpMap_{2}* m, {0} k) {{\n\
                     if (m->cap == 0) return false;\n\
                     size_t mask = m->cap - 1;\n\
                     size_t idx = (size_t)(krp_map_{2}_hash(k) & mask);\n\
                     for (size_t step = 0; step < m->cap; step++) {{\n\
                         uint8_t st = m->states[idx];\n\
                         if (st == 0) return false;\n\
                         if (st == 1 && krp_map_{2}_eq(m->keys[idx], k)) return true;\n\
                         idx = (idx + 1) & mask;\n\
                     }}\n\
                     return false;\n\
                 }}\n\
                 static inline {5} krp_map_{2}_remove(KrpMap_{2}* m, {0} k) {{\n\
                     if (m->cap == 0) return {6};\n\
                     size_t mask = m->cap - 1;\n\
                     size_t idx = (size_t)(krp_map_{2}_hash(k) & mask);\n\
                     for (size_t step = 0; step < m->cap; step++) {{\n\
                         uint8_t st = m->states[idx];\n\
                         if (st == 0) return {6};\n\
                         if (st == 1 && krp_map_{2}_eq(m->keys[idx], k)) {{\n\
                             {1} removed_v = m->vals[idx];\n\
                             {12}m->states[idx] = 2; m->len--;\n\
                             return {13};\n\
                         }}\n\
                         idx = (idx + 1) & mask;\n\
                     }}\n\
                     return {6};\n\
                 }}\n\
                 static inline void krp_map_{2}_clear(KrpMap_{2}* m) {{ {14}if (m->cap > 0) krp_memset(m->states, 0, m->cap); m->len = 0; }}\n\
                 static inline KrpVec_{8} krp_map_{2}_keys(const KrpMap_{2}* m) {{\n\
                     KrpVec_{8} out = krp_vec_{8}_new();\n\
                     for (size_t i = 0; i < m->cap; i++) {{ if (m->states[i] == 1) krp_vec_{8}_push(&out, {15}); }}\n\
                     return out;\n\
                 }}\n\
                 static inline KrpVec_{9} krp_map_{2}_values(const KrpMap_{2}* m) {{\n\
                     KrpVec_{9} out = krp_vec_{9}_new();\n\
                     for (size_t i = 0; i < m->cap; i++) {{ if (m->states[i] == 1) krp_vec_{9}_push(&out, {16}); }}\n\
                     return out;\n\
                 }}",
                kc,
                vc,
                mangled,
                hash_expr,
                eq_expr,
                opt_v,
                none_v,
                get_val,
                km,
                vm,
                drop_old_v,
                drop_dup_k,
                drop_rem_k,
                remove_val,
                clear_drop,
                clone_k,
                clone_v
            )
            .unwrap();
        }
    }

    fn emit_set_helpers(&mut self) {
        let sets = collect_set_types(self.prog);
        if sets.is_empty() {
            return;
        }
        self.out.push_str("\n/* === HashSet Helpers === */\n");
        for (mangled, inner) in &sets {
            let ec = c_type(inner);
            let hash_expr = c_hash_expr(inner, "k");
            let eq_expr = c_eq_expr(inner, "a", "b");
            let drop_dup = self
                .drop_info
                .drop_call(inner, "&k")
                .map(|c| format!("{}; ", c))
                .unwrap_or_default();
            let drop_rem = self
                .drop_info
                .drop_call(inner, "&s->elems[idx]")
                .map(|c| format!("{}; ", c))
                .unwrap_or_default();
            let clear_drop = self
                .drop_info
                .drop_call(inner, "&s->elems[i]")
                .map(|c| {
                    format!(
                        "for (size_t i = 0; i < s->cap; i++) {{ if (s->states && s->states[i] == 1) {{ {}; }} }} ",
                        c
                    )
                })
                .unwrap_or_default();
            let clone_e = self.drop_info.clone_expr(inner, "s->elems[i]");

            writeln!(
                self.out,
                "static inline uint64_t krp_set_{1}_hash({0} k) {{ return {2}; }}\n\
                 static inline bool krp_set_{1}_eq({0} a, {0} b) {{ return {3}; }}\n\
                 static inline KrpSet_{1} krp_set_{1}_new(void) {{ return (KrpSet_{1}){{ NULL, NULL, 0, 0 }}; }}\n\
                 static inline void krp_set_{1}_grow(KrpSet_{1}* s, size_t ncap) {{\n\
                     uint8_t* nst = (uint8_t*)krp_alloc(ncap);\n\
                     krp_memset(nst, 0, ncap);\n\
                     {0}* nel = ({0}*)krp_alloc(ncap * sizeof({0}));\n\
                     size_t mask = ncap - 1;\n\
                     for (size_t i = 0; i < s->cap; i++) {{\n\
                         if (s->states[i] == 1) {{\n\
                             size_t idx = (size_t)(krp_set_{1}_hash(s->elems[i]) & mask);\n\
                             while (nst[idx] == 1) idx = (idx + 1) & mask;\n\
                             nst[idx] = 1; nel[idx] = s->elems[i];\n\
                         }}\n\
                     }}\n\
                     krp_free(s->states); krp_free(s->elems);\n\
                     s->states = nst; s->elems = nel; s->cap = ncap;\n\
                 }}\n\
                 static inline bool krp_set_{1}_insert(KrpSet_{1}* s, {0} k) {{\n\
                     if (s->cap == 0 || (s->len + 1) * 10 >= s->cap * 7) krp_set_{1}_grow(s, s->cap == 0 ? 16 : s->cap * 2);\n\
                     size_t mask = s->cap - 1;\n\
                     size_t idx = (size_t)(krp_set_{1}_hash(k) & mask);\n\
                     size_t first_tomb = s->cap;\n\
                     for (size_t step = 0; step < s->cap; step++) {{\n\
                         uint8_t st = s->states[idx];\n\
                         if (st == 0) {{\n\
                             size_t dst = first_tomb < s->cap ? first_tomb : idx;\n\
                             s->states[dst] = 1; s->elems[dst] = k; s->len++;\n\
                             return true;\n\
                         }} else if (st == 1 && krp_set_{1}_eq(s->elems[idx], k)) {{ {4}return false; }}\n\
                         else if (st == 2 && first_tomb == s->cap) {{ first_tomb = idx; }}\n\
                         idx = (idx + 1) & mask;\n\
                     }}\n\
                     if (first_tomb < s->cap) {{ s->states[first_tomb] = 1; s->elems[first_tomb] = k; s->len++; return true; }}\n\
                     {4}return false;\n\
                 }}\n\
                 static inline bool krp_set_{1}_contains(const KrpSet_{1}* s, {0} k) {{\n\
                     if (s->cap == 0) return false;\n\
                     size_t mask = s->cap - 1;\n\
                     size_t idx = (size_t)(krp_set_{1}_hash(k) & mask);\n\
                     for (size_t step = 0; step < s->cap; step++) {{\n\
                         uint8_t st = s->states[idx];\n\
                         if (st == 0) return false;\n\
                         if (st == 1 && krp_set_{1}_eq(s->elems[idx], k)) return true;\n\
                         idx = (idx + 1) & mask;\n\
                     }}\n\
                     return false;\n\
                 }}\n\
                 static inline bool krp_set_{1}_remove(KrpSet_{1}* s, {0} k) {{\n\
                     if (s->cap == 0) return false;\n\
                     size_t mask = s->cap - 1;\n\
                     size_t idx = (size_t)(krp_set_{1}_hash(k) & mask);\n\
                     for (size_t step = 0; step < s->cap; step++) {{\n\
                         uint8_t st = s->states[idx];\n\
                         if (st == 0) return false;\n\
                         if (st == 1 && krp_set_{1}_eq(s->elems[idx], k)) {{ {5}s->states[idx] = 2; s->len--; return true; }}\n\
                         idx = (idx + 1) & mask;\n\
                     }}\n\
                     return false;\n\
                 }}\n\
                 static inline void krp_set_{1}_clear(KrpSet_{1}* s) {{ {6}if (s->cap > 0) krp_memset(s->states, 0, s->cap); s->len = 0; }}\n\
                 static inline KrpVec_{1} krp_set_{1}_to_vec(const KrpSet_{1}* s) {{\n\
                     KrpVec_{1} out = krp_vec_{1}_new();\n\
                     for (size_t i = 0; i < s->cap; i++) {{ if (s->states[i] == 1) krp_vec_{1}_push(&out, {7}); }}\n\
                     return out;\n\
                 }}",
                ec, mangled, hash_expr, eq_expr, drop_dup, drop_rem, clear_drop, clone_e
            )
            .unwrap();
        }
    }

    fn emit_types_topo(&mut self) {
        self.out.push_str("\n/* === Enums & Classes === */\n");
        let enum_map: HashMap<&str, usize> = self
            .prog
            .enums
            .iter()
            .enumerate()
            .map(|(i, e)| (e.name.as_str(), i))
            .collect();
        let class_map: HashMap<&str, usize> = self
            .prog
            .classes
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.as_str(), i))
            .collect();

        let mut visited: HashSet<String> = HashSet::new();
        let mut order: Vec<(bool, usize)> = Vec::new();

        fn visit(
            name: &str,
            prog: &MirProgram,
            enum_map: &HashMap<&str, usize>,
            class_map: &HashMap<&str, usize>,
            visited: &mut HashSet<String>,
            order: &mut Vec<(bool, usize)>,
        ) {
            if !visited.insert(name.to_string()) {
                return;
            }
            if let Some(&idx) = enum_map.get(name) {
                let e = &prog.enums[idx];
                for v in &e.variants {
                    if let VariantPayload::Tuple(fs) = &v.payload {
                        for (_, ty) in fs {
                            if let Ty::Class(dep) | Ty::Enum(dep) = ty {
                                visit(dep.as_str(), prog, enum_map, class_map, visited, order);
                            }
                        }
                    }
                }
                order.push((true, idx));
            } else if let Some(&idx) = class_map.get(name) {
                let c = &prog.classes[idx];
                for (_, ty) in &c.fields {
                    if let Ty::Class(dep) | Ty::Enum(dep) = ty {
                        visit(dep.as_str(), prog, enum_map, class_map, visited, order);
                    }
                }
                order.push((false, idx));
            }
        }

        for e in &self.prog.enums {
            visit(&e.name, self.prog, &enum_map, &class_map, &mut visited, &mut order);
        }
        for c in &self.prog.classes {
            visit(&c.name, self.prog, &enum_map, &class_map, &mut visited, &mut order);
        }

        for (is_enum, idx) in order {
            if is_enum {
                self.emit_single_enum(&self.prog.enums[idx]);
            } else {
                self.emit_single_class(&self.prog.classes[idx]);
            }
        }
    }

    fn emit_single_enum(&mut self, e: &MirEnum) {
        writeln!(self.out, "typedef enum {{").unwrap();
        for v in &e.variants {
            writeln!(self.out, "    Krp_{}_Tag_{},", e.name, v.name).unwrap();
        }
        writeln!(self.out, "}} Krp_{}_Tag;", e.name).unwrap();

        writeln!(self.out, "struct Krp_{} {{", e.name).unwrap();
        writeln!(self.out, "    Krp_{}_Tag tag;", e.name).unwrap();
        let has_payload = e
            .variants
            .iter()
            .any(|v| !matches!(v.payload, VariantPayload::Unit));
        if has_payload {
            writeln!(self.out, "    union {{").unwrap();
            for v in &e.variants {
                match &v.payload {
                    VariantPayload::Unit => {}
                    VariantPayload::Tuple(fs) => {
                        writeln!(self.out, "        struct {{").unwrap();
                        for (i, (_, ty)) in fs.iter().enumerate() {
                            writeln!(self.out, "            {} _{};", c_type(ty), i).unwrap();
                        }
                        writeln!(self.out, "        }} {};", v.name).unwrap();
                    }
                }
            }
            writeln!(self.out, "    }} data;").unwrap();
        }
        writeln!(self.out, "}};\n").unwrap();
    }

    fn emit_single_class(&mut self, c: &MirClass) {
        writeln!(self.out, "struct Krp_{} {{", c.name).unwrap();
        if c.fields.is_empty() {
            writeln!(self.out, "    uint8_t _empty;").unwrap();
        } else {
            for (fname, ty) in &c.fields {
                writeln!(self.out, "    {} {};", c_type(ty), fname).unwrap();
            }
        }
        writeln!(self.out, "}};\n").unwrap();
    }

    fn emit_result_typedefs(&mut self) {
        self.out.push_str("/* === Zero-Cost Result Types (throws) === */\n");
        let results = collect_result_types(self.prog);
        for (res_name, ok_ty, err_ty) in &results {
            if *ok_ty == Ty::Void {
                writeln!(
                    self.out,
                    "typedef struct {{ bool is_ok; {} err; }} {};",
                    c_type(err_ty),
                    res_name
                )
                .unwrap();
            } else {
                writeln!(
                    self.out,
                    "typedef struct {{ bool is_ok; union {{ {} ok; {} err; }} data; }} {};",
                    c_type(ok_ty),
                    c_type(err_ty),
                    res_name
                )
                .unwrap();
            }
        }
        self.out.push('\n');
    }

    fn emit_interface_typedefs(&mut self) {
        if self.prog.interfaces.is_empty() {
            return;
        }
        self.out.push_str("/* === Interfaces & Dyn Fat Pointers === */\n");
        for iface in &self.prog.interfaces {
            writeln!(self.out, "typedef struct {{").unwrap();
            for m in &iface.methods {
                let ret_c = match &m.throws_ty {
                    Some(err_ty) => c_result_type(&m.ret_ty, err_ty),
                    None => c_type(&m.ret_ty),
                };
                let self_c = if m.kind == MethodKind::MutBorrow {
                    "void* self"
                } else {
                    "const void* self"
                };
                let mut params = vec![self_c.to_string()];
                for (pname, pty) in &m.params {
                    params.push(format!("{} {}", c_type(pty), pname));
                }
                writeln!(
                    self.out,
                    "    {} (*{})({});",
                    ret_c,
                    m.name,
                    params.join(", ")
                )
                .unwrap();
            }
            if iface.methods.is_empty() {
                writeln!(self.out, "    uint8_t _empty;").unwrap();
            }
            writeln!(self.out, "}} KrpVTable_{};", iface.name).unwrap();
            writeln!(
                self.out,
                "typedef struct {{ void* data; const KrpVTable_{0}* vtable; }} KrpDyn_{0};\n",
                iface.name
            )
            .unwrap();
        }
    }

    fn emit_vtables(&mut self) {
        let mut emitted_header = false;
        for cls in &self.prog.classes {
            for iname in &cls.implements {
                let Some(iface) = self.prog.interfaces.iter().find(|i| &i.name == iname) else {
                    continue;
                };
                if !emitted_header {
                    self.out.push_str("/* === Interface VTables === */\n");
                    emitted_header = true;
                }
                for m in &iface.methods {
                    let ret_c = match &m.throws_ty {
                        Some(err_ty) => c_result_type(&m.ret_ty, err_ty),
                        None => c_type(&m.ret_ty),
                    };
                    let self_param = if m.kind == MethodKind::MutBorrow {
                        "void* self"
                    } else {
                        "const void* self"
                    };
                    let cast_self = if m.kind == MethodKind::MutBorrow {
                        format!("(Krp_{}*)self", cls.name)
                    } else {
                        format!("(const Krp_{}*)self", cls.name)
                    };
                    let mut sig_params = vec![self_param.to_string()];
                    let mut call_args = vec![cast_self];
                    for (pname, pty) in &m.params {
                        sig_params.push(format!("{} {}", c_type(pty), pname));
                        call_args.push(pname.clone());
                    }
                    let wrap_name = format!("Krp_vwrap_{}_{}_{}", cls.name, iface.name, m.name);
                    writeln!(
                        self.out,
                        "static {} {}({}) {{",
                        ret_c,
                        wrap_name,
                        sig_params.join(", ")
                    )
                    .unwrap();
                    let call = format!(
                        "{}({})",
                        mangle_method(&cls.name, &m.name),
                        call_args.join(", ")
                    );
                    if ret_c == "void" {
                        writeln!(self.out, "    {};", call).unwrap();
                    } else {
                        writeln!(self.out, "    return {};", call).unwrap();
                    }
                    writeln!(self.out, "}}").unwrap();
                }

                writeln!(
                    self.out,
                    "static const KrpVTable_{} Krp_vtable_{}_{} = {{",
                    iface.name, cls.name, iface.name
                )
                .unwrap();
                for m in &iface.methods {
                    writeln!(
                        self.out,
                        "    .{} = Krp_vwrap_{}_{}_{},",
                        m.name, cls.name, iface.name, m.name
                    )
                    .unwrap();
                }
                writeln!(self.out, "}};\n").unwrap();
            }
        }
    }

    fn emit_function_prototypes(&mut self) {
        self.out.push_str("/* === Function Prototypes === */\n");
        for f in &self.prog.functions {
            let sig = self.format_signature(f);
            writeln!(self.out, "{};", sig).unwrap();
        }

        for cls in &self.prog.classes {
            for iname in &cls.implements {
                writeln!(
                    self.out,
                    "static const KrpVTable_{0} Krp_vtable_{1}_{0};",
                    iname, cls.name
                )
                .unwrap();
            }
        }
    }

    fn emit_function_definitions(&mut self) {
        self.out.push_str("\n/* === Function Definitions === */\n");
        for f in &self.prog.functions {
            self.emit_function(f);
        }
    }

    fn emit_entry_point(&mut self) {
        self.out.push_str("\nint main(int argc, char** argv) {\n");
        self.out.push_str("    krp_sys_init_args(argc, argv);\n");
        self.out.push_str("    __krp_init_statics();\n");
        self.out.push_str(&format!("    Krp_{}_main();\n", self.prog.entry_class));
        self.out.push_str("    return 0;\n");
        self.out.push_str("}\n");
    }

    fn format_signature(&self, f: &MirFunction) -> String {
        let mut params = Vec::new();
        match &f.receiver {
            MirReceiver::None => {}
            MirReceiver::Borrow(cls) => params.push(format!("const Krp_{}* self", cls)),
            MirReceiver::MutBorrow(cls) => params.push(format!("Krp_{}* self", cls)),
            MirReceiver::Move(cls) => params.push(format!("Krp_{} self", cls)),
        }
        for (pname, pty) in &f.params {
            params.push(format!("{} {}", c_type(pty), pname));
        }
        let param_str = if params.is_empty() {
            "void".to_string()
        } else {
            params.join(", ")
        };
        let ret_c = match &f.throws_ty {
            Some(err_ty) => c_result_type(&f.ret_ty, err_ty),
            None => c_type(&f.ret_ty),
        };
        format!("{} {}({})", ret_c, f.symbol, param_str)
    }

    fn emit_function(&mut self, f: &MirFunction) {
        self.current_ret_ty = f.ret_ty.clone();
        self.current_throws_ty = f.throws_ty.clone();
        self.catch_stack.clear();
        self.drop_scopes.clear();
        self.try_drop_depths.clear();
        self.loop_drop_depths.clear();
        self.finally_stack.clear();

        let sig = self.format_signature(f);
        writeln!(self.out, "{} {{", sig).unwrap();

        self.drop_scopes.push(Vec::new());
        if let MirReceiver::Move(cls) = &f.receiver {
            self.register_droppable("self", &Ty::Class(cls.clone()), true, 1);
        }
        for (pname, pty) in &f.params {
            self.register_droppable(pname, pty, false, 1);
        }

        if f.is_constructor {
            writeln!(self.out, "    Krp_{} _this_val;", f.owner_class).unwrap();
            writeln!(self.out, "    krp_memset(&_this_val, 0, sizeof(_this_val));").unwrap();
            writeln!(self.out, "    Krp_{}* self = &_this_val;", f.owner_class).unwrap();
            self.emit_block_stmts(&f.body, 1);
            self.emit_drops_from(0, 1);
            writeln!(self.out, "    return _this_val;").unwrap();
        } else {
            self.emit_block_stmts(&f.body, 1);
            if !block_terminates(&f.body) {
                self.emit_drops_from(0, 1);
                if let Some(err_ty) = &f.throws_ty {
                    if f.ret_ty == Ty::Void {
                        let res_c = c_result_type(&f.ret_ty, err_ty);
                        writeln!(self.out, "    return (({}){{ .is_ok = true }});", res_c)
                            .unwrap();
                    }
                }
            }
        }
        self.drop_scopes.pop();
        writeln!(self.out, "}}\n").unwrap();
    }
}

pub(crate) fn block_terminates(block: &MirBlock) -> bool {
    matches!(
        block.stmts.last(),
        Some(MirStmt::Return(_) | MirStmt::Throw(_) | MirStmt::Break | MirStmt::Continue)
    )
}

fn c_extern_param_type(ty: &Ty) -> String {
    match ty {
        Ty::String => "const char*".to_string(),
        Ty::Ref { inner, .. } if **inner == Ty::String => "const char*".to_string(),
        Ty::Ref {
            mutable: false,
            inner,
        } if matches!(inner.as_ref(), Ty::Vec(e) if **e == Ty::Byte) => {
            "const uint8_t*".to_string()
        }
        Ty::Ref {
            mutable: true,
            inner,
        } if matches!(inner.as_ref(), Ty::Vec(e) if **e == Ty::Byte) => "uint8_t*".to_string(),
        other => c_type(other),
    }
}

fn c_extern_ret_type(ty: &Ty) -> String {
    match ty {
        Ty::String => "const char*".to_string(),
        Ty::Nullable(inner) if **inner == Ty::String => "const char*".to_string(),
        other => c_type(other),
    }
}

fn c_hash_expr(ty: &Ty, var: &str) -> String {
    match ty {
        Ty::String => format!("krp_hash_bytes({0}.data, {0}.len)", var),
        Ty::Byte | Ty::Char | Ty::Int | Ty::Long | Ty::Bool => format!(
            "(((uint64_t)({0}) * 11400714819323198485ULL) ^ ((uint64_t)({0}) >> 32))",
            var
        ),
        _ => format!("krp_hash_bytes(&({0}), sizeof({0}))", var),
    }
}

fn c_eq_expr(ty: &Ty, a: &str, b: &str) -> String {
    match ty {
        Ty::String => format!("krp_str_eq({}, {})", a, b),
        Ty::Byte | Ty::Char | Ty::Int | Ty::Long | Ty::Float32 | Ty::Float | Ty::Bool => {
            format!("(({}) == ({}))", a, b)
        }
        _ => format!("(krp_memcmp(&({0}), &({1}), sizeof({0})) == 0)", a, b),
    }
}
