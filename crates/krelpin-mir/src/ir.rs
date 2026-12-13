use krelpin_ast::{AssignOp, MethodKind};
use krelpin_sema::{MethodSig, Ty, TypedAssignTarget, TypedExpr, TypedExternFn, VariantInfo};

#[derive(Debug, Clone)]
pub struct MirStaticField {
    pub class_name: String,
    pub name: String,
    pub ty: Ty,
    pub init: TypedExpr,
}

#[derive(Debug, Clone)]
pub struct MirLambdaDef {
    pub symbol: String,
    pub captures: Vec<(String, Ty)>,
    pub params: Vec<(String, Ty)>,
    pub ret_ty: Ty,
    pub body: MirBlock,
}

#[derive(Debug, Clone)]
pub struct MirProgram {
    pub entry_class: String,
    pub classes: Vec<MirClass>,
    pub interfaces: Vec<MirInterface>,
    pub enums: Vec<MirEnum>,
    pub extern_fns: Vec<TypedExternFn>,
    pub link_libs: Vec<String>,
    pub static_fields: Vec<MirStaticField>,
    pub lambdas: Vec<MirLambdaDef>,
    pub functions: Vec<MirFunction>,
}

#[derive(Debug, Clone)]
pub struct MirInterface {
    pub name: String,
    pub methods: Vec<MethodSig>,
}

#[derive(Debug, Clone)]
pub struct MirClass {
    pub name: String,
    pub implements: Vec<String>,
    pub fields: Vec<(String, Ty)>,
    pub has_drop: bool,
}

#[derive(Debug, Clone)]
pub struct MirEnum {
    pub name: String,
    pub variants: Vec<VariantInfo>,
}

#[derive(Debug, Clone)]
pub enum MirReceiver {
    None,
    Borrow(String),
    MutBorrow(String),
    Move(String),
}

#[derive(Debug, Clone)]
pub struct MirFunction {
    pub symbol: String,
    pub is_constructor: bool,
    pub owner_class: String,
    pub receiver: MirReceiver,
    pub params: Vec<(String, Ty)>,
    pub ret_ty: Ty,
    pub throws_ty: Option<Ty>,
    pub body: MirBlock,
}

#[derive(Debug, Clone)]
pub struct MirBlock {
    pub stmts: Vec<MirStmt>,
}

#[derive(Debug, Clone)]
pub enum MirStmt {
    VarDecl {
        name: String,
        ty: Ty,
        init: TypedExpr,
    },
    Assign {
        target: TypedAssignTarget,
        op: AssignOp,
        value: TypedExpr,
    },
    Return(Option<TypedExpr>),
    Throw(TypedExpr),
    TryCatch {
        try_block: MirBlock,
        catch_ty: Ty,
        catch_var: String,
        catch_block: MirBlock,
        finally_block: Option<MirBlock>,
    },
    If {
        cond: TypedExpr,
        then_branch: MirBlock,
        else_branch: Option<MirBlock>,
    },
    While {
        cond: TypedExpr,
        body: MirBlock,
    },
    For {
        init: Option<Box<MirStmt>>,
        cond: Option<TypedExpr>,
        step: Option<Box<MirStmt>>,
        body: MirBlock,
    },
    Break,
    Continue,
    Block(MirBlock),
    Expr(TypedExpr),

    Drop {
        var_name: String,
        class_name: String,
    },
}

pub fn mangle_method(class_name: &str, method_name: &str) -> String {
    format!("Krp_{}_{}", class_name, method_name)
}

pub fn mangle_ctor(class_name: &str, ctor_index: usize) -> String {
    if ctor_index == 0 {
        format!("Krp_{}__new", class_name)
    } else {
        format!("Krp_{}__new_{}", class_name, ctor_index)
    }
}

pub fn method_kind_to_receiver(class_name: &str, kind: MethodKind) -> MirReceiver {
    match kind {
        MethodKind::Static => MirReceiver::None,
        MethodKind::Borrow => MirReceiver::Borrow(class_name.to_string()),
        MethodKind::MutBorrow => MirReceiver::MutBorrow(class_name.to_string()),
        MethodKind::Move => MirReceiver::Move(class_name.to_string()),
    }
}
