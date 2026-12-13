use crate::Ty;
use krelpin_ast::{
    Block, ExprKind, Item, MethodDecl, MethodKind, Program, TypeExpr, VariantKind, Visibility,
};
use krelpin_span::{Diagnostic, Span};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct FieldInfo {
    pub name: String,
    pub vis: Visibility,
    pub ty: Ty,
    pub has_default: bool,
}

#[derive(Debug, Clone)]
pub struct StaticFieldInfo {
    pub name: String,
    pub vis: Visibility,
    pub mutable: bool,
    pub ty: Ty,
}

#[derive(Debug, Clone)]
pub struct ConstructorSig {
    pub params: Vec<(String, Ty)>,
}

#[derive(Debug, Clone)]
pub struct MethodSig {
    pub name: String,
    pub vis: Visibility,
    pub kind: MethodKind,
    pub params: Vec<(String, Ty)>,
    pub ret_ty: Ty,
    pub throws_ty: Option<Ty>,
}

#[derive(Debug, Clone)]
pub struct ClassInfo {
    pub name: String,
    pub implements: Vec<String>,
    pub fields: Vec<FieldInfo>,
    pub static_fields: Vec<StaticFieldInfo>,
    pub constructors: Vec<ConstructorSig>,
    pub methods: HashMap<String, MethodSig>,
    pub method_overloads: HashMap<String, Vec<MethodSig>>,
    pub generic_methods: HashMap<String, MethodDecl>,
    pub has_drop: bool,
    pub is_std: bool,
}

#[derive(Debug, Clone)]
pub struct InterfaceMethodInfo {
    pub sig: MethodSig,
    pub default_body: Option<Block>,
}

#[derive(Debug, Clone)]
pub struct InterfaceInfo {
    pub name: String,
    pub methods: Vec<InterfaceMethodInfo>,
}

impl InterfaceInfo {
    pub fn find_method(&self, name: &str) -> Option<&InterfaceMethodInfo> {
        self.methods.iter().find(|m| m.sig.name == name)
    }
}

#[derive(Debug, Clone)]
pub enum VariantPayload {
    Unit,
    Tuple(Vec<(String, Ty)>),
}

#[derive(Debug, Clone)]
pub struct VariantInfo {
    pub name: String,
    pub index: usize,
    pub payload: VariantPayload,
}

#[derive(Debug, Clone)]
pub struct EnumInfo {
    pub name: String,
    pub variants: Vec<VariantInfo>,
    pub methods: HashMap<String, MethodSig>,
}

impl EnumInfo {
    pub fn find_variant(&self, name: &str) -> Option<&VariantInfo> {
        self.variants.iter().find(|v| v.name == name)
    }
}

#[derive(Debug, Clone)]
pub struct ExternFnSig {
    pub name: String,
    pub c_symbol: String,
    pub params: Vec<(String, Ty)>,
    pub ret_ty: Ty,
}

#[derive(Debug, Clone)]
pub struct ExternClassInfo {
    pub name: String,
    pub abi: String,
    pub link_libs: Vec<String>,
    pub methods: HashMap<String, ExternFnSig>,
}

#[derive(Debug, Clone, Default)]
pub struct SymbolTable {
    pub classes: HashMap<String, ClassInfo>,
    pub interfaces: HashMap<String, InterfaceInfo>,
    pub enums: HashMap<String, EnumInfo>,
    pub externs: HashMap<String, ExternClassInfo>,
}

