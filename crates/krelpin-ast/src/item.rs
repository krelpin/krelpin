use crate::{Block, Expr, TypeExpr};
use krelpin_span::Span;

#[derive(Debug, Clone)]
pub struct PackageDecl {
    pub segments: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ImportKind {

    File(String),

    Package {
        segments: Vec<String>,
        wildcard: bool,
    },
}

#[derive(Debug, Clone)]
pub struct ImportDecl {
    pub kind: ImportKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Program {
    pub package: Option<PackageDecl>,
    pub imports: Vec<ImportDecl>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone)]
pub struct Annotation {
    pub name: String,
    pub args: Vec<crate::Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Item {
    Class(ClassDecl),
    Interface(InterfaceDecl),
    Enum(EnumDecl),
    Macro(MacroDecl),
    Extern(ExternBlock),
}

#[derive(Debug, Clone)]
pub struct ExternBlock {
    pub annotations: Vec<Annotation>,
    pub vis: Visibility,
    pub abi: String,
    pub name: String,
    pub methods: Vec<ExternMethod>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ExternMethod {
    pub annotations: Vec<Annotation>,
    pub vis: Visibility,
    pub ret_ty: TypeExpr,
    pub name: String,
    pub params: Vec<Param>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MacroDecl {
    pub vis: Visibility,
    pub name: String,
    pub fields: Vec<FieldDecl>,
    pub constructors: Vec<ConstructorDecl>,
    pub hooks: Vec<MethodDecl>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct InterfaceDecl {
    pub vis: Visibility,
    pub name: String,
    pub type_params: Vec<GenericParam>,
    pub methods: Vec<InterfaceMethod>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct InterfaceMethod {
    pub kind: MethodKind,
    pub ret_ty: TypeExpr,
    pub name: String,
    pub params: Vec<Param>,
    pub throws_ty: Option<TypeExpr>,
    pub default_body: Option<Block>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Private,
}

#[derive(Debug, Clone)]
pub struct GenericParam {
    pub name: String,
    pub bounds: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct StaticFieldDecl {
    pub annotations: Vec<Annotation>,
    pub vis: Visibility,
    pub mutable: bool,
    pub ty: TypeExpr,
    pub name: String,
    pub init: crate::Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ClassDecl {
    pub annotations: Vec<Annotation>,
    pub vis: Visibility,
    pub name: String,
    pub type_params: Vec<GenericParam>,
    pub implements: Vec<TypeExpr>,
    pub fields: Vec<FieldDecl>,
    pub static_fields: Vec<StaticFieldDecl>,
    pub constructors: Vec<ConstructorDecl>,
    pub methods: Vec<MethodDecl>,
    pub nested_classes: Vec<ClassDecl>,
    pub is_std: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FieldDecl {
    pub annotations: Vec<Annotation>,
    pub vis: Visibility,
    pub ty: TypeExpr,
    pub name: String,
    pub default_init: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ConstructorDecl {
    pub annotations: Vec<Annotation>,
    pub vis: Visibility,
    pub name: String,
    pub params: Vec<Param>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodKind {
    Static,
    Borrow,
    MutBorrow,
    Move,
}

#[derive(Debug, Clone)]
pub struct MethodDecl {
    pub annotations: Vec<Annotation>,
    pub vis: Visibility,
    pub kind: MethodKind,
    pub is_async: bool,
    pub ret_ty: TypeExpr,
    pub name: String,
    pub type_params: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub throws_ty: Option<TypeExpr>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub ty: TypeExpr,
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub annotations: Vec<Annotation>,
    pub vis: Visibility,
    pub name: String,
    pub type_params: Vec<GenericParam>,
    pub variants: Vec<EnumVariant>,
    pub methods: Vec<MethodDecl>,
    pub is_std: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct EnumVariant {
    pub name: String,
    pub kind: VariantKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum VariantKind {
    Unit,
    Tuple(Vec<(TypeExpr, String)>),
}
