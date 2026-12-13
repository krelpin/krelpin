mod compile;
mod drop_glue;
mod emit;
mod emit_builtins;
mod emit_expr;
mod emit_stmt;
mod prelude;
mod types;

pub use compile::{compile_c_to_binary, CompileOptions, OptLevel};
pub use emit::emit_c;