impl SymbolTable {
    pub fn collect(program: &Program, errors: &mut Vec<Diagnostic>) -> Self {
        let mut table = SymbolTable::default();

        for item in &program.items {
            match item {
                Item::Class(c) => {
                    if table.has_type(&c.name) {
                        errors.push(Diagnostic::error(
                            format!("duplicate type declaration '{}'", c.name),
                            c.span,
                        ));
                    } else {
                        let impl_names: Vec<String> = c
                            .implements
                            .iter()
                            .filter_map(|t| match t {
                                TypeExpr::Named(n, _) => Some(n.clone()),
                                _ => None,
                            })
                            .collect();
                        table.classes.insert(
                            c.name.clone(),
                            ClassInfo {
                                name: c.name.clone(),
                                implements: impl_names,
                                fields: Vec::new(),
                                static_fields: Vec::new(),
                                constructors: Vec::new(),
                                methods: HashMap::new(),
                                method_overloads: HashMap::new(),
                                generic_methods: HashMap::new(),
                                has_drop: false,
                                is_std: c.is_std,
                            },
                        );
                    }
                }
                Item::Interface(iface) => {
                    if table.has_type(&iface.name) {
                        errors.push(Diagnostic::error(
                            format!("duplicate type declaration '{}'", iface.name),
                            iface.span,
                        ));
                    } else {
                        table.interfaces.insert(
                            iface.name.clone(),
                            InterfaceInfo {
                                name: iface.name.clone(),
                                methods: Vec::new(),
                            },
                        );
                    }
                }
                Item::Macro(_) => {}
                Item::Extern(ext) => {
                    if table.has_type(&ext.name) {
                        errors.push(Diagnostic::error(
                            format!("duplicate type declaration '{}'", ext.name),
                            ext.span,
                        ));
                    } else {
                        let mut link_libs = Vec::new();
                        for ann in &ext.annotations {
                            if ann.name == "Link" {
                                for arg in &ann.args {
                                    if let ExprKind::StringLit(lib) = &arg.kind {
                                        link_libs.push(lib.clone());
                                    }
                                }
                            }
                        }
                        table.externs.insert(
                            ext.name.clone(),
                            ExternClassInfo {
                                name: ext.name.clone(),
                                abi: ext.abi.clone(),
                                link_libs,
                                methods: HashMap::new(),
                            },
                        );
                    }
                }
                Item::Enum(e) => {
                    if table.has_type(&e.name) {
                        errors.push(Diagnostic::error(
                            format!("duplicate type declaration '{}'", e.name),
                            e.span,
                        ));
                    } else {
                        table.enums.insert(
                            e.name.clone(),
                            EnumInfo {
                                name: e.name.clone(),
                                variants: Vec::new(),
                                methods: HashMap::new(),
                            },
                        );
                    }
                }
            }
        }

        for item in &program.items {
            if let Item::Interface(iface) = item {
                let mut methods = Vec::new();
                for m in &iface.methods {
                    let ret_ty = table.resolve_type(&m.ret_ty, errors);
                    let throws_ty = m.throws_ty.as_ref().map(|t| table.resolve_type(t, errors));
                    let params = m
                        .params
                        .iter()
                        .map(|p| (p.name.clone(), table.resolve_type(&p.ty, errors)))
                        .collect();
                    methods.push(InterfaceMethodInfo {
                        sig: MethodSig {
                            name: m.name.clone(),
                            vis: Visibility::Public,
                            kind: m.kind,
                            params,
                            ret_ty,
                            throws_ty,
                        },
                        default_body: m.default_body.clone(),
                    });
                }
                if let Some(info) = table.interfaces.get_mut(&iface.name) {
                    info.methods = methods;
                }
            }
        }

        for item in &program.items {
            match item {
                Item::Interface(_) | Item::Macro(_) => {}
                Item::Extern(ext) => {
                    let mut methods = HashMap::new();
                    for m in &ext.methods {
                        let ret_ty = table.resolve_type(&m.ret_ty, errors);
                        let params: Vec<(String, Ty)> = m
                            .params
                            .iter()
                            .map(|p| (p.name.clone(), table.resolve_type(&p.ty, errors)))
                            .collect();
                        let mut c_symbol = m.name.clone();
                        for ann in &m.annotations {
                            if ann.name == "Symbol" {
                                if let Some(arg) = ann.args.first() {
                                    if let ExprKind::StringLit(s) = &arg.kind {
                                        c_symbol = s.clone();
                                    }
                                }
                            }
                        }
                        methods.insert(
                            m.name.clone(),
                            ExternFnSig {
                                name: m.name.clone(),
                                c_symbol,
                                params,
                                ret_ty,
                            },
                        );
                    }
                    if let Some(info) = table.externs.get_mut(&ext.name) {
                        info.methods = methods;
                    }
                }
                Item::Class(c) => {
                    let mut fields = Vec::new();
                    for f in &c.fields {
                        let ty = table.resolve_type(&f.ty, errors);
                        if matches!(ty, Ty::Ref { .. }) {
                            errors.push(Diagnostic::error(
                                format!(
                                    "class field '{}' cannot hold a reference type '{}' (Krelpin uses scoped references)",
                                    f.name, ty
                                ),
                                f.span,
                            ));
                        }
                        fields.push(FieldInfo {
                            name: f.name.clone(),
                            vis: f.vis,
                            ty,
                            has_default: f.default_init.is_some(),
                        });
                    }

                    let mut static_fields = Vec::new();
                    for sf in &c.static_fields {
                        let ty = table.resolve_type(&sf.ty, errors);
                        static_fields.push(StaticFieldInfo {
                            name: sf.name.clone(),
                            vis: sf.vis,
                            mutable: sf.mutable,
                            ty,
                        });
                    }

                    let constructors: Vec<ConstructorSig> = c
                        .constructors
                        .iter()
                        .map(|ctor| {
                            let params = ctor
                                .params
                                .iter()
                                .map(|p| (p.name.clone(), table.resolve_type(&p.ty, errors)))
                                .collect();
                            ConstructorSig { params }
                        })
                        .collect();

                    let mut methods = HashMap::new();
                    let mut method_overloads: HashMap<String, Vec<MethodSig>> = HashMap::new();
                    let mut generic_methods = HashMap::new();
                    let mut has_drop = false;
                    for m in &c.methods {
                        if !m.type_params.is_empty() {
                            generic_methods.insert(m.name.clone(), m.clone());
                            continue;
                        }
                        let ret_ty = table.resolve_type(&m.ret_ty, errors);
                        let throws_ty = m.throws_ty.as_ref().map(|t| {
                            let resolved = table.resolve_type(t, errors);
                            if matches!(resolved, Ty::Ref { .. }) {
                                errors.push(Diagnostic::error(
                                    format!("cannot throw reference type '{}' (error type must be owned)", resolved),
                                    t.span(),
                                ));
                            }
                            resolved
                        });
                        let params: Vec<(String, Ty)> = m
                            .params
                            .iter()
                            .map(|p| (p.name.clone(), table.resolve_type(&p.ty, errors)))
                            .collect();
                        if m.name == "drop" && m.kind == MethodKind::MutBorrow && params.is_empty() {
                            has_drop = true;
                        }
                        let overloads = method_overloads.entry(m.name.clone()).or_default();
                        let is_dup = overloads.iter().any(|existing| {
                            existing.params.len() == params.len()
                                && existing
                                    .params
                                    .iter()
                                    .zip(params.iter())
                                    .all(|((_, a), (_, b))| a == b)
                        });
                        if is_dup {
                            errors.push(Diagnostic::error(
                                format!(
                                    "duplicate method '{}.{}' with identical parameter types",
                                    c.name, m.name
                                ),
                                m.span,
                            ));
                            continue;
                        }
                        let ov_name = if overloads.is_empty() {
                            m.name.clone()
                        } else {
                            format!("{}__ov{}", m.name, overloads.len())
                        };
                        let sig = MethodSig {
                            name: ov_name,
                            vis: m.vis,
                            kind: m.kind,
                            params,
                            ret_ty,
                            throws_ty,
                        };
                        if overloads.is_empty() {
                            methods.insert(m.name.clone(), sig.clone());
                        }
                        overloads.push(sig);
                    }

                    let impl_names: Vec<String> = c
                        .implements
                        .iter()
                        .filter_map(|t| match t {
                            TypeExpr::Named(n, _) => Some(n.clone()),
                            _ => None,
                        })
                        .collect();
                    for iname in &impl_names {
                        let Some(iface) = table.interfaces.get(iname).cloned() else {
                            errors.push(Diagnostic::error(
                                format!("unknown interface '{}' implemented by '{}'", iname, c.name),
                                c.span,
                            ));
                            continue;
                        };
                        for im in &iface.methods {
                            if let Some(existing) = methods.get(&im.sig.name) {
                                if existing.ret_ty != im.sig.ret_ty
                                    || existing.params.len() != im.sig.params.len()
                                {
                                    errors.push(Diagnostic::error(
                                        format!(
                                            "method '{}.{}' does not match signature required by interface '{}'",
                                            c.name, im.sig.name, iname
                                        ),
                                        c.span,
                                    ));
                                }
                            } else if im.default_body.is_some() {
                                methods.insert(im.sig.name.clone(), im.sig.clone());
                                method_overloads
                                    .entry(im.sig.name.clone())
                                    .or_default()
                                    .push(im.sig.clone());
                            } else {
                                errors.push(Diagnostic::error(
                                    format!(
                                        "class '{}' must implement method '{}' from interface '{}'",
                                        c.name, im.sig.name, iname
                                    ),
                                    c.span,
                                ));
                            }
                        }
                    }

                    if let Some(info) = table.classes.get_mut(&c.name) {
                        info.fields = fields;
                        info.static_fields = static_fields;
                        info.constructors = constructors;
                        info.methods = methods;
                        info.method_overloads = method_overloads;
                        info.generic_methods = generic_methods;
                        info.has_drop = has_drop;
                    }
                }
                Item::Enum(e) => {
                    let mut variants = Vec::new();
                    for (idx, v) in e.variants.iter().enumerate() {
                        let payload = match &v.kind {
                            VariantKind::Unit => VariantPayload::Unit,
                            VariantKind::Tuple(fs) => VariantPayload::Tuple(
                                fs.iter()
                                    .map(|(ty, n)| {
                                        let resolved = table.resolve_type(ty, errors);
                                        check_no_stored_ref(&resolved, ty.span(), errors);
                                        (n.clone(), resolved)
                                    })
                                    .collect(),
                            ),
                        };
                        variants.push(VariantInfo {
                            name: v.name.clone(),
                            index: idx,
                            payload,
                        });
                    }
                    let mut methods = HashMap::new();
                    for m in &e.methods {
                        let ret_ty = table.resolve_type(&m.ret_ty, errors);
                        let throws_ty = m.throws_ty.as_ref().map(|t| table.resolve_type(t, errors));
                        let params: Vec<(String, Ty)> = m
                            .params
                            .iter()
                            .map(|p| (p.name.clone(), table.resolve_type(&p.ty, errors)))
                            .collect();
                        methods.insert(
                            m.name.clone(),
                            MethodSig {
                                name: m.name.clone(),
                                vis: m.vis,
                                kind: m.kind,
                                params,
                                ret_ty,
                                throws_ty,
                            },
                        );
                    }
                    if let Some(info) = table.enums.get_mut(&e.name) {
                        info.variants = variants;
                        info.methods = methods;
                    }
                }
            }
        }

        table
    }

