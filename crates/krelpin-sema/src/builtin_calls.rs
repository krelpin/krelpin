use crate::checker::TypeChecker;
use crate::hir::*;
use crate::types::Ty;
use krelpin_ast::Expr;
use krelpin_span::{Diagnostic, Span};

impl TypeChecker {
    pub(crate) fn check_sys_call(&mut self, name: &str, args: &[Expr], span: Span) -> TypedExpr {
        let opt_str = || Ty::Nullable(Box::new(Ty::String));
        let opt_int = || Ty::Nullable(Box::new(Ty::Int));
        let opt_long = || Ty::Nullable(Box::new(Ty::Long));
        let opt_float = || Ty::Nullable(Box::new(Ty::Float));
        let vec_byte = || Ty::Vec(Box::new(Ty::Byte));
        let opt_bytes = || Ty::Nullable(Box::new(Ty::Vec(Box::new(Ty::Byte))));
        let p = |n: &str, t: Ty| (n.to_string(), t);

        let (kind, expected_params, ret_ty): (SysCallKind, Vec<(String, Ty)>, Ty) = match name {
            "writeStdout" => (SysCallKind::WriteStdout, vec![p("text", Ty::String)], Ty::Void),
            "writeStderr" => (SysCallKind::WriteStderr, vec![p("text", Ty::String)], Ty::Void),
            "flushStdout" => (SysCallKind::FlushStdout, vec![], Ty::Void),
            "readLine" => (SysCallKind::ReadLine, vec![], Ty::String),
            "readFile" => (SysCallKind::ReadFile, vec![p("path", Ty::String)], opt_str()),
            "writeFile" => (
                SysCallKind::WriteFile,
                vec![p("path", Ty::String), p("content", Ty::String)],
                Ty::Bool,
            ),
            "readBytes" => (SysCallKind::ReadBytes, vec![p("path", Ty::String)], opt_bytes()),
            "writeBytes" => (
                SysCallKind::WriteBytes,
                vec![p("path", Ty::String), p("data", vec_byte())],
                Ty::Bool,
            ),
            "stringFromBytes" => (
                SysCallKind::StringFromBytes,
                vec![p("data", vec_byte())],
                Ty::String,
            ),
            "appendFile" => (
                SysCallKind::AppendFile,
                vec![p("path", Ty::String), p("content", Ty::String)],
                Ty::Bool,
            ),
            "deleteFile" => (SysCallKind::DeleteFile, vec![p("path", Ty::String)], Ty::Bool),
            "renameFile" => (
                SysCallKind::RenameFile,
                vec![p("from", Ty::String), p("to", Ty::String)],
                Ty::Bool,
            ),
            "fileExists" => (SysCallKind::FileExists, vec![p("path", Ty::String)], Ty::Bool),
            "fileSize" => (SysCallKind::FileSize, vec![p("path", Ty::String)], opt_long()),
            "dirExists" => (SysCallKind::DirExists, vec![p("path", Ty::String)], Ty::Bool),
            "createDir" => (SysCallKind::CreateDir, vec![p("path", Ty::String)], Ty::Bool),
            "removeDir" => (SysCallKind::RemoveDir, vec![p("path", Ty::String)], Ty::Bool),
            "dirOpen" => (SysCallKind::DirOpen, vec![p("path", Ty::String)], Ty::Long),
            "dirNext" => (SysCallKind::DirNext, vec![p("handle", Ty::Long)], opt_str()),
            "dirClose" => (SysCallKind::DirClose, vec![p("handle", Ty::Long)], Ty::Void),
            "argCount" => (SysCallKind::ArgCount, vec![], Ty::Int),
            "argAt" => (SysCallKind::ArgAt, vec![p("index", Ty::Int)], opt_str()),
            "currentDir" => (SysCallKind::CurrentDir, vec![], Ty::String),
            "tempDir" => (SysCallKind::TempDir, vec![], Ty::String),
            "osName" => (SysCallKind::OsName, vec![], Ty::String),
            "parseInt" => (SysCallKind::ParseInt, vec![p("text", Ty::String)], opt_int()),
            "parseDouble" => (
                SysCallKind::ParseDouble,
                vec![p("text", Ty::String)],
                opt_float(),
            ),
            "envGet" => (SysCallKind::EnvGet, vec![p("key", Ty::String)], opt_str()),
            "envSet" => (
                SysCallKind::EnvSet,
                vec![p("key", Ty::String), p("value", Ty::String)],
                Ty::Bool,
            ),
            "envRemove" => (SysCallKind::EnvRemove, vec![p("key", Ty::String)], Ty::Bool),
            "nowMillis" => (SysCallKind::NowMillis, vec![], Ty::Long),
            "monotonicMillis" => (SysCallKind::MonotonicMillis, vec![], Ty::Long),
            "sleepMillis" => (SysCallKind::SleepMillis, vec![p("ms", Ty::Long)], Ty::Void),
            "execStatus" => (SysCallKind::ExecStatus, vec![p("cmd", Ty::String)], Ty::Int),
            "execOutput" => (SysCallKind::ExecOutput, vec![p("cmd", Ty::String)], opt_str()),
            "tcpBind" => (
                SysCallKind::TcpBind,
                vec![p("host", Ty::String), p("port", Ty::Int)],
                Ty::Int,
            ),
            "tcpAccept" => (SysCallKind::TcpAccept, vec![p("fd", Ty::Int)], Ty::Int),
            "tcpConnect" => (
                SysCallKind::TcpConnect,
                vec![p("host", Ty::String), p("port", Ty::Int)],
                Ty::Int,
            ),
            "tcpWrite" => (
                SysCallKind::TcpWrite,
                vec![p("fd", Ty::Int), p("data", Ty::String)],
                Ty::Int,
            ),
            "tcpRead" => (
                SysCallKind::TcpRead,
                vec![p("fd", Ty::Int), p("maxBytes", Ty::Int)],
                opt_str(),
            ),
            "tcpWriteBytes" => (
                SysCallKind::TcpWriteBytes,
                vec![p("fd", Ty::Int), p("data", vec_byte())],
                Ty::Int,
            ),
            "tcpReadBytes" => (
                SysCallKind::TcpReadBytes,
                vec![p("fd", Ty::Int), p("maxBytes", Ty::Int)],
                opt_bytes(),
            ),
            "udpBind" => (
                SysCallKind::UdpBind,
                vec![p("host", Ty::String), p("port", Ty::Int)],
                Ty::Int,
            ),
            "udpSendTo" => (
                SysCallKind::UdpSendTo,
                vec![
                    p("fd", Ty::Int),
                    p("host", Ty::String),
                    p("port", Ty::Int),
                    p("data", Ty::String),
                ],
                Ty::Int,
            ),
            "udpRecv" => (
                SysCallKind::UdpRecv,
                vec![p("fd", Ty::Int), p("maxBytes", Ty::Int)],
                opt_str(),
            ),
            "udpSendBytesTo" => (
                SysCallKind::UdpSendBytesTo,
                vec![
                    p("fd", Ty::Int),
                    p("host", Ty::String),
                    p("port", Ty::Int),
                    p("data", vec_byte()),
                ],
                Ty::Int,
            ),
            "udpRecvBytes" => (
                SysCallKind::UdpRecvBytes,
                vec![p("fd", Ty::Int), p("maxBytes", Ty::Int)],
                opt_bytes(),
            ),
            "socketSetNonBlocking" => (
                SysCallKind::SocketSetNonBlocking,
                vec![p("fd", Ty::Int), p("enabled", Ty::Bool)],
                Ty::Bool,
            ),
            "socketLocalPort" => (SysCallKind::SocketLocalPort, vec![p("fd", Ty::Int)], Ty::Int),
            "socketClose" => (SysCallKind::SocketClose, vec![p("fd", Ty::Int)], Ty::Void),
            "threadSpawn" => (
                SysCallKind::ThreadSpawn,
                vec![p(
                    "task",
                    Ty::Fn {
                        params: vec![],
                        ret: Box::new(Ty::Void),
                    },
                )],
                Ty::Long,
            ),
            "threadJoin" => (SysCallKind::ThreadJoin, vec![p("handle", Ty::Long)], Ty::Void),
            "threadYield" => (SysCallKind::ThreadYield, vec![], Ty::Void),
            "mutexNew" => (SysCallKind::MutexNew, vec![], Ty::Long),
            "mutexLock" => (SysCallKind::MutexLock, vec![p("handle", Ty::Long)], Ty::Void),
            "mutexUnlock" => (SysCallKind::MutexUnlock, vec![p("handle", Ty::Long)], Ty::Void),
            "mutexFree" => (SysCallKind::MutexFree, vec![p("handle", Ty::Long)], Ty::Void),
            "atomicNew" => (SysCallKind::AtomicNew, vec![p("initial", Ty::Long)], Ty::Long),
            "atomicLoad" => (SysCallKind::AtomicLoad, vec![p("handle", Ty::Long)], Ty::Int),
            "atomicStore" => (
                SysCallKind::AtomicStore,
                vec![p("handle", Ty::Long), p("value", Ty::Long)],
                Ty::Void,
            ),
            "atomicFetchAdd" => (
                SysCallKind::AtomicFetchAdd,
                vec![p("handle", Ty::Long), p("delta", Ty::Long)],
                Ty::Int,
            ),
            "atomicFetchSub" => (
                SysCallKind::AtomicFetchSub,
                vec![p("handle", Ty::Long), p("delta", Ty::Long)],
                Ty::Int,
            ),
            "atomicCas" => (
                SysCallKind::AtomicCas,
                vec![
                    p("handle", Ty::Long),
                    p("expected", Ty::Long),
                    p("desired", Ty::Long),
                ],
                Ty::Bool,
            ),
            "atomicFree" => (SysCallKind::AtomicFree, vec![p("handle", Ty::Long)], Ty::Void),
            "chanNew" => (SysCallKind::ChanNew, vec![], Ty::Long),
            "chanSendInt" => (
                SysCallKind::ChanSendInt,
                vec![p("handle", Ty::Long), p("value", Ty::Int)],
                Ty::Bool,
            ),
            "chanRecvInt" => (SysCallKind::ChanRecvInt, vec![p("handle", Ty::Long)], opt_int()),
            "chanTryRecvInt" => (
                SysCallKind::ChanTryRecvInt,
                vec![p("handle", Ty::Long)],
                opt_int(),
            ),
            "chanSendStr" => (
                SysCallKind::ChanSendStr,
                vec![p("handle", Ty::Long), p("value", Ty::String)],
                Ty::Bool,
            ),
            "chanRecvStr" => (SysCallKind::ChanRecvStr, vec![p("handle", Ty::Long)], opt_str()),
            "chanTryRecvStr" => (
                SysCallKind::ChanTryRecvStr,
                vec![p("handle", Ty::Long)],
                opt_str(),
            ),
            "chanClose" => (SysCallKind::ChanClose, vec![p("handle", Ty::Long)], Ty::Void),
            "chanLen" => (SysCallKind::ChanLen, vec![p("handle", Ty::Long)], Ty::Int),
            "chanFree" => (SysCallKind::ChanFree, vec![p("handle", Ty::Long)], Ty::Void),
            "liveAllocs" => (SysCallKind::LiveAllocs, vec![], Ty::Long),
            "exit" => (SysCallKind::Exit, vec![p("code", Ty::Int)], Ty::Void),
            _ => {
                self.errors.push(Diagnostic::error(
                    format!("unknown Sys intrinsic '{}'", name),
                    span,
                ));
                return self.error_call("Sys".to_string(), name.to_string(), span);
            }
        };

        let mut typed_args = Vec::new();
        if args.len() != expected_params.len() {
            self.errors.push(Diagnostic::error(
                format!(
                    "Sys.{} expects {} argument(s), got {}",
                    name,
                    expected_params.len(),
                    args.len()
                ),
                span,
            ));
        }
        for (a, (_, pty)) in args.iter().zip(expected_params.iter()) {
            let ta = self.check_expr(a, Some(pty), true);
            if (*pty == Ty::String || matches!(pty, Ty::Vec(_)))
                && matches!(&ta.ty, Ty::Ref { inner, .. } if **inner == *pty)
            {
                typed_args.push(ta);
            } else {
                typed_args.push(self.coerce_to(ta, pty, a.span));
            }
        }
        TypedExpr {
            kind: TypedExprKind::SysCall {
                kind,
                args: typed_args,
            },
            ty: ret_ty,
            span,
        }
    }

