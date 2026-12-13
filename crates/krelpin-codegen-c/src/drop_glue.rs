use crate::types::{
    c_mangle_inner, c_type, collect_box_types, collect_map_types, collect_nullable_types,
    collect_set_types, collect_vec_types,
};
use krelpin_mir::{mangle_method, MirProgram};
use krelpin_sema::{Ty, VariantPayload};
use std::collections::HashSet;
use std::fmt::Write;

pub(crate) struct DropInfo {
    pub(crate) drop_classes: HashSet<String>,
    pub(crate) drop_enums: HashSet<String>,
    pub(crate) non_clone_classes: HashSet<String>,
    pub(crate) non_clone_enums: HashSet<String>,
}

impl DropInfo {
    pub(crate) fn analyze(prog: &MirProgram) -> Self {
        let mut drop_classes = HashSet::new();
        let mut drop_enums = HashSet::new();
        let mut non_clone_classes = HashSet::new();
        let mut non_clone_enums = HashSet::new();

        for c in &prog.classes {
            if c.has_drop {
                drop_classes.insert(c.name.clone());
                non_clone_classes.insert(c.name.clone());
            }
        }

        let mut changed = true;
        while changed {
            changed = false;
            for c in &prog.classes {
                if !drop_classes.contains(&c.name)
                    && c.fields
                        .iter()
                        .any(|(_, t)| ty_needs_drop(t, &drop_classes, &drop_enums))
                {
                    drop_classes.insert(c.name.clone());
                    changed = true;
                }
                if !non_clone_classes.contains(&c.name)
                    && c.fields
                        .iter()
                        .any(|(_, t)| ty_non_clone(t, &non_clone_classes, &non_clone_enums))
                {
                    non_clone_classes.insert(c.name.clone());
                    changed = true;
                }
            }
            for e in &prog.enums {
                if !drop_enums.contains(&e.name) {
                    let any_drop = e.variants.iter().any(|v| match &v.payload {
                        VariantPayload::Unit => false,
                        VariantPayload::Tuple(fs) => fs
                            .iter()
                            .any(|(_, t)| ty_needs_drop(t, &drop_classes, &drop_enums)),
                    });
                    if any_drop {
                        drop_enums.insert(e.name.clone());
                        changed = true;
                    }
                }
                if !non_clone_enums.contains(&e.name) {
                    let any_nc = e.variants.iter().any(|v| match &v.payload {
                        VariantPayload::Unit => false,
                        VariantPayload::Tuple(fs) => fs
                            .iter()
                            .any(|(_, t)| ty_non_clone(t, &non_clone_classes, &non_clone_enums)),
                    });
                    if any_nc {
                        non_clone_enums.insert(e.name.clone());
                        changed = true;
                    }
                }
            }
        }

        Self {
            drop_classes,
            drop_enums,
            non_clone_classes,
            non_clone_enums,
        }
    }

    pub(crate) fn needs_drop(&self, ty: &Ty) -> bool {
        ty_needs_drop(ty, &self.drop_classes, &self.drop_enums)
    }

    pub(crate) fn can_clone(&self, ty: &Ty) -> bool {
        !ty_non_clone(ty, &self.non_clone_classes, &self.non_clone_enums)
    }

    pub(crate) fn drop_call(&self, ty: &Ty, ptr_expr: &str) -> Option<String> {
        if !self.needs_drop(ty) {
            return None;
        }
        match ty {
            Ty::String => Some(format!("krp_str_drop({})", ptr_expr)),
            Ty::Class(n) => Some(format!("krp_drop_Class_{}({})", n, ptr_expr)),
            Ty::Enum(n) => Some(format!("krp_drop_Enum_{}({})", n, ptr_expr)),
            Ty::Vec(inner) => Some(format!(
                "krp_drop_Vec_{}({})",
                c_mangle_inner(inner),
                ptr_expr
            )),
            Ty::Map(k, v) => Some(format!(
                "krp_drop_Map_{}_{}({})",
                c_mangle_inner(k),
                c_mangle_inner(v),
                ptr_expr
            )),
            Ty::Set(inner) => Some(format!(
                "krp_drop_Set_{}({})",
                c_mangle_inner(inner),
                ptr_expr
            )),
            Ty::Box(inner) => Some(format!(
                "krp_drop_Box_{}({})",
                c_mangle_inner(inner),
                ptr_expr
            )),
            Ty::Nullable(inner) if matches!(inner.as_ref(), Ty::Box(_)) => {
                self.drop_call(inner, ptr_expr)
            }
            Ty::Nullable(inner) => Some(format!(
                "krp_drop_Opt_{}({})",
                c_mangle_inner(inner),
                ptr_expr
            )),
            _ => None,
        }
    }

