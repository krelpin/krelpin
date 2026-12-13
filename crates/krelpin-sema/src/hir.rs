use crate::symbols::{MethodSig, SymbolTable, VariantInfo};
use crate::types::Ty;
use krelpin_ast::{AssignOp, BinOp, MethodKind, UnaryOp};
use krelpin_span::Span;

#[derive(Debug, Clone)]
pub struct TypedLambdaDef {
    pub symbol: String,
    pub captures: Vec<(String, Ty)>,
    pub params: Vec<(String, Ty)>,
    pub ret_ty: Ty,
    pub body: TypedBlock,
}

#[derive(Debug, Clone)]
pub struct TypedExternFn {
    pub c_symbol: String,
    pub params: Vec<(String, Ty)>,
    pub ret_ty: Ty,
}

#[derive(Debug, Clone)]
pub struct TypedProgram {
    pub symbols: SymbolTable,
    pub entry_class: String,
    pub classes: Vec<TypedClass>,
    pub interfaces: Vec<TypedInterface>,
    pub enums: Vec<TypedEnum>,
    pub extern_fns: Vec<TypedExternFn>,
    pub link_libs: Vec<String>,
    pub lambdas: Vec<TypedLambdaDef>,
    pub warnings: Vec<krelpin_span::Diagnostic>,
}

#[derive(Debug, Clone)]
pub struct TypedInterface {
    pub name: String,
    pub methods: Vec<MethodSig>,
}

#[derive(Debug, Clone)]
pub struct TypedStaticField {
    pub name: String,
    pub ty: Ty,
    pub init: TypedExpr,
}

#[derive(Debug, Clone)]
pub struct TypedClass {
    pub name: String,
    pub implements: Vec<String>,
    pub fields: Vec<(String, Ty)>,
    pub static_fields: Vec<TypedStaticField>,
    pub constructors: Vec<TypedConstructor>,
    pub methods: Vec<TypedMethod>,
    pub has_drop: bool,
}

#[derive(Debug, Clone)]
pub struct TypedConstructor {
    pub params: Vec<(String, Ty)>,
    pub body: TypedBlock,
}

#[derive(Debug, Clone)]
pub struct TypedMethod {
    pub name: String,
    pub kind: MethodKind,
    pub params: Vec<(String, Ty)>,
    pub ret_ty: Ty,
    pub throws_ty: Option<Ty>,
    pub body: TypedBlock,
}

#[derive(Debug, Clone)]
pub struct TypedEnum {
    pub name: String,
    pub variants: Vec<VariantInfo>,
    pub methods: Vec<TypedMethod>,
}

#[derive(Debug, Clone)]
pub struct TypedBlock {
    pub stmts: Vec<TypedStmt>,
}

#[derive(Debug, Clone)]
pub enum TypedStmt {
    VarDecl {
        name: String,
        ty: Ty,
        mutable: bool,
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
        try_block: TypedBlock,
        catch_ty: Ty,
        catch_var: String,
        catch_block: TypedBlock,
        finally_block: Option<TypedBlock>,
    },
    If {
        cond: TypedExpr,
        then_branch: TypedBlock,
        else_branch: Option<TypedBlock>,
    },
    While {
        cond: TypedExpr,
        body: TypedBlock,
    },
    For {
        init: Option<Box<TypedStmt>>,
        cond: Option<TypedExpr>,
        step: Option<Box<TypedStmt>>,
        body: TypedBlock,
    },
    Break,
    Continue,
    Block(TypedBlock),
    Expr(TypedExpr),
}

#[derive(Debug, Clone)]
pub enum TypedAssignTarget {
    Local(String),
    Field {
        object: TypedExpr,
        field: String,
        is_ptr: bool,
    },
    StaticField {
        class_name: String,
        field_name: String,
    },
    Index {
        object: TypedExpr,
        index: TypedExpr,
        inner_ty: Ty,
    },
}