    pub(crate) fn try_check_int_method(
        &mut self,
        recv_typed: TypedExpr,
        field: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<TypedExpr, TypedExpr> {
        let int_ty = match recv_typed.ty.deref_ty() {
            Ty::Long => Ty::Long,
            _ => Ty::Int,
        };
        let opt_int = Ty::Nullable(Box::new(int_ty.clone()));
        let (method, params, ret_ty): (IntMethodKind, Vec<(String, Ty)>, Ty) = match field {
            "abs" => (IntMethodKind::Abs, vec![], int_ty.clone()),
            "signum" => (IntMethodKind::Signum, vec![], int_ty.clone()),
            "isEven" => (IntMethodKind::IsEven, vec![], Ty::Bool),
            "isOdd" => (IntMethodKind::IsOdd, vec![], Ty::Bool),
            "isPowerOfTwo" => (IntMethodKind::IsPowerOfTwo, vec![], Ty::Bool),
            "nextPowerOfTwo" => (IntMethodKind::NextPowerOfTwo, vec![], int_ty.clone()),
            "countOnes" => (IntMethodKind::CountOnes, vec![], Ty::Int),
            "absDiff" => (IntMethodKind::AbsDiff, vec![("other".into(), int_ty.clone())], int_ty.clone()),
            "divCeil" => (IntMethodKind::DivCeil, vec![("other".into(), int_ty.clone())], int_ty.clone()),
            "checkedAdd" => (
                IntMethodKind::CheckedAdd,
                vec![("other".into(), int_ty.clone())],
                opt_int,
            ),
            "checkedSub" => (
                IntMethodKind::CheckedSub,
                vec![("other".into(), int_ty.clone())],
                opt_int,
            ),
            "checkedDiv" => (
                IntMethodKind::CheckedDiv,
                vec![("other".into(), int_ty.clone())],
                opt_int,
            ),
            "saturatingAdd" => (
                IntMethodKind::SaturatingAdd,
                vec![("other".into(), int_ty.clone())],
                int_ty.clone(),
            ),
            "saturatingSub" => (
                IntMethodKind::SaturatingSub,
                vec![("other".into(), int_ty.clone())],
                int_ty,
            ),
            _ => return Err(recv_typed),
        };
        let typed_args = self.check_call_args(args, &params, span);
        Ok(TypedExpr {
            kind: TypedExprKind::IntMethod {
                method,
                receiver: Box::new(recv_typed),
                args: typed_args,
            },
            ty: ret_ty,
            span,
        })
    }

    pub(crate) fn try_check_float_method(
        &mut self,
        recv_typed: TypedExpr,
        field: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<TypedExpr, TypedExpr> {
        let (method, params, ret_ty): (FloatMethodKind, Vec<(String, Ty)>, Ty) = match field {
            "abs" => (FloatMethodKind::Abs, vec![], Ty::Float),
            "floor" => (FloatMethodKind::Floor, vec![], Ty::Float),
            "ceil" => (FloatMethodKind::Ceil, vec![], Ty::Float),
            "round" => (FloatMethodKind::Round, vec![], Ty::Float),
            "sqrt" => (FloatMethodKind::Sqrt, vec![], Ty::Float),
            "pow" => (FloatMethodKind::Pow, vec![("exp".into(), Ty::Float)], Ty::Float),
            "sin" => (FloatMethodKind::Sin, vec![], Ty::Float),
            "cos" => (FloatMethodKind::Cos, vec![], Ty::Float),
            "tan" => (FloatMethodKind::Tan, vec![], Ty::Float),
            "atan2" => (
                FloatMethodKind::Atan2,
                vec![("x".into(), Ty::Float)],
                Ty::Float,
            ),
            "log" => (FloatMethodKind::Log, vec![], Ty::Float),
            "log10" => (FloatMethodKind::Log10, vec![], Ty::Float),
            "exp" => (FloatMethodKind::Exp, vec![], Ty::Float),
            "isNaN" => (FloatMethodKind::IsNaN, vec![], Ty::Bool),
            "isInfinite" => (FloatMethodKind::IsInfinite, vec![], Ty::Bool),
            _ => return Err(recv_typed),
        };
        let typed_args = self.check_call_args(args, &params, span);
        Ok(TypedExpr {
            kind: TypedExprKind::FloatMethod {
                method,
                receiver: Box::new(recv_typed),
                args: typed_args,
            },
            ty: ret_ty,
            span,
        })
    }

    pub(crate) fn try_check_string_method(
        &mut self,
        object: &Expr,
        recv_typed: TypedExpr,
        field: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<TypedExpr, TypedExpr> {
        let ref_str = Ty::Ref {
            mutable: false,
            inner: Box::new(Ty::String),
        };
        let opt_int = Ty::Nullable(Box::new(Ty::Int));
        let (method, params, ret_ty): (StringMethodKind, Vec<(String, Ty)>, Ty) = match field {
            "len" => (StringMethodKind::Len, vec![], Ty::Int),
            "isEmpty" => (StringMethodKind::IsEmpty, vec![], Ty::Bool),
            "capacity" => (StringMethodKind::Capacity, vec![], Ty::Int),
            "repeat" => (StringMethodKind::Repeat, vec![("times".into(), Ty::Int)], Ty::String),
            "startsWith" => (
                StringMethodKind::StartsWith,
                vec![("prefix".into(), ref_str)],
                Ty::Bool,
            ),
            "endsWith" => (
                StringMethodKind::EndsWith,
                vec![("suffix".into(), ref_str)],
                Ty::Bool,
            ),
            "contains" => (
                StringMethodKind::Contains,
                vec![("needle".into(), ref_str)],
                Ty::Bool,
            ),
            "trim" => (StringMethodKind::Trim, vec![], Ty::String),
            "toUpper" => (StringMethodKind::ToUpper, vec![], Ty::String),
            "toLower" => (StringMethodKind::ToLower, vec![], Ty::String),
            "replace" => (
                StringMethodKind::Replace,
                vec![("from".into(), ref_str.clone()), ("to".into(), ref_str)],
                Ty::String,
            ),
            "indexOf" => (
                StringMethodKind::IndexOf,
                vec![("needle".into(), ref_str)],
                opt_int,
            ),
            "lastIndexOf" => (
                StringMethodKind::LastIndexOf,
                vec![("needle".into(), ref_str)],
                opt_int,
            ),
            "slice" => (
                StringMethodKind::Slice,
                vec![("start".into(), Ty::Int), ("end".into(), Ty::Int)],
                Ty::String,
            ),
            "byteAt" => (StringMethodKind::ByteAt, vec![("index".into(), Ty::Int)], opt_int),
            "toBytes" => (StringMethodKind::ToBytes, vec![], Ty::Vec(Box::new(Ty::Byte))),
            "split" => (
                StringMethodKind::Split,
                vec![("delim".into(), ref_str)],
                Ty::Vec(Box::new(Ty::String)),
            ),
            "push" => (StringMethodKind::Push, vec![("text".into(), ref_str)], Ty::Void),
            "pushInt" => (StringMethodKind::PushInt, vec![("value".into(), Ty::Long)], Ty::Void),
            "pushByte" => (StringMethodKind::PushByte, vec![("byte".into(), Ty::Int)], Ty::Void),
            "pushLine" => (
                StringMethodKind::PushLine,
                vec![("text".into(), ref_str)],
                Ty::Void,
            ),
            "clear" => (StringMethodKind::Clear, vec![], Ty::Void),
            "reserve" => (
                StringMethodKind::Reserve,
                vec![("additional".into(), Ty::Int)],
                Ty::Void,
            ),
            _ => return Err(recv_typed),
        };
        if method.is_mut() {
            self.check_target_mutable(object, span);
        }
        let typed_args = self.check_call_args(args, &params, span);
        Ok(TypedExpr {
            kind: TypedExprKind::StringMethod {
                method,
                receiver: Box::new(recv_typed),
                args: typed_args,
            },
            ty: ret_ty,
            span,
        })
    }

    pub(crate) fn try_check_vec_method(
        &mut self,
        object: &Expr,
        recv_typed: TypedExpr,
        inner_ty: Ty,
        field: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<TypedExpr, TypedExpr> {
        let opt_inner = Ty::Nullable(Box::new(inner_ty.clone()));
        if field == "map" {
            if args.len() != 1 {
                self.errors
                    .push(Diagnostic::error("Vec.map expects 1 function argument", span));
                return Ok(self.error_call("Vec".into(), "map".into(), span));
            }
            let hint = Ty::Fn {
                params: vec![inner_ty.clone()],
                ret: Box::new(Ty::Error),
            };
            let fn_t = self.check_expr(&args[0], Some(&hint), true);
            let out_elem = match &fn_t.ty {
                Ty::Fn { params, ret } => {
                    if params.len() != 1 || params[0] != inner_ty {
                        self.errors.push(Diagnostic::error(
                            format!(
                                "Vec<{}>.map expects Fn<({}) -> U>, found '{}'",
                                inner_ty, inner_ty, fn_t.ty
                            ),
                            args[0].span,
                        ));
                    }
                    (**ret).clone()
                }
                Ty::Error => Ty::Error,
                other => {
                    self.errors.push(Diagnostic::error(
                        format!("Vec.map expects a function, found '{}'", other),
                        args[0].span,
                    ));
                    Ty::Error
                }
            };
            return Ok(TypedExpr {
                kind: TypedExprKind::VecMethod {
                    method: VecMethodKind::Map,
                    inner_ty,
                    receiver: Box::new(recv_typed),
                    args: vec![fn_t],
                },
                ty: Ty::Vec(Box::new(out_elem)),
                span,
            });
        }

        let pred_ty = Ty::Fn {
            params: vec![inner_ty.clone()],
            ret: Box::new(Ty::Bool),
        };
        let consumer_ty = Ty::Fn {
            params: vec![inner_ty.clone()],
            ret: Box::new(Ty::Void),
        };
        let (method, params, ret_ty): (VecMethodKind, Vec<(String, Ty)>, Ty) = match field {
            "push" => (
                VecMethodKind::Push,
                vec![("value".into(), inner_ty.clone())],
                Ty::Void,
            ),
            "pop" => (VecMethodKind::Pop, vec![], opt_inner),
            "get" => (VecMethodKind::Get, vec![("index".into(), Ty::Int)], opt_inner),
            "set" => (
                VecMethodKind::Set,
                vec![("index".into(), Ty::Int), ("value".into(), inner_ty.clone())],
                Ty::Bool,
            ),
            "first" => (VecMethodKind::First, vec![], opt_inner),
            "last" => (VecMethodKind::Last, vec![], opt_inner),
            "remove" => (
                VecMethodKind::Remove,
                vec![("index".into(), Ty::Int)],
                opt_inner,
            ),
            "insert" => (
                VecMethodKind::Insert,
                vec![("index".into(), Ty::Int), ("value".into(), inner_ty.clone())],
                Ty::Void,
            ),
            "slice" => (
                VecMethodKind::Slice,
                vec![("start".into(), Ty::Int), ("end".into(), Ty::Int)],
                Ty::Vec(Box::new(inner_ty.clone())),
            ),
            "contains" => (
                VecMethodKind::Contains,
                vec![("value".into(), inner_ty.clone())],
                Ty::Bool,
            ),
            "forEach" => (
                VecMethodKind::ForEach,
                vec![("f".into(), consumer_ty)],
                Ty::Void,
            ),
            "filter" => (
                VecMethodKind::Filter,
                vec![("predicate".into(), pred_ty)],
                Ty::Vec(Box::new(inner_ty.clone())),
            ),
            "any" => (VecMethodKind::Any, vec![("predicate".into(), pred_ty)], Ty::Bool),
            "all" => (VecMethodKind::All, vec![("predicate".into(), pred_ty)], Ty::Bool),
            "len" => (VecMethodKind::Len, vec![], Ty::Int),
            "capacity" => (VecMethodKind::Capacity, vec![], Ty::Int),
            "isEmpty" => (VecMethodKind::IsEmpty, vec![], Ty::Bool),
            "clear" => (VecMethodKind::Clear, vec![], Ty::Void),
            "reserve" => (
                VecMethodKind::Reserve,
                vec![("additional".into(), Ty::Int)],
                Ty::Void,
            ),
            "swap" => (
                VecMethodKind::Swap,
                vec![("i".into(), Ty::Int), ("j".into(), Ty::Int)],
                Ty::Void,
            ),
            "reverse" => (VecMethodKind::Reverse, vec![], Ty::Void),
            _ => return Err(recv_typed),
        };
        if method.is_mut() {
            self.check_target_mutable(object, span);
        }
        let typed_args = self.check_call_args(args, &params, span);
        Ok(TypedExpr {
            kind: TypedExprKind::VecMethod {
                method,
                inner_ty,
                receiver: Box::new(recv_typed),
                args: typed_args,
            },
            ty: ret_ty,
            span,
        })
    }

    pub(crate) fn try_check_map_method(
        &mut self,
        object: &Expr,
        recv_typed: TypedExpr,
        key_ty: Ty,
        val_ty: Ty,
        field: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<TypedExpr, TypedExpr> {
        let opt_val = Ty::Nullable(Box::new(val_ty.clone()));
        let (method, params, ret_ty): (MapMethodKind, Vec<(String, Ty)>, Ty) = match field {
            "put" => (
                MapMethodKind::Put,
                vec![("key".into(), key_ty.clone()), ("value".into(), val_ty.clone())],
                Ty::Bool,
            ),
            "get" => (MapMethodKind::Get, vec![("key".into(), key_ty.clone())], opt_val),
            "containsKey" => (
                MapMethodKind::ContainsKey,
                vec![("key".into(), key_ty.clone())],
                Ty::Bool,
            ),
            "remove" => (
                MapMethodKind::Remove,
                vec![("key".into(), key_ty.clone())],
                opt_val,
            ),
            "len" => (MapMethodKind::Len, vec![], Ty::Int),
            "isEmpty" => (MapMethodKind::IsEmpty, vec![], Ty::Bool),
            "clear" => (MapMethodKind::Clear, vec![], Ty::Void),
            "keys" => (
                MapMethodKind::Keys,
                vec![],
                Ty::Vec(Box::new(key_ty.clone())),
            ),
            "values" => (
                MapMethodKind::Values,
                vec![],
                Ty::Vec(Box::new(val_ty.clone())),
            ),
            _ => return Err(recv_typed),
        };
        if method.is_mut() {
            self.check_target_mutable(object, span);
        }
        let mut typed_args = Vec::new();
        if args.len() != params.len() {
            self.errors.push(Diagnostic::error(
                format!(
                    "expected {} argument(s), found {}",
                    params.len(),
                    args.len()
                ),
                span,
            ));
        }
        for (i, (a, (_, pty))) in args.iter().zip(params.iter()).enumerate() {
            let consume = !(i == 0 && !matches!(method, MapMethodKind::Put));
            let ta = self.check_expr(a, Some(pty), consume);
            if i == 0 && ta.ty.deref_ty() == pty {
                typed_args.push(ta);
            } else {
                typed_args.push(self.coerce_to(ta, pty, a.span));
            }
        }
        Ok(TypedExpr {
            kind: TypedExprKind::MapMethod {
                method,
                key_ty,
                val_ty,
                receiver: Box::new(recv_typed),
                args: typed_args,
            },
            ty: ret_ty,
            span,
        })
    }

    pub(crate) fn try_check_set_method(
        &mut self,
        object: &Expr,
        recv_typed: TypedExpr,
        inner_ty: Ty,
        field: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<TypedExpr, TypedExpr> {
        let (method, params, ret_ty): (SetMethodKind, Vec<(String, Ty)>, Ty) = match field {
            "insert" => (
                SetMethodKind::Insert,
                vec![("value".into(), inner_ty.clone())],
                Ty::Bool,
            ),
            "contains" => (
                SetMethodKind::Contains,
                vec![("value".into(), inner_ty.clone())],
                Ty::Bool,
            ),
            "remove" => (
                SetMethodKind::Remove,
                vec![("value".into(), inner_ty.clone())],
                Ty::Bool,
            ),
            "len" => (SetMethodKind::Len, vec![], Ty::Int),
            "isEmpty" => (SetMethodKind::IsEmpty, vec![], Ty::Bool),
            "clear" => (SetMethodKind::Clear, vec![], Ty::Void),
            "toVec" => (
                SetMethodKind::ToVec,
                vec![],
                Ty::Vec(Box::new(inner_ty.clone())),
            ),
            _ => return Err(recv_typed),
        };
        if method.is_mut() {
            self.check_target_mutable(object, span);
        }
        let mut typed_args = Vec::new();
        if args.len() != params.len() {
            self.errors.push(Diagnostic::error(
                format!(
                    "expected {} argument(s), found {}",
                    params.len(),
                    args.len()
                ),
                span,
            ));
        }
        for (a, (_, pty)) in args.iter().zip(params.iter()) {
            let consume = matches!(method, SetMethodKind::Insert);
            let ta = self.check_expr(a, Some(pty), consume);
            if ta.ty.deref_ty() == pty {
                typed_args.push(ta);
            } else {
                typed_args.push(self.coerce_to(ta, pty, a.span));
            }
        }
        Ok(TypedExpr {
            kind: TypedExprKind::SetMethod {
                method,
                inner_ty,
                receiver: Box::new(recv_typed),
                args: typed_args,
            },
            ty: ret_ty,
            span,
        })
    }
}
