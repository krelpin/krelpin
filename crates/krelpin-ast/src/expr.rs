use krelpin_span::Span;

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    IntLit(i64),
    FloatLit(f64),
    BoolLit(bool),
    StringLit(String),
    Null,
    Ident(String),
    This,
    New {
        class_name: String,
        type_args: Vec<crate::TypeExpr>,
        args: Vec<Expr>,
    },
    FieldAccess {
        object: Box<Expr>,
        field: String,
    },
    SafeFieldAccess {
        object: Box<Expr>,
        field: String,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    Switch {
        scrutinee: Box<Expr>,
        arms: Vec<SwitchArm>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Borrow {
        mutable: bool,
        expr: Box<Expr>,
    },
    Elvis {
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Ternary {
        cond: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
    },
    Cast {
        expr: Box<Expr>,
        ty: crate::TypeExpr,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
    ArrayLit(Vec<Expr>),
    GenericType {
        name: String,
        type_args: Vec<crate::TypeExpr>,
    },
    Lambda {
        params: Vec<(Option<crate::TypeExpr>, String)>,
        body: LambdaBody,
    },
    Await(Box<Expr>),
}

#[derive(Debug, Clone)]
pub enum LambdaBody {
    Expr(Box<Expr>),
    Block(crate::Block),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
    BitNot,
}

#[derive(Debug, Clone)]
pub enum SwitchBody {
    Expr(Expr),
    Block(crate::Block),
}

#[derive(Debug, Clone)]
pub struct SwitchArm {
    pub pattern: Pattern,
    pub body: SwitchBody,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    EnumUnit {
        enum_name: String,
        variant: String,
        span: Span,
    },
    EnumTuple {
        enum_name: String,
        variant: String,
        bindings: Vec<String>,
        span: Span,
    },
    IntLit(i64, Span),
    BoolLit(bool, Span),
    StringLit(String, Span),
    Wildcard(Span),
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::EnumUnit { span, .. }
            | Pattern::EnumTuple { span, .. }
            | Pattern::IntLit(_, span)
            | Pattern::BoolLit(_, span)
            | Pattern::StringLit(_, span)
            | Pattern::Wildcard(span) => *span,
        }
    }
}