    pub(crate) fn clone_expr(&self, ty: &Ty, val_expr: &str) -> String {
        if !self.needs_drop(ty) || !self.can_clone(ty) {
            return val_expr.to_string();
        }
        match ty {
            Ty::String => format!("krp_str_clone({})", val_expr),
            Ty::Class(n) => format!("krp_clone_Class_{}({})", n, val_expr),
            Ty::Enum(n) => format!("krp_clone_Enum_{}({})", n, val_expr),
            Ty::Vec(inner) => format!("krp_clone_Vec_{}({})", c_mangle_inner(inner), val_expr),
            Ty::Map(k, v) => format!(
                "krp_clone_Map_{}_{}({})",
                c_mangle_inner(k),
                c_mangle_inner(v),
                val_expr
            ),
            Ty::Set(inner) => format!("krp_clone_Set_{}({})", c_mangle_inner(inner), val_expr),
            Ty::Box(inner) => format!("krp_clone_Box_{}({})", c_mangle_inner(inner), val_expr),
            Ty::Nullable(inner) if matches!(inner.as_ref(), Ty::Box(_)) => {
                self.clone_expr(inner, val_expr)
            }
            Ty::Nullable(inner) => format!("krp_clone_Opt_{}({})", c_mangle_inner(inner), val_expr),
            _ => val_expr.to_string(),
        }
    }

    pub(crate) fn emit_drop_glue_decls(&self, prog: &MirProgram, out: &mut String) {
        let boxes = collect_box_types(prog);
        let vecs = collect_vec_types(prog);
        let maps = collect_map_types(prog);
        let sets = collect_set_types(prog);
        let nullables = collect_nullable_types(prog);

        out.push_str("\n/* === Recursive RAII Drop & Clone Declarations === */\n");

        for c in &prog.classes {
            if self.drop_classes.contains(&c.name) {
                writeln!(out, "static void krp_drop_Class_{0}(Krp_{0}* v);", c.name).unwrap();
                if !self.non_clone_classes.contains(&c.name) {
                    writeln!(
                        out,
                        "static Krp_{0} krp_clone_Class_{0}(Krp_{0} v);",
                        c.name
                    )
                    .unwrap();
                }
            }
        }
        for e in &prog.enums {
            if self.drop_enums.contains(&e.name) {
                writeln!(out, "static void krp_drop_Enum_{0}(Krp_{0}* v);", e.name).unwrap();
                if !self.non_clone_enums.contains(&e.name) {
                    writeln!(out, "static Krp_{0} krp_clone_Enum_{0}(Krp_{0} v);", e.name).unwrap();
                }
            }
        }
        for (m, inner) in &boxes {
            writeln!(out, "static void krp_drop_Box_{}({}** v);", m, c_type(inner)).unwrap();
            if self.can_clone(inner) {
                writeln!(
                    out,
                    "static {1}* krp_clone_Box_{0}({1}* v);",
                    m,
                    c_type(inner)
                )
                .unwrap();
            }
        }
        for (m, inner) in &vecs {
            writeln!(out, "static void krp_drop_Vec_{0}(KrpVec_{0}* v);", m).unwrap();
            if self.can_clone(inner) {
                writeln!(out, "static KrpVec_{0} krp_clone_Vec_{0}(KrpVec_{0} v);", m).unwrap();
            }
        }
        for (m, k_ty, v_ty) in &maps {
            writeln!(out, "static void krp_drop_Map_{0}(KrpMap_{0}* m);", m).unwrap();
            if self.can_clone(k_ty) && self.can_clone(v_ty) {
                writeln!(out, "static KrpMap_{0} krp_clone_Map_{0}(KrpMap_{0} m);", m).unwrap();
            }
        }
        for (m, inner) in &sets {
            writeln!(out, "static void krp_drop_Set_{0}(KrpSet_{0}* s);", m).unwrap();
            if self.can_clone(inner) {
                writeln!(out, "static KrpSet_{0} krp_clone_Set_{0}(KrpSet_{0} s);", m).unwrap();
            }
        }
        for (m, inner) in &nullables {
            if self.needs_drop(inner) {
                writeln!(out, "static void krp_drop_Opt_{0}(KrpOpt_{0}* o);", m).unwrap();
                if self.can_clone(inner) {
                    writeln!(out, "static KrpOpt_{0} krp_clone_Opt_{0}(KrpOpt_{0} o);", m).unwrap();
                }
            }
        }
    }

