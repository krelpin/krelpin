use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    Void,
    Byte,
    Char,
    Int,
    Long,
    Float32,
    Float,
    Bool,
    String,
    Null,
    Class(String),
    Enum(String),
    Dyn(String),
    Box(Box<Ty>),
    Vec(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Set(Box<Ty>),
    Nullable(Box<Ty>),
    Ref { mutable: bool, inner: Box<Ty> },
    Fn { params: Vec<Ty>, ret: Box<Ty> },
    Error,
}

impl Ty {

    pub fn is_copy(&self) -> bool {
        match self {
            Ty::Void
            | Ty::Byte
            | Ty::Char
            | Ty::Int
            | Ty::Long
            | Ty::Float32
            | Ty::Float
            | Ty::Bool
            | Ty::Null
            | Ty::Fn { .. }
            | Ty::Error => true,
            Ty::Ref { mutable: false, .. } => true,
            Ty::Ref { mutable: true, .. } => false,
            Ty::Nullable(inner) => inner.is_copy(),
            Ty::String
            | Ty::Class(_)
            | Ty::Enum(_)
            | Ty::Dyn(_)
            | Ty::Box(_)
            | Ty::Vec(_)
            | Ty::Map(_, _)
            | Ty::Set(_) => false,
        }
    }

    pub fn deref_ty(&self) -> &Ty {
        match self {
            Ty::Ref { inner, .. } => inner,
            other => other,
        }
    }

    pub fn is_nullable(&self) -> bool {
        matches!(self, Ty::Nullable(_))
    }

    pub fn is_integer(&self) -> bool {
        matches!(self, Ty::Byte | Ty::Char | Ty::Int | Ty::Long)
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Ty::Float32 | Ty::Float)
    }

    pub fn is_numeric(&self) -> bool {
        self.is_integer() || self.is_float()
    }

    pub fn is_primitive_scalar(&self) -> bool {
        matches!(
            self,
            Ty::Byte | Ty::Char | Ty::Int | Ty::Long | Ty::Float32 | Ty::Float | Ty::Bool | Ty::String
        )
    }

    pub fn numeric_promote(a: &Ty, b: &Ty) -> Option<Ty> {
        if !a.is_numeric() || !b.is_numeric() {
            return None;
        }
        if a == b {
            return Some(a.clone());
        }
        if *a == Ty::Float || *b == Ty::Float {
            return Some(Ty::Float);
        }
        if *a == Ty::Float32 || *b == Ty::Float32 {
            return Some(if a.is_integer() || b.is_integer() {
                Ty::Float
            } else {
                Ty::Float32
            });
        }
        if *a == Ty::Long || *b == Ty::Long {
            return Some(Ty::Long);
        }
        Some(Ty::Int)
    }

    pub fn can_widen_to(&self, target: &Ty) -> bool {
        matches!(
            (self, target),
            (Ty::Byte, Ty::Int | Ty::Long | Ty::Float32 | Ty::Float)
                | (Ty::Char, Ty::Int | Ty::Long)
                | (Ty::Int, Ty::Long | Ty::Float)
                | (Ty::Float32, Ty::Float)
        )
    }

    pub fn unwrap_nullable(&self) -> Option<&Ty> {
        match self {
            Ty::Nullable(inner) => Some(inner),
            _ => None,
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ty::Void => write!(f, "void"),
            Ty::Byte => write!(f, "byte"),
            Ty::Char => write!(f, "char"),
            Ty::Int => write!(f, "int"),
            Ty::Long => write!(f, "long"),
            Ty::Float32 => write!(f, "float"),
            Ty::Float => write!(f, "double"),
            Ty::Bool => write!(f, "bool"),
            Ty::String => write!(f, "String"),
            Ty::Null => write!(f, "null"),
            Ty::Class(n) | Ty::Enum(n) => write!(f, "{}", n),
            Ty::Dyn(n) => write!(f, "dyn {}", n),
            Ty::Box(inner) => write!(f, "Box<{}>", inner),
            Ty::Vec(inner) => write!(f, "Vec<{}>", inner),
            Ty::Map(k, v) => write!(f, "HashMap<{}, {}>", k, v),
            Ty::Set(inner) => write!(f, "HashSet<{}>", inner),
            Ty::Nullable(inner) => write!(f, "{}?", inner),
            Ty::Ref { mutable: true, inner } => write!(f, "&mut {}", inner),
            Ty::Ref { mutable: false, inner } => write!(f, "&{}", inner),
            Ty::Fn { params, ret } => {
                let ps: Vec<String> = params.iter().map(|p| p.to_string()).collect();
                write!(f, "Fn<({}) -> {}>", ps.join(", "), ret)
            }
            Ty::Error => write!(f, "<error>"),
        }
    }
}
