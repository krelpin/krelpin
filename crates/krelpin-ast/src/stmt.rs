use crate::{Expr, TypeExpr};
use krelpin_span::Span;

#[derive(Debug, Clone)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    VarDecl {
        mutable: bool,
        ty: Option<TypeExpr>,
        name: String,
        init: Expr,
        span: Span,
    },
    Assign {
        target: AssignTarget,
        op: AssignOp,
        value: Expr,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Throw {
        value: Expr,
        span: Span,
    },
    TryCatch {
        try_block: Block,
        catch_ty: TypeExpr,
        catch_var: String,
        catch_block: Block,
        finally_block: Option<Block>,
        span: Span,
    },
    If {
        cond: Expr,
        then_branch: Block,
        else_branch: Option<Block>,
        span: Span,
    },
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    For {
        init: Option<Box<Stmt>>,
        cond: Option<Expr>,
        step: Option<Box<Stmt>>,
        body: Block,
        span: Span,
    },
    ForEach {
        var_ty: Option<TypeExpr>,
        var_name: String,
        iterable: Expr,
        body: Block,
        span: Span,
    },
    Unsafe {
        body: Block,
        span: Span,
    },
    Break(Span),
    Continue(Span),

    EmitBlock {
        target: String,
        method: String,
        template_span: Span,
        span: Span,
    },
    Block(Block),
    Expr(Expr, Span),
}

#[derive(Debug, Clone)]
pub enum AssignTarget {
    Ident(String, Span),
    Field {
        object: Expr,
        field: String,
        span: Span,
    },
    Index {
        object: Expr,
        index: Expr,
        span: Span,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
    ModAssign,
    BitAndAssign,
    BitOrAssign,
    BitXorAssign,
    ShlAssign,
    ShrAssign,
}
