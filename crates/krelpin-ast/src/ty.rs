use krelpin_span::Span;

#[derive(Debug, Clone)]
pub enum TypeExpr {
    Void(Span),
    Named(String, Span),
    Generic {
        name: String,
        args: Vec<TypeExpr>,
        span: Span,
    },
    Dyn(String, Vec<TypeExpr>, Span),
    Nullable(Box<TypeExpr>, Span),
    Ref {
        mutable: bool,
        inner: Box<TypeExpr>,
        span: Span,
    },
    Fn {
        params: Vec<TypeExpr>,
        ret: Box<TypeExpr>,
        span: Span,
    },
}

impl TypeExpr {
    pub fn span(&self) -> Span {
        match self {
            TypeExpr::Void(s)
            | TypeExpr::Named(_, s)
            | TypeExpr::Dyn(_, _, s)
            | TypeExpr::Nullable(_, s) => *s,
            TypeExpr::Generic { span, .. }
            | TypeExpr::Ref { span, .. }
            | TypeExpr::Fn { span, .. } => *span,
        }
    }
}
