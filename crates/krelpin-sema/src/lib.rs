mod async_lower;
pub mod borrow;
mod builtin_calls;
mod call_check;
pub mod checker;
mod expr_check;
mod generic_call;
pub mod hir;
mod match_check;
pub mod mono;
pub mod nested;
pub mod symbols;
pub mod types;

pub use checker::check_program;
pub use hir::*;
pub use mono::monomorphize;
pub use symbols::{ClassInfo, EnumInfo, MethodSig, SymbolTable, VariantInfo, VariantPayload};
pub use types::Ty;