    pub fn has_type(&self, name: &str) -> bool {
        self.classes.contains_key(name)
            || self.interfaces.contains_key(name)
            || self.enums.contains_key(name)
            || self.externs.contains_key(name)
    }

    pub fn resolve_type(&self, expr: &TypeExpr, errors: &mut Vec<Diagnostic>) -> Ty {
        match expr {
            TypeExpr::Void(_) => Ty::Void,
            TypeExpr::Dyn(name, _, span) => {
                if self.interfaces.contains_key(name) {
                    Ty::Dyn(name.clone())
                } else {
                    errors.push(Diagnostic::error(
                        format!("unknown interface '{}' in 'dyn {}'", name, name),
                        *span,
                    ));
                    Ty::Error
                }
            }
            TypeExpr::Named(name, span) => match name.as_str() {
                "byte" => Ty::Byte,
                "char" => Ty::Char,
                "int" => Ty::Int,
                "long" => Ty::Long,
                "float" => Ty::Float32,
                "double" => Ty::Float,
                "bool" => Ty::Bool,
                "String" => Ty::String,
                other => {
                    if self.classes.contains_key(other) {
                        Ty::Class(other.to_string())
                    } else if self.enums.contains_key(other) {
                        Ty::Enum(other.to_string())
                    } else {
                        errors.push(Diagnostic::error(format!("unknown type '{}'", other), *span));
                        Ty::Error
                    }
                }
            },
            TypeExpr::Generic { name, args, span } => {
                if name == "Box" {
                    if args.len() != 1 {
                        errors.push(Diagnostic::error("Box<T> expects exactly 1 type argument", *span));
                        return Ty::Error;
                    }
                    let inner = self.resolve_type(&args[0], errors);
                    Ty::Box(Box::new(inner))
                } else if name == "Vec" {
                    if args.len() != 1 {
                        errors.push(Diagnostic::error("Vec<T> expects exactly 1 type argument", *span));
                        return Ty::Error;
                    }
                    let inner = self.resolve_type(&args[0], errors);
                    Ty::Vec(Box::new(inner))
                } else if name == "HashMap" {
                    if args.len() != 2 {
                        errors.push(Diagnostic::error(
                            "HashMap<K, V> expects exactly 2 type arguments",
                            *span,
                        ));
                        return Ty::Error;
                    }
                    let kt = self.resolve_type(&args[0], errors);
                    let vt = self.resolve_type(&args[1], errors);
                    Ty::Map(Box::new(kt), Box::new(vt))
                } else if name == "HashSet" {
                    if args.len() != 1 {
                        errors.push(Diagnostic::error(
                            "HashSet<T> expects exactly 1 type argument",
                            *span,
                        ));
                        return Ty::Error;
                    }
                    let inner = self.resolve_type(&args[0], errors);
                    Ty::Set(Box::new(inner))
                } else {
                    errors.push(Diagnostic::error(
                        format!("unresolved generic type '{}'", name),
                        *span,
                    ));
                    Ty::Error
                }
            }
            TypeExpr::Nullable(inner, _) => {
                let inner_ty = self.resolve_type(inner, errors);
                Ty::Nullable(Box::new(inner_ty))
            }
            TypeExpr::Ref { mutable, inner, .. } => {
                let inner_ty = self.resolve_type(inner, errors);
                Ty::Ref {
                    mutable: *mutable,
                    inner: Box::new(inner_ty),
                }
            }
            TypeExpr::Fn { params, ret, .. } => {
                let ps = params.iter().map(|p| self.resolve_type(p, errors)).collect();
                let rt = self.resolve_type(ret, errors);
                Ty::Fn {
                    params: ps,
                    ret: Box::new(rt),
                }
            }
        }
    }
}

fn check_no_stored_ref(ty: &Ty, span: Span, errors: &mut Vec<Diagnostic>) {
    if matches!(ty, Ty::Ref { .. }) {
        errors.push(Diagnostic::error(
            format!("enum variant cannot store reference type '{}' (scoped references only)", ty),
            span,
        ));
    }
}