    pub(crate) fn emit_drop_glue_defs(&self, prog: &MirProgram, out: &mut String) {
        let boxes = collect_box_types(prog);
        let vecs = collect_vec_types(prog);
        let maps = collect_map_types(prog);
        let sets = collect_set_types(prog);
        let nullables = collect_nullable_types(prog);

        out.push_str("\n/* === Recursive RAII Drop & Clone Definitions === */\n");

        for (m, inner) in &boxes {
            let ic = c_type(inner);
            writeln!(out, "static void krp_drop_Box_{}({}** v) {{", m, ic).unwrap();
            writeln!(out, "    if (v && *v) {{").unwrap();
            if let Some(dc) = self.drop_call(inner, "*v") {
                writeln!(out, "        {};", dc).unwrap();
            }
            writeln!(out, "        krp_free(*v);").unwrap();
            writeln!(out, "        *v = NULL;").unwrap();
            writeln!(out, "    }}").unwrap();
            writeln!(out, "}}").unwrap();

            if self.can_clone(inner) {
                writeln!(out, "static {1}* krp_clone_Box_{0}({1}* v) {{", m, ic).unwrap();
                writeln!(out, "    if (!v) return NULL;").unwrap();
                writeln!(out, "    {0}* p = ({0}*)krp_alloc(sizeof({0}));", ic).unwrap();
                writeln!(out, "    *p = {};", self.clone_expr(inner, "*v")).unwrap();
                writeln!(out, "    return p;").unwrap();
                writeln!(out, "}}").unwrap();
            }
        }

        for (m, inner) in &vecs {
            writeln!(out, "static void krp_drop_Vec_{0}(KrpVec_{0}* v) {{", m).unwrap();
            writeln!(out, "    if (!v) return;").unwrap();
            if let Some(dc) = self.drop_call(inner, "&v->data[i]") {
                writeln!(out, "    for (size_t i = 0; i < v->len; i++) {{ {}; }}", dc).unwrap();
            }
            writeln!(
                out,
                "    if (v->data) {{ krp_free(v->data); v->data = NULL; }}"
            )
            .unwrap();
            writeln!(out, "    v->len = 0; v->cap = 0;").unwrap();
            writeln!(out, "}}").unwrap();

            if self.can_clone(inner) {
                writeln!(out, "static KrpVec_{0} krp_clone_Vec_{0}(KrpVec_{0} v) {{", m).unwrap();
                writeln!(out, "    KrpVec_{0} out = krp_vec_{0}_new();", m).unwrap();
                writeln!(out, "    if (v.len > 0) {{").unwrap();
                writeln!(out, "        krp_vec_{0}_reserve(&out, (int64_t)v.len);", m).unwrap();
                writeln!(
                    out,
                    "        for (size_t i = 0; i < v.len; i++) {{ krp_vec_{0}_push(&out, {1}); }}",
                    m,
                    self.clone_expr(inner, "v.data[i]")
                )
                .unwrap();
                writeln!(out, "    }}").unwrap();
                writeln!(out, "    return out;").unwrap();
                writeln!(out, "}}").unwrap();
            }
        }

        for (m, k_ty, v_ty) in &maps {
            writeln!(out, "static void krp_drop_Map_{0}(KrpMap_{0}* m) {{", m).unwrap();
            writeln!(out, "    if (!m) return;").unwrap();
            let kd = self.drop_call(k_ty, "&m->keys[i]");
            let vd = self.drop_call(v_ty, "&m->vals[i]");
            if kd.is_some() || vd.is_some() {
                writeln!(out, "    for (size_t i = 0; i < m->cap; i++) {{").unwrap();
                writeln!(out, "        if (m->states && m->states[i] == 1) {{").unwrap();
                if let Some(c) = &kd {
                    writeln!(out, "            {};", c).unwrap();
                }
                if let Some(c) = &vd {
                    writeln!(out, "            {};", c).unwrap();
                }
                writeln!(out, "        }}").unwrap();
                writeln!(out, "    }}").unwrap();
            }
            writeln!(
                out,
                "    if (m->states) {{ krp_free(m->states); m->states = NULL; }}"
            )
            .unwrap();
            writeln!(
                out,
                "    if (m->keys) {{ krp_free(m->keys); m->keys = NULL; }}"
            )
            .unwrap();
            writeln!(
                out,
                "    if (m->vals) {{ krp_free(m->vals); m->vals = NULL; }}"
            )
            .unwrap();
            writeln!(out, "    m->len = 0; m->cap = 0;").unwrap();
            writeln!(out, "}}").unwrap();

            if self.can_clone(k_ty) && self.can_clone(v_ty) {
                writeln!(out, "static KrpMap_{0} krp_clone_Map_{0}(KrpMap_{0} m) {{", m).unwrap();
                writeln!(out, "    KrpMap_{0} out = krp_map_{0}_new();", m).unwrap();
                writeln!(out, "    for (size_t i = 0; i < m.cap; i++) {{").unwrap();
                writeln!(out, "        if (m.states && m.states[i] == 1) {{").unwrap();
                writeln!(
                    out,
                    "            krp_map_{0}_put(&out, {1}, {2});",
                    m,
                    self.clone_expr(k_ty, "m.keys[i]"),
                    self.clone_expr(v_ty, "m.vals[i]")
                )
                .unwrap();
                writeln!(out, "        }}").unwrap();
                writeln!(out, "    }}").unwrap();
                writeln!(out, "    return out;").unwrap();
                writeln!(out, "}}").unwrap();
            }
        }

        for (m, inner) in &sets {
            writeln!(out, "static void krp_drop_Set_{0}(KrpSet_{0}* s) {{", m).unwrap();
            writeln!(out, "    if (!s) return;").unwrap();
            if let Some(dc) = self.drop_call(inner, "&s->elems[i]") {
                writeln!(out, "    for (size_t i = 0; i < s->cap; i++) {{").unwrap();
                writeln!(
                    out,
                    "        if (s->states && s->states[i] == 1) {{ {}; }}",
                    dc
                )
                .unwrap();
                writeln!(out, "    }}").unwrap();
            }
            writeln!(
                out,
                "    if (s->states) {{ krp_free(s->states); s->states = NULL; }}"
            )
            .unwrap();
            writeln!(
                out,
                "    if (s->elems) {{ krp_free(s->elems); s->elems = NULL; }}"
            )
            .unwrap();
            writeln!(out, "    s->len = 0; s->cap = 0;").unwrap();
            writeln!(out, "}}").unwrap();

            if self.can_clone(inner) {
                writeln!(out, "static KrpSet_{0} krp_clone_Set_{0}(KrpSet_{0} s) {{", m).unwrap();
                writeln!(out, "    KrpSet_{0} out = krp_set_{0}_new();", m).unwrap();
                writeln!(out, "    for (size_t i = 0; i < s.cap; i++) {{").unwrap();
                writeln!(out, "        if (s.states && s.states[i] == 1) {{").unwrap();
                writeln!(
                    out,
                    "            krp_set_{0}_insert(&out, {1});",
                    m,
                    self.clone_expr(inner, "s.elems[i]")
                )
                .unwrap();
                writeln!(out, "        }}").unwrap();
                writeln!(out, "    }}").unwrap();
                writeln!(out, "    return out;").unwrap();
                writeln!(out, "}}").unwrap();
            }
        }

        for (m, inner) in &nullables {
            if let Some(dc) = self.drop_call(inner, "&o->value") {
                writeln!(out, "static void krp_drop_Opt_{0}(KrpOpt_{0}* o) {{", m).unwrap();
                writeln!(
                    out,
                    "    if (o && o->has_value) {{ {}; o->has_value = false; }}",
                    dc
                )
                .unwrap();
                writeln!(out, "}}").unwrap();

                if self.can_clone(inner) {
                    writeln!(out, "static KrpOpt_{0} krp_clone_Opt_{0}(KrpOpt_{0} o) {{", m).unwrap();
                    writeln!(
                        out,
                        "    if (!o.has_value) return o;"
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "    return ((KrpOpt_{0}){{ .has_value = true, .value = {1} }});",
                        m,
                        self.clone_expr(inner, "o.value")
                    )
                    .unwrap();
                    writeln!(out, "}}").unwrap();
                }
            }
        }

        for c in &prog.classes {
            if !self.drop_classes.contains(&c.name) {
                continue;
            }
            writeln!(out, "static void krp_drop_Class_{0}(Krp_{0}* v) {{", c.name).unwrap();
            writeln!(out, "    if (!v) return;").unwrap();
            if c.has_drop {
                writeln!(out, "    {}(v);", mangle_method(&c.name, "drop")).unwrap();
            }
            for (fname, fty) in &c.fields {
                if let Some(dc) = self.drop_call(fty, &format!("&v->{}", fname)) {
                    writeln!(out, "    {};", dc).unwrap();
                }
            }
            writeln!(out, "}}").unwrap();

            if !self.non_clone_classes.contains(&c.name) {
                writeln!(
                    out,
                    "static Krp_{0} krp_clone_Class_{0}(Krp_{0} v) {{",
                    c.name
                )
                .unwrap();
                writeln!(out, "    Krp_{0} out = v;", c.name).unwrap();
                for (fname, fty) in &c.fields {
                    if self.needs_drop(fty) {
                        writeln!(
                            out,
                            "    out.{0} = {1};",
                            fname,
                            self.clone_expr(fty, &format!("v.{}", fname))
                        )
                        .unwrap();
                    }
                }
                writeln!(out, "    return out;").unwrap();
                writeln!(out, "}}").unwrap();
            }
        }

        for e in &prog.enums {
            if !self.drop_enums.contains(&e.name) {
                continue;
            }
            writeln!(out, "static void krp_drop_Enum_{0}(Krp_{0}* v) {{", e.name).unwrap();
            writeln!(out, "    if (!v) return;").unwrap();
            writeln!(out, "    switch (v->tag) {{").unwrap();
            for v in &e.variants {
                if let VariantPayload::Tuple(fs) = &v.payload {
                    let drops: Vec<String> = fs
                        .iter()
                        .enumerate()
                        .filter_map(|(i, (_, t))| {
                            self.drop_call(t, &format!("&v->data.{}._{}", v.name, i))
                        })
                        .collect();
                    if !drops.is_empty() {
                        writeln!(out, "        case Krp_{}_Tag_{}:", e.name, v.name).unwrap();
                        for d in drops {
                            writeln!(out, "            {};", d).unwrap();
                        }
                        writeln!(out, "            break;").unwrap();
                    }
                }
            }
            writeln!(out, "        default: break;").unwrap();
            writeln!(out, "    }}").unwrap();
            writeln!(out, "}}").unwrap();

            if !self.non_clone_enums.contains(&e.name) {
                writeln!(
                    out,
                    "static Krp_{0} krp_clone_Enum_{0}(Krp_{0} v) {{",
                    e.name
                )
                .unwrap();
                writeln!(out, "    Krp_{0} out = v;", e.name).unwrap();
                writeln!(out, "    switch (v.tag) {{").unwrap();
                for v in &e.variants {
                    if let VariantPayload::Tuple(fs) = &v.payload {
                        let clones: Vec<(usize, String)> = fs
                            .iter()
                            .enumerate()
                            .filter_map(|(i, (_, t))| {
                                if self.needs_drop(t) {
                                    Some((
                                        i,
                                        self.clone_expr(t, &format!("v.data.{}._{}", v.name, i)),
                                    ))
                                } else {
                                    None
                                }
                            })
                            .collect();
                        if !clones.is_empty() {
                            writeln!(out, "        case Krp_{}_Tag_{}:", e.name, v.name).unwrap();
                            for (i, expr) in clones {
                                writeln!(
                                    out,
                                    "            out.data.{}._{} = {};",
                                    v.name, i, expr
                                )
                                .unwrap();
                            }
                            writeln!(out, "            break;").unwrap();
                        }
                    }
                }
                writeln!(out, "        default: break;").unwrap();
                writeln!(out, "    }}").unwrap();
                writeln!(out, "    return out;").unwrap();
                writeln!(out, "}}").unwrap();
            }
        }
    }
}

fn ty_needs_drop(ty: &Ty, drop_classes: &HashSet<String>, drop_enums: &HashSet<String>) -> bool {
    match ty {
        Ty::String | Ty::Vec(_) | Ty::Map(_, _) | Ty::Set(_) | Ty::Box(_) => true,
        Ty::Nullable(inner) => ty_needs_drop(inner, drop_classes, drop_enums),
        Ty::Class(n) => drop_classes.contains(n),
        Ty::Enum(n) => drop_enums.contains(n),
        _ => false,
    }
}

fn ty_non_clone(
    ty: &Ty,
    non_clone_classes: &HashSet<String>,
    non_clone_enums: &HashSet<String>,
) -> bool {
    match ty {
        Ty::Class(n) => non_clone_classes.contains(n),
        Ty::Enum(n) => non_clone_enums.contains(n),
        Ty::Vec(i) | Ty::Set(i) | Ty::Box(i) | Ty::Nullable(i) => {
            ty_non_clone(i, non_clone_classes, non_clone_enums)
        }
        Ty::Map(k, v) => {
            ty_non_clone(k, non_clone_classes, non_clone_enums)
                || ty_non_clone(v, non_clone_classes, non_clone_enums)
        }
        _ => false,
    }
}