#[derive(Debug, Clone)]
pub struct TypedExpr {
    pub kind: TypedExprKind,
    pub ty: Ty,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntMethodKind {
    Abs,
    Signum,
    IsEven,
    IsOdd,
    IsPowerOfTwo,
    NextPowerOfTwo,
    CountOnes,
    AbsDiff,
    DivCeil,
    CheckedAdd,
    CheckedSub,
    CheckedDiv,
    SaturatingAdd,
    SaturatingSub,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatMethodKind {
    Abs,
    Floor,
    Ceil,
    Round,
    Sqrt,
    Pow,
    Sin,
    Cos,
    Tan,
    Atan2,
    Log,
    Log10,
    Exp,
    IsNaN,
    IsInfinite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VecMethodKind {
    Push,
    Pop,
    Get,
    Set,
    First,
    Last,
    Remove,
    Insert,
    Slice,
    Contains,
    ForEach,
    Map,
    Filter,
    Any,
    All,
    Len,
    Capacity,
    IsEmpty,
    Clear,
    Reserve,
    Swap,
    Reverse,
}

impl VecMethodKind {
    pub fn is_mut(self) -> bool {
        matches!(
            self,
            Self::Push
                | Self::Pop
                | Self::Set
                | Self::Remove
                | Self::Insert
                | Self::Clear
                | Self::Reserve
                | Self::Swap
                | Self::Reverse
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapMethodKind {
    Put,
    Get,
    ContainsKey,
    Remove,
    Len,
    IsEmpty,
    Clear,
    Keys,
    Values,
}

impl MapMethodKind {
    pub fn is_mut(self) -> bool {
        matches!(self, Self::Put | Self::Remove | Self::Clear)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetMethodKind {
    Insert,
    Contains,
    Remove,
    Len,
    IsEmpty,
    Clear,
    ToVec,
}

impl SetMethodKind {
    pub fn is_mut(self) -> bool {
        matches!(self, Self::Insert | Self::Remove | Self::Clear)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringMethodKind {
    Len,
    IsEmpty,
    Capacity,
    Repeat,
    StartsWith,
    EndsWith,
    Contains,
    Trim,
    ToUpper,
    ToLower,
    Replace,
    IndexOf,
    LastIndexOf,
    Slice,
    ByteAt,
    ToBytes,
    Split,
    Push,
    PushInt,
    PushByte,
    PushLine,
    Clear,
    Reserve,
}

impl StringMethodKind {
    pub fn is_mut(self) -> bool {
        matches!(
            self,
            Self::Push | Self::PushInt | Self::PushByte | Self::PushLine | Self::Clear | Self::Reserve
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysCallKind {
    WriteStdout,
    WriteStderr,
    FlushStdout,
    ReadLine,
    ReadFile,
    WriteFile,
    ReadBytes,
    WriteBytes,
    StringFromBytes,
    AppendFile,
    DeleteFile,
    RenameFile,
    FileExists,
    FileSize,
    DirExists,
    CreateDir,
    RemoveDir,
    DirOpen,
    DirNext,
    DirClose,
    ArgCount,
    ArgAt,
    CurrentDir,
    TempDir,
    OsName,
    ParseInt,
    ParseDouble,
    EnvGet,
    EnvSet,
    EnvRemove,
    NowMillis,
    MonotonicMillis,
    SleepMillis,
    ExecStatus,
    ExecOutput,
    TcpBind,
    TcpAccept,
    TcpConnect,
    TcpWrite,
    TcpRead,
    TcpWriteBytes,
    TcpReadBytes,
    UdpBind,
    UdpSendTo,
    UdpRecv,
    UdpSendBytesTo,
    UdpRecvBytes,
    SocketSetNonBlocking,
    SocketLocalPort,
    SocketClose,
    ThreadSpawn,
    ThreadJoin,
    ThreadYield,
    MutexNew,
    MutexLock,
    MutexUnlock,
    MutexFree,
    AtomicNew,
    AtomicLoad,
    AtomicStore,
    AtomicFetchAdd,
    AtomicFetchSub,
    AtomicCas,
    AtomicFree,
    ChanNew,
    ChanSendInt,
    ChanRecvInt,
    ChanTryRecvInt,
    ChanSendStr,
    ChanRecvStr,
    ChanTryRecvStr,
    ChanClose,
    ChanLen,
    ChanFree,
    LiveAllocs,
    Exit,
}

#[derive(Debug, Clone)]
pub enum TypedExprKind {
    IntLit(i64),
    FloatLit(f64),
    BoolLit(bool),
    StringLit(String),
    Null,
    Local(String),
    This { is_ptr: bool },
    StringMethod {
        method: StringMethodKind,
        receiver: Box<TypedExpr>,
        args: Vec<TypedExpr>,
    },
    IntMethod {
        method: IntMethodKind,
        receiver: Box<TypedExpr>,
        args: Vec<TypedExpr>,
    },
    FloatMethod {
        method: FloatMethodKind,
        receiver: Box<TypedExpr>,
        args: Vec<TypedExpr>,
    },
    VecNew {
        inner_ty: Ty,
    },
    VecMethod {
        method: VecMethodKind,
        inner_ty: Ty,
        receiver: Box<TypedExpr>,
        args: Vec<TypedExpr>,
    },
    MapNew {
        key_ty: Ty,
        val_ty: Ty,
    },
    MapMethod {
        method: MapMethodKind,
        key_ty: Ty,
        val_ty: Ty,
        receiver: Box<TypedExpr>,
        args: Vec<TypedExpr>,
    },
    SetNew {
        inner_ty: Ty,
    },
    SetMethod {
        method: SetMethodKind,
        inner_ty: Ty,
        receiver: Box<TypedExpr>,
        args: Vec<TypedExpr>,
    },
    New {
        class_name: String,
        ctor_index: usize,
        args: Vec<TypedExpr>,
    },
    BoxNew {
        inner_ty: Ty,
        value: Box<TypedExpr>,
    },
    BoxUnbox {
        inner_ty: Ty,
        expr: Box<TypedExpr>,
        was_nullable: bool,
    },
    BoxBorrow {
        mutable: bool,
        inner_ty: Ty,
        expr: Box<TypedExpr>,
    },
    SafeFieldAccess {
        object: Box<TypedExpr>,
        field: String,
        inner_ty: Ty,
    },
    FieldAccess {
        object: Box<TypedExpr>,
        field: String,
        is_ptr: bool,
    },
    StaticField {
        class_name: String,
        field_name: String,
    },
    MethodCall {
        class_name: String,
        method_name: String,
        kind: MethodKind,
        receiver: Box<TypedExpr>,
        receiver_is_ptr: bool,
        args: Vec<TypedExpr>,
        throws_ty: Option<Ty>,
    },
    DynMethodCall {
        interface_name: String,
        method_name: String,
        kind: MethodKind,
        receiver: Box<TypedExpr>,
        args: Vec<TypedExpr>,
        throws_ty: Option<Ty>,
    },
    MakeDyn {
        class_name: String,
        interface_name: String,
        expr: Box<TypedExpr>,
    },
    StaticCall {
        class_name: String,
        method_name: String,
        args: Vec<TypedExpr>,
        throws_ty: Option<Ty>,
    },
    ExternCall {
        c_symbol: String,
        param_tys: Vec<Ty>,
        args: Vec<TypedExpr>,
        ret_ty: Ty,
    },
    SysCall {
        kind: SysCallKind,
        args: Vec<TypedExpr>,
    },
    EnumUnit {
        enum_name: String,
        variant: String,
    },
    EnumTuple {
        enum_name: String,
        variant: String,
        args: Vec<TypedExpr>,
    },
    Switch {
        kind: TypedSwitchKind,
        scrutinee: Box<TypedExpr>,
        scrutinee_is_ptr: bool,
        arms: Vec<TypedSwitchArm>,
    },
    Index {
        object: Box<TypedExpr>,
        index: Box<TypedExpr>,
    },
    ArrayLit {
        elem_ty: Ty,
        elems: Vec<TypedExpr>,
    },
    Lambda {
        symbol: String,
        captures: Vec<(String, Ty)>,
        params: Vec<Ty>,
        ret_ty: Box<Ty>,
    },
    FnCall {
        callee: Box<TypedExpr>,
        args: Vec<TypedExpr>,
    },
    Binary {
        op: BinOp,
        left: Box<TypedExpr>,
        right: Box<TypedExpr>,
    },
    StringConcat {
        left: Box<TypedExpr>,
        right: Box<TypedExpr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<TypedExpr>,
    },
    Borrow {
        mutable: bool,
        expr: Box<TypedExpr>,
    },
    Elvis {
        left: Box<TypedExpr>,
        right: Box<TypedExpr>,
    },
    Ternary {
        cond: Box<TypedExpr>,
        then_expr: Box<TypedExpr>,
        else_expr: Box<TypedExpr>,
    },
    Cast {
        expr: Box<TypedExpr>,
        target_ty: Ty,
    },
    WrapNullable(Box<TypedExpr>),
    Await {
        future: Box<TypedExpr>,
        fut_ty: Ty,
        poll_enum_name: String,
        ready_ty: Ty,
    },
}

#[derive(Debug, Clone)]
pub enum TypedSwitchKind {
    Enum(String),
    Int,
    Bool,
    String,
}

#[derive(Debug, Clone)]
pub enum TypedSwitchBody {
    Expr(TypedExpr),
    Block(TypedBlock),
}

#[derive(Debug, Clone)]
pub struct TypedSwitchArm {
    pub pattern: TypedPattern,
    pub body: TypedSwitchBody,
}

#[derive(Debug, Clone)]
pub enum TypedPattern {
    Unit {
        variant: String,
    },
    Tuple {
        variant: String,
        bindings: Vec<(String, Ty)>,
    },
    IntLit(i64),
    BoolLit(bool),
    StringLit(String),
    Wildcard,
}
