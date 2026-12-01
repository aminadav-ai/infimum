// Copyright (c) 2026 Yehuda Aminadav
// SPDX-License-Identifier: AGPL-3.0-only OR LicenseRef-Infimum-Commercial

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    BinOp, ConstDef, ConstValue, EnumDef, EnumVariant, Expr, FnDef, LayoutDef, LayoutField, Param,
    Stmt, TargetRef, Type, UnaryOp,
};
use crate::diag::{InfimumDiagnostic, Span};

use super::raw_ast::{
    LayoutFieldMeta, RawExpr, RawFnDef, RawItem, RawLayoutLoad, RawMatchArm, RawMatchPattern,
    RawModCall, RawSliceIndex, RawSliceRange, RawSliceStore, RawStmt, RawStructLit, RawType,
    RawUnit, RawVecOp, StructDef, UnitId,
};
use crate::lexer::tokenize;
use super::scope::{SymRef, UnitTables, unit_canonical_name};
use super::syntax::Parser;

#[derive(Clone)]
pub(super) struct SliceElemMeta {
    pub(super) elem_ty: Type,
    pub(super) struct_canon: Option<String>,
    pub(super) stride: i64,
    pub(super) is_fixed: bool,
    pub(super) is_dec64: bool,
    pub(super) is_byte: bool,
    pub(super) is_str: bool,
}

impl SliceElemMeta {
    pub(super) fn utf8_str() -> Self {
        Self {
            elem_ty: Type::U8,
            struct_canon: None,
            stride: 1,
            is_fixed: false,
            is_dec64: false,
            is_byte: true,
            is_str: true,
        }
    }

    pub(super) fn u8_bytes() -> Self {
        Self {
            elem_ty: Type::U8,
            struct_canon: None,
            stride: 1,
            is_fixed: false,
            is_dec64: false,
            is_byte: true,
            is_str: false,
        }
    }

    pub(super) fn binding_ty(&self) -> Type {
        if self.is_str {
            Type::Str
        } else {
            Type::Slice(Box::new(self.elem_ty.clone()))
        }
    }
}

#[derive(Clone)]
pub(super) struct TaggedVarMeta {
    pub(super) is_result: bool,
    pub(super) inner_ty: Type,
    pub(super) inner_struct: Option<String>,
    pub(super) inner_slice: Option<SliceElemMeta>,
}

pub(super) struct ModuleResolver {
    pub(super) tables: Vec<UnitTables>,
    pub(super) unit_labels: Vec<String>,
    pub(super) unit_is_builtin: Vec<bool>,
    pub(super) cur_uid: UnitId,
    pub(super) has_std_gfx: bool,
    pub(super) std_text_uid: Option<UnitId>,
    pub(super) consts: BTreeMap<String, ConstDef>,
    pub(super) enums: BTreeMap<String, EnumDef>,
    pub(super) structs: BTreeMap<String, StructDef>,
    pub(super) layouts: BTreeMap<String, LayoutDef>,
    pub(super) layout_field_meta: BTreeMap<(String, String), LayoutFieldMeta>,
    pub(super) layout_spans: Vec<(i64, i64, String, Span)>,
    pub(super) auto_layout_cursor: i64,
    pub(super) next_scalar_region: u32,
    pub(super) next_array_region: u32,
    pub(super) match_counter: usize,
    pub(super) addr_counter: usize,
    pub(super) loop_counter: usize,
    pub(super) loop_stack: Vec<LoopCtrlCtx>,
    pub(super) struct_vars: Vec<BTreeMap<String, String>>,
    pub(super) fn_ret_struct: BTreeMap<String, String>,
    pub(super) slice_vars: Vec<BTreeMap<String, SliceElemMeta>>,
    pub(super) fn_ret_slice: BTreeMap<String, SliceElemMeta>,
    pub(super) tagged_vars: Vec<BTreeMap<String, TaggedVarMeta>>,
    pub(super) fn_ret_tagged: BTreeMap<String, TaggedVarMeta>,
    pub(super) cur_fn_ret_type: Option<Type>,
    pub(super) expected_tagged_stack: Vec<Option<TaggedVarMeta>>,
    pub(super) forma_subst: BTreeMap<String, Expr>,
}

#[derive(Clone)]
pub(super) struct LoopCtrlCtx {
    pub(super) brk_var: Option<String>,
    pub(super) cont_var: Option<String>,
}

pub(super) fn expr_has_loop_ctrl(e: &RawExpr) -> (bool, bool) {
    match e {
        RawExpr::If {
            then_branch,
            else_branch,
            ..
        } => {
            let (b1, c1) = expr_has_loop_ctrl(then_branch);
            let (b2, c2) = expr_has_loop_ctrl(else_branch);
            (b1 || b2, c1 || c2)
        }
        RawExpr::Block { stmts, tail } => {
            let (b1, c1) = stmts_have_loop_ctrl(stmts);
            let (b2, c2) = expr_has_loop_ctrl(tail);
            (b1 || b2, c1 || c2)
        }
        RawExpr::Match { arms, .. } => {
            let mut b = false;
            let mut c = false;
            for arm in arms {
                let (ab, ac) = expr_has_loop_ctrl(&arm.body);
                b |= ab;
                c |= ac;
            }
            (b, c)
        }
        _ => (false, false),
    }
}

pub(super) fn stmt_has_loop_ctrl(s: &RawStmt) -> (bool, bool) {
    match s {
        RawStmt::Break(_) => (true, false),
        RawStmt::Continue(_) => (false, true),
        RawStmt::Expr(e) => expr_has_loop_ctrl(e),
        // Nested loops handle their own break/continue
        RawStmt::While { .. }
        | RawStmt::For { .. }
        | RawStmt::Let { .. }
        | RawStmt::LetTuple { .. }
        | RawStmt::Assign { .. }
        | RawStmt::LayoutStore { .. }
        | RawStmt::SliceStore(_) => (false, false),
    }
}

pub(super) fn stmts_have_loop_ctrl(stmts: &[RawStmt]) -> (bool, bool) {
    let mut b = false;
    let mut c = false;
    for s in stmts {
        let (sb, sc) = stmt_has_loop_ctrl(s);
        b |= sb;
        c |= sc;
    }
    (b, c)
}

impl ModuleResolver {
    pub(super) fn new(
        tables: Vec<UnitTables>,
        unit_labels: Vec<String>,
        unit_is_builtin: Vec<bool>,
        entry_uid: UnitId,
        has_std_gfx: bool,
        std_text_uid: Option<UnitId>,
    ) -> Self {
        Self {
            tables,
            unit_labels,
            unit_is_builtin,
            cur_uid: entry_uid,
            has_std_gfx,
            std_text_uid,
            consts: BTreeMap::new(),
            enums: BTreeMap::new(),
            structs: BTreeMap::new(),
            layouts: BTreeMap::new(),
            layout_field_meta: BTreeMap::new(),
            layout_spans: Vec::new(),
            auto_layout_cursor: if has_std_gfx { 705_536 } else { 65_536 },
            next_scalar_region: 2,
            next_array_region: 3,
            match_counter: 0,
            addr_counter: 0,
            loop_counter: 0,
            loop_stack: Vec::new(),
            struct_vars: Vec::new(),
            fn_ret_struct: BTreeMap::new(),
            slice_vars: Vec::new(),
            fn_ret_slice: BTreeMap::new(),
            tagged_vars: Vec::new(),
            fn_ret_tagged: BTreeMap::new(),
            cur_fn_ret_type: None,
            expected_tagged_stack: Vec::new(),
            forma_subst: BTreeMap::new(),
        }
    }

    fn alloc_scalar_region(&mut self) -> u32 {
        let r = self.next_scalar_region;
        self.next_scalar_region = self.next_scalar_region.saturating_add(2);
        r
    }

    fn alloc_array_region(&mut self) -> u32 {
        let r = self.next_array_region;
        self.next_array_region = self.next_array_region.saturating_add(2);
        r
    }

    fn lookup_namespace(&self, alias: &str) -> Option<UnitId> {
        self.tables[self.cur_uid]
            .scope
            .namespaces
            .get(alias)
            .map(|n| n.target_uid)
    }

    fn private_err(&self, target_uid: UnitId, name: &str, span: Span) -> InfimumDiagnostic {
        let lbl = &self.unit_labels[target_uid];
        InfimumDiagnostic::new(
            "E068_PRIVATE_ITEM",
            "resolve",
            format!("Symbol '{name}' in '{lbl}' is private; mark it 'pub' to export"),
            span,
            format!("Add 'pub' to '{name}' in '{lbl}'"),
        )
    }

    fn lookup_const_sym(&self, module: Option<&str>, name: &str, span: Span) -> Result<Option<&SymRef>, InfimumDiagnostic> {
        if let Some(m) = module {
            let Some(tid) = self.lookup_namespace(m) else {
                return Ok(None);
            };
            if let Some(sym) = self.tables[tid].exports.consts.get(name) {
                return Ok(Some(sym));
            }
            if self.tables[tid].scope.consts.contains_key(name) {
                return Err(self.private_err(tid, name, span));
            }
            Ok(None)
        } else {
            Ok(self.tables[self.cur_uid].scope.consts.get(name))
        }
    }

    fn lookup_enum_sym(&self, module: Option<&str>, name: &str, span: Span) -> Result<Option<&SymRef>, InfimumDiagnostic> {
        if let Some(m) = module {
            let Some(tid) = self.lookup_namespace(m) else {
                return Ok(None);
            };
            if let Some(sym) = self.tables[tid].exports.enums.get(name) {
                return Ok(Some(sym));
            }
            if self.tables[tid].scope.enums.contains_key(name) {
                return Err(self.private_err(tid, name, span));
            }
            Ok(None)
        } else {
            Ok(self.tables[self.cur_uid].scope.enums.get(name))
        }
    }

    fn lookup_struct_sym(&self, module: Option<&str>, name: &str, span: Span) -> Result<Option<&SymRef>, InfimumDiagnostic> {
        if let Some(m) = module {
            let Some(tid) = self.lookup_namespace(m) else {
                return Ok(None);
            };
            if let Some(sym) = self.tables[tid].exports.structs.get(name) {
                return Ok(Some(sym));
            }
            if self.tables[tid].scope.structs.contains_key(name) {
                return Err(self.private_err(tid, name, span));
            }
            Ok(None)
        } else {
            Ok(self.tables[self.cur_uid].scope.structs.get(name))
        }
    }

    fn lookup_layout_sym(&self, module: Option<&str>, name: &str, span: Span) -> Result<Option<&SymRef>, InfimumDiagnostic> {
        if let Some(m) = module {
            let Some(tid) = self.lookup_namespace(m) else {
                return Ok(None);
            };
            if let Some(sym) = self.tables[tid].exports.layouts.get(name) {
                return Ok(Some(sym));
            }
            if self.tables[tid].scope.layouts.contains_key(name) {
                return Err(self.private_err(tid, name, span));
            }
            Ok(None)
        } else {
            Ok(self.tables[self.cur_uid].scope.layouts.get(name))
        }
    }

    pub(super) fn lookup_fn_sym(&self, module: Option<&str>, name: &str, span: Span) -> Result<Option<&SymRef>, InfimumDiagnostic> {
        if let Some(m) = module {
            let Some(tid) = self.lookup_namespace(m) else {
                return Ok(None);
            };
            if let Some(sym) = self.tables[tid].exports.fns.get(name) {
                return Ok(Some(sym));
            }
            if self.tables[tid].scope.fns.contains_key(name) {
                return Err(self.private_err(tid, name, span));
            }
            Ok(None)
        } else {
            Ok(self.tables[self.cur_uid].scope.fns.get(name))
        }
    }

    pub(super) fn lookup_forma_sym(&self, module: Option<&str>, name: &str, span: Span) -> Result<Option<&SymRef>, InfimumDiagnostic> {
        if let Some(m) = module {
            let Some(tid) = self.lookup_namespace(m) else {
                return Ok(None);
            };
            if let Some(sym) = self.tables[tid].exports.formas.get(name) {
                return Ok(Some(sym));
            }
            if self.tables[tid].scope.formas.contains_key(name) {
                return Err(self.private_err(tid, name, span));
            }
            Ok(None)
        } else {
            Ok(self.tables[self.cur_uid].scope.formas.get(name))
        }
    }

    fn resolve_layout_canon(
        &self,
        module: Option<&str>,
        layout: &str,
        span: Span,
    ) -> Result<String, InfimumDiagnostic> {
        if let Some(sym) = self.lookup_layout_sym(module, layout, span)? {
            return Ok(sym.canonical_name.clone());
        }
        let disp = match module {
            Some(m) => format!("{m}::{layout}"),
            None => layout.to_string(),
        };
        Err(InfimumDiagnostic::new(
            "E061_UNKNOWN_LAYOUT_FIELD",
            "resolve",
            format!("Unknown layout '{disp}'"),
            span,
            format!("Declare 'layout {layout}' (or import it with 'use') before accessing it"),
        ))
    }

    pub(super) fn resolve_struct_canon(
        &self,
        module: Option<&str>,
        name: &str,
        span: Span,
    ) -> Result<String, InfimumDiagnostic> {
        if let Some(sym) = self.lookup_struct_sym(module, name, span)? {
            return Ok(sym.canonical_name.clone());
        }
        let disp = match module {
            Some(m) => format!("{m}::{name}"),
            None => name.to_string(),
        };
        Err(InfimumDiagnostic::new(
            "E014_UNKNOWN_TYPE",
            "resolve",
            format!("Unknown struct type '{disp}'"),
            span,
            format!("Declare 'pub struct {name} {{ ... }}' or import it with 'use'"),
        ))
    }

    fn struct_tuple_type(&self, sdef: &StructDef) -> Type {
        let elems = sdef
            .field_names
            .iter()
            .map(|fname| {
                if sdef.field_fixed.contains(fname) {
                    Type::Fixed
                } else if sdef.field_dec64.contains(fname) {
                    Type::Dec64
                } else {
                    Type::I64
                }
            })
            .collect();
        Type::Tuple(elems)
    }

    pub(super) fn resolve_slice_elem(&self, elem: &RawType) -> Result<SliceElemMeta, InfimumDiagnostic> {
        match elem {
            RawType::Builtin(Type::I64) => Ok(SliceElemMeta {
                elem_ty: Type::I64,
                struct_canon: None,
                stride: 1,
                is_fixed: false,
                is_dec64: false,
                is_byte: false,
                is_str: false,
            }),
            RawType::Builtin(Type::U8) => Ok(SliceElemMeta::u8_bytes()),
            RawType::Builtin(Type::Fixed) => Ok(SliceElemMeta {
                elem_ty: Type::Fixed,
                struct_canon: None,
                stride: 1,
                is_fixed: true,
                is_dec64: false,
                is_byte: false,
                is_str: false,
            }),
            RawType::Builtin(Type::Dec64) => Ok(SliceElemMeta {
                elem_ty: Type::Dec64,
                struct_canon: None,
                stride: 2,
                is_fixed: false,
                is_dec64: true,
                is_byte: false,
                is_str: false,
            }),
            RawType::Named { module, name, span } => {
                let scanon = self.resolve_struct_canon(module.as_deref(), name, *span)?;
                let sdef = self.structs.get(&scanon).ok_or_else(|| {
                    InfimumDiagnostic::new(
                        "E061_UNKNOWN_STRUCT",
                        "parse",
                        format!("Unknown struct '{name}' in slice type"),
                        *span,
                        "Declare the struct before using it in '[StructName]'",
                    )
                })?;
                Ok(SliceElemMeta {
                    elem_ty: self.struct_tuple_type(sdef),
                    struct_canon: Some(scanon),
                    stride: sdef.size,
                    is_fixed: false,
                    is_dec64: false,
                    is_byte: false,
                    is_str: false,
                })
            }
            RawType::Secret(_) => Err(InfimumDiagnostic::new(
                "E062_SECRET_IN_SLICE",
                "parse",
                "Secret<T> cannot be stored inside a linear-memory slice '[T]'",
                Span::zero(),
                "Slices support 'i64', 'word', 'fixed', and value 'struct' types",
            )),
            _ => Err(InfimumDiagnostic::new(
                "E014_UNKNOWN_TYPE",
                "parse",
                "Unsupported slice element type",
                Span::zero(),
                "Slice elements must be 'i64', 'word', 'fixed', or a value 'struct' (e.g. '[i64]', '[fixed]', '[Drone]')",
            )),
        }
    }

    fn resolve_raw_type(&self, rt: &RawType) -> Result<Type, InfimumDiagnostic> {
        match rt {
            RawType::Builtin(t) => Ok(t.clone()),
            RawType::Secret(inner) => Ok(Type::Secret(Box::new(self.resolve_raw_type(inner)?))),
            RawType::Slice(inner) => {
                let meta = self.resolve_slice_elem(inner)?;
                Ok(Type::Slice(Box::new(meta.elem_ty)))
            }
            RawType::Option(inner) => Ok(Type::Option(Box::new(self.resolve_raw_type(inner)?))),
            RawType::Result(inner) => Ok(Type::Result(Box::new(self.resolve_raw_type(inner)?))),
            RawType::Tuple(elems) => {
                let mut out = Vec::with_capacity(elems.len());
                for e in elems {
                    out.push(self.resolve_raw_type(e)?);
                }
                Ok(Type::Tuple(out))
            }
            RawType::Named { module, name, span } => {
                if let Some(sym) = self.lookup_struct_sym(module.as_deref(), name, *span)? {
                    if let Some(sdef) = self.structs.get(&sym.canonical_name) {
                        return Ok(self.struct_tuple_type(sdef));
                    }
                }
                let disp = match module {
                    Some(m) => format!("{m}::{name}"),
                    None => name.clone(),
                };
                Err(InfimumDiagnostic::new(
                    "E014_UNKNOWN_TYPE",
                    "parse",
                    format!("Unknown type '{disp}'"),
                    *span,
                    "Use a built-in type (i64, fixed, bool, str, unit, Secret<T>, (T1, T2), [T]) or a visible 'struct' name",
                ))
            }
        }
    }

    pub(super) fn resolve_tagged_meta(
        &self,
        rt: &RawType,
    ) -> Result<Option<TaggedVarMeta>, InfimumDiagnostic> {
        let (is_result, inner_raw) = match rt {
            RawType::Option(inner) => (false, inner.as_ref()),
            RawType::Result(inner) => (true, inner.as_ref()),
            _ => return Ok(None),
        };
        let inner_ty = self.resolve_raw_type(inner_raw)?;
        let inner_struct = if let RawType::Named { module, name, span } = inner_raw {
            Some(self.resolve_struct_canon(module.as_deref(), name, *span)?)
        } else {
            None
        };
        let inner_slice = if let RawType::Slice(elem) = inner_raw {
            Some(self.resolve_slice_elem(elem)?)
        } else if matches!(inner_raw, RawType::Builtin(Type::Str)) {
            Some(SliceElemMeta::utf8_str())
        } else {
            None
        };
        Ok(Some(TaggedVarMeta {
            is_result,
            inner_ty,
            inner_struct,
            inner_slice,
        }))
    }

    fn lookup_tagged_var(&self, name: &str) -> Option<TaggedVarMeta> {
        for scope in self.tagged_vars.iter().rev() {
            if let Some(m) = scope.get(name) {
                return Some(m.clone());
            }
        }
        None
    }

    fn current_expected_tagged(&self) -> Option<TaggedVarMeta> {
        self.expected_tagged_stack.last().and_then(|o| o.clone())
    }

    fn infer_raw_expr_tagged(&self, expr: &RawExpr) -> Option<TaggedVarMeta> {
        match expr {
            RawExpr::Var(v) => self.lookup_tagged_var(v),
            RawExpr::OptionSome(inner) => Some(TaggedVarMeta {
                is_result: false,
                inner_ty: self.infer_raw_expr_basic_ty(inner),
                inner_struct: self.infer_raw_expr_struct(inner),
                inner_slice: self.infer_raw_expr_slice(inner),
            }),
            RawExpr::ResultOk(inner) => Some(TaggedVarMeta {
                is_result: true,
                inner_ty: self.infer_raw_expr_basic_ty(inner),
                inner_struct: self.infer_raw_expr_struct(inner),
                inner_slice: self.infer_raw_expr_slice(inner),
            }),
            RawExpr::OptionNone(_) => self.current_expected_tagged().filter(|m| !m.is_result),
            RawExpr::ResultErr(_, _) => self.current_expected_tagged().filter(|m| m.is_result),
            RawExpr::Call {
                target: TargetRef::Named(fname),
                ..
            } => {
                let canon = self
                    .lookup_fn_sym(None, fname, Span::zero())
                    .ok()
                    .flatten()
                    .map(|s| s.canonical_name.as_str())
                    .unwrap_or(fname.as_str());
                self.fn_ret_tagged.get(canon).cloned()
            }
            RawExpr::ModCall(mc) => {
                let sym = self
                    .lookup_fn_sym(Some(&mc.module), &mc.func, mc.span)
                    .ok()
                    .flatten()?;
                self.fn_ret_tagged.get(&sym.canonical_name).cloned()
            }
            RawExpr::If {
                then_branch,
                else_branch,
                ..
            } => self
                .infer_raw_expr_tagged(then_branch)
                .or_else(|| self.infer_raw_expr_tagged(else_branch)),
            RawExpr::Block { tail, .. } => self.infer_raw_expr_tagged(tail),
            _ => None,
        }
    }

    fn infer_raw_expr_basic_ty(&self, expr: &RawExpr) -> Type {
        if let Some(sm) = self.infer_raw_expr_slice(expr) {
            return sm.binding_ty();
        }
        if let Some(sc) = self.infer_raw_expr_struct(expr) {
            if let Some(sdef) = self.structs.get(&sc) {
                return self.struct_tuple_type(sdef);
            }
        }
        match expr {
            RawExpr::FixedLit(_) => Type::Fixed,
            RawExpr::DecLit(_) => Type::Dec64,
            RawExpr::BoolLit(_) => Type::Bool,
            RawExpr::StrLit(_) => Type::Str,
            RawExpr::UnitLit => Type::Unit,
            RawExpr::TupleLit(es) => {
                Type::Tuple(es.iter().map(|e| self.infer_raw_expr_basic_ty(e)).collect())
            }
            RawExpr::Unary { op, expr: inner } => match op {
                UnaryOp::Not => Type::Bool,
                UnaryOp::Neg => self.infer_raw_expr_basic_ty(inner),
                UnaryOp::IntToFixed | UnaryOp::RawToFixed => Type::Fixed,
                UnaryOp::IntToDec64 | UnaryOp::RawToDec64 => Type::Dec64,
                UnaryOp::ToU8 => Type::U8,
                _ => Type::I64,
            },
            RawExpr::Binary { op, lhs, .. } => match op {
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::And
                | BinOp::Or => Type::Bool,
                BinOp::FixedMul | BinOp::FixedDiv => Type::Fixed,
                BinOp::DecMul | BinOp::DecDiv => Type::Dec64,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                    self.infer_raw_expr_basic_ty(lhs)
                }
                _ => Type::I64,
            },
            _ => Type::I64,
        }
    }

    fn lookup_struct_var(&self, name: &str) -> Option<String> {
        for scope in self.struct_vars.iter().rev() {
            if let Some(sname) = scope.get(name) {
                return Some(sname.clone());
            }
        }
        None
    }

    fn allow_raw_mem(&self) -> bool {
        self.unit_is_builtin
            .get(self.cur_uid)
            .copied()
            .unwrap_or(false)
    }

    fn forbid_raw_mem(&self, op: &str, span: Span) -> Result<(), InfimumDiagnostic> {
        if self.allow_raw_mem() {
            Ok(())
        } else {
            Err(InfimumDiagnostic::new(
                "E076_RAW_MEM_FORBIDDEN",
                "resolve",
                format!("Raw memory intrinsic '{op}' is forbidden outside std/"),
                span,
                "Use typed 'layout' fields, 'vec<T>[N]', slices '[T]'/'[u8]', or 'std/buf' / 'std/mem' helpers instead of raw mem_load/mem_store/byte_load/byte_store",
            ))
        }
    }

    fn lookup_slice_var(&self, name: &str) -> Option<SliceElemMeta> {
        for scope in self.slice_vars.iter().rev() {
            if let Some(meta) = scope.get(name) {
                return Some(meta.clone());
            }
        }
        None
    }

    fn slice_meta_from_layout_field(&self, meta: &LayoutFieldMeta) -> Option<SliceElemMeta> {
        if let Some(ref sc) = meta.struct_type {
            let sdef = self.structs.get(sc)?;
            Some(SliceElemMeta {
                elem_ty: self.struct_tuple_type(sdef),
                struct_canon: Some(sc.clone()),
                stride: sdef.size,
                is_fixed: false,
                is_dec64: false,
                is_byte: false,
                is_str: false,
            })
        } else if meta.is_byte {
            Some(SliceElemMeta::u8_bytes())
        } else if meta.is_fixed {
            Some(SliceElemMeta {
                elem_ty: Type::Fixed,
                struct_canon: None,
                stride: 1,
                is_fixed: true,
                is_dec64: false,
                is_byte: false,
                is_str: false,
            })
        } else if meta.is_dec64 {
            Some(SliceElemMeta {
                elem_ty: Type::Dec64,
                struct_canon: None,
                stride: 2,
                is_fixed: false,
                is_dec64: true,
                is_byte: false,
                is_str: false,
            })
        } else {
            Some(SliceElemMeta {
                elem_ty: Type::I64,
                struct_canon: None,
                stride: 1,
                is_fixed: false,
                is_dec64: false,
                is_byte: false,
                is_str: false,
            })
        }
    }

    fn infer_raw_expr_slice(&self, expr: &RawExpr) -> Option<SliceElemMeta> {
        match expr {
            RawExpr::StrLit(_) => Some(SliceElemMeta::utf8_str()),
            RawExpr::Var(v) => self.lookup_slice_var(v),
            RawExpr::VecOp(vo)
                if vo.method == "as_slice" || vo.method == "as_bytes" || vo.method == "as_str" =>
            {
                let sym = self
                    .lookup_layout_sym(vo.module.as_deref(), &vo.layout, vo.span)
                    .ok()
                    .flatten()?;
                let meta = self
                    .layout_field_meta
                    .get(&(sym.canonical_name.clone(), vo.field.clone()))?;
                if meta.is_vec {
                    if vo.method == "as_str" && meta.is_byte {
                        Some(SliceElemMeta::utf8_str())
                    } else {
                        self.slice_meta_from_layout_field(meta)
                    }
                } else {
                    None
                }
            }
            RawExpr::SliceRange(sr) => {
                if let RawExpr::LayoutLoad(ll) = &sr.base {
                    if ll.index.is_none() && ll.subfield.is_none() {
                        if let Some(sym) = self
                            .lookup_layout_sym(ll.module.as_deref(), &ll.layout, ll.span)
                            .ok()
                            .flatten()
                        {
                            if let Some(meta) = self
                                .layout_field_meta
                                .get(&(sym.canonical_name.clone(), ll.field.clone()))
                            {
                                if meta.is_array || meta.is_vec {
                                    return self.slice_meta_from_layout_field(meta);
                                }
                            }
                        }
                    }
                }
                self.infer_raw_expr_slice(&sr.base).map(|mut m| {
                    m.is_str = false;
                    m
                })
            }
            RawExpr::Call {
                target: TargetRef::Named(fname),
                ..
            } => match fname.as_str() {
                "slice_i64" => Some(SliceElemMeta {
                    elem_ty: Type::I64,
                    struct_canon: None,
                    stride: 1,
                    is_fixed: false,
                    is_dec64: false,
                    is_byte: false,
                    is_str: false,
                }),
                "slice_u8" | "str_as_bytes" => Some(SliceElemMeta::u8_bytes()),
                "str_from_bytes" => Some(SliceElemMeta::utf8_str()),
                "slice_fixed" => Some(SliceElemMeta {
                    elem_ty: Type::Fixed,
                    struct_canon: None,
                    stride: 1,
                    is_fixed: true,
                    is_dec64: false,
                    is_byte: false,
                    is_str: false,
                }),
                "slice_dec64" => Some(SliceElemMeta {
                    elem_ty: Type::Dec64,
                    struct_canon: None,
                    stride: 2,
                    is_fixed: false,
                    is_dec64: true,
                    is_byte: false,
                    is_str: false,
                }),
                _ => {
                    let canon = self
                        .lookup_fn_sym(None, fname, Span::zero())
                        .ok()
                        .flatten()
                        .map(|s| s.canonical_name.as_str())
                        .unwrap_or(fname.as_str());
                    self.fn_ret_slice.get(canon).cloned()
                }
            },
            RawExpr::ModCall(mc) => {
                let sym = self
                    .lookup_fn_sym(Some(&mc.module), &mc.func, mc.span)
                    .ok()
                    .flatten()?;
                self.fn_ret_slice.get(&sym.canonical_name).cloned()
            }
            RawExpr::If {
                then_branch,
                else_branch,
                ..
            } => self
                .infer_raw_expr_slice(then_branch)
                .or_else(|| self.infer_raw_expr_slice(else_branch)),
            RawExpr::Block { tail, .. } => self.infer_raw_expr_slice(tail),
            RawExpr::Try(inner, _) => self
                .infer_raw_expr_tagged(inner)
                .and_then(|m| m.inner_slice),
            RawExpr::TaggedMethod { base, method, .. } if method == "unwrap_or" => self
                .infer_raw_expr_tagged(base)
                .and_then(|m| m.inner_slice),
            _ => None,
        }
    }

    fn emit_load_struct_at(&mut self, addr_expr: Expr, sdef: &StructDef, region: u32) -> Expr {
        let base_var = format!("__ifm_sa_{}", self.addr_counter);
        self.addr_counter += 1;
        let mut elems = Vec::with_capacity(sdef.field_names.len());
        for fname in &sdef.field_names {
            let foff = sdef.fields[fname];
            let finv = sdef.field_invs.get(fname).copied();
            let ffixed = sdef.field_fixed.contains(fname);
            let fdec64 = sdef.field_dec64.contains(fname);
            let faddr = if foff == 0 {
                Expr::Var(base_var.clone())
            } else {
                Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(Expr::Var(base_var.clone())),
                    rhs: Box::new(Expr::IntLit(foff)),
                }
            };
            if fdec64 {
                elems.push(Expr::MemLoad64 {
                    index: Box::new(faddr),
                    inv: finv,
                    region,
                });
            } else {
                elems.push(Expr::MemLoad {
                    index: Box::new(faddr),
                    inv: finv,
                    fixed_ty: ffixed,
                    region,
                });
            }
        }
        Expr::Block {
            stmts: vec![Stmt::Let {
                name: base_var,
                mutable: false,
                ty: Some(Type::I64),
                value: addr_expr,
            }],
            tail: Box::new(Expr::TupleLit(elems)),
        }
    }

    fn emit_store_struct_at(
        &mut self,
        addr_expr: Expr,
        val_expr: Expr,
        sdef: &StructDef,
        region: u32,
    ) -> Vec<Stmt> {
        let sv_tmp = format!("__ifm_sv_{}", self.addr_counter);
        self.addr_counter += 1;
        let base_var = format!("__ifm_sa_{}", self.addr_counter);
        self.addr_counter += 1;
        let mut stmts = Vec::with_capacity(2 + sdef.field_names.len());
        stmts.push(Stmt::Let {
            name: sv_tmp.clone(),
            mutable: false,
            ty: Some(self.struct_tuple_type(sdef)),
            value: val_expr,
        });
        stmts.push(Stmt::Let {
            name: base_var.clone(),
            mutable: false,
            ty: Some(Type::I64),
            value: addr_expr,
        });
        for (fidx, fname) in sdef.field_names.iter().enumerate() {
            let foff = sdef.fields[fname];
            let finv = sdef.field_invs.get(fname).copied();
            let ffixed = sdef.field_fixed.contains(fname);
            let fdec64 = sdef.field_dec64.contains(fname);
            let faddr = if foff == 0 {
                Expr::Var(base_var.clone())
            } else {
                Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(Expr::Var(base_var.clone())),
                    rhs: Box::new(Expr::IntLit(foff)),
                }
            };
            let val_field = Box::new(Expr::TupleField {
                expr: Box::new(Expr::Var(sv_tmp.clone())),
                index: fidx,
            });
            if fdec64 {
                stmts.push(Stmt::Expr(Expr::MemStore64 {
                    index: Box::new(faddr),
                    value: val_field,
                    inv: finv,
                    region,
                }));
            } else {
                stmts.push(Stmt::Expr(Expr::MemStore {
                    index: Box::new(faddr),
                    value: val_field,
                    inv: finv,
                    fixed_ty: ffixed,
                    region,
                }));
            }
        }
        stmts
    }

    fn infer_raw_expr_struct(&self, expr: &RawExpr) -> Option<String> {
        match expr {
            RawExpr::StructLit(sl) => self
                .lookup_struct_sym(sl.module.as_deref(), &sl.name, sl.span)
                .ok()
                .flatten()
                .map(|s| s.canonical_name.clone()),
            RawExpr::Var(v) => self.lookup_struct_var(v),
            RawExpr::SliceIndex(si) if si.subfield.is_none() => self
                .infer_raw_expr_slice(&si.base)
                .and_then(|m| m.struct_canon),
            RawExpr::VecOp(vo) if vo.method == "pop" => {
                let sym = self
                    .lookup_layout_sym(vo.module.as_deref(), &vo.layout, vo.span)
                    .ok()
                    .flatten()?;
                let meta = self
                    .layout_field_meta
                    .get(&(sym.canonical_name.clone(), vo.field.clone()))?;
                if meta.is_vec {
                    meta.struct_type.clone()
                } else {
                    None
                }
            }
            RawExpr::Call {
                target: TargetRef::Named(fname),
                ..
            } => {
                let canon = self
                    .lookup_fn_sym(None, fname, Span::zero())
                    .ok()
                    .flatten()
                    .map(|s| s.canonical_name.as_str())
                    .unwrap_or(fname.as_str());
                self.fn_ret_struct.get(canon).cloned()
            }
            RawExpr::ModCall(mc) => {
                let sym = self
                    .lookup_fn_sym(Some(&mc.module), &mc.func, mc.span)
                    .ok()
                    .flatten()?;
                self.fn_ret_struct.get(&sym.canonical_name).cloned()
            }
            RawExpr::LayoutLoad(ll) if ll.subfield.is_none() => {
                let lcanon = self
                    .lookup_layout_sym(ll.module.as_deref(), &ll.layout, ll.span)
                    .ok()
                    .flatten()?
                    .canonical_name
                    .clone();
                let meta = self.layout_field_meta.get(&(lcanon, ll.field.clone()))?;
                meta.struct_type.clone()
            }
            RawExpr::If {
                then_branch,
                else_branch,
                ..
            } => self
                .infer_raw_expr_struct(then_branch)
                .or_else(|| self.infer_raw_expr_struct(else_branch)),
            RawExpr::Block { tail, .. } => self.infer_raw_expr_struct(tail),
            RawExpr::Try(inner, _) => self
                .infer_raw_expr_tagged(inner)
                .and_then(|m| m.inner_struct),
            RawExpr::TaggedMethod { base, method, .. } if method == "unwrap_or" => self
                .infer_raw_expr_tagged(base)
                .and_then(|m| m.inner_struct),
            _ => None,
        }
    }

    fn eval_const(&self, expr: &RawExpr, span: Span) -> Result<ConstValue, InfimumDiagnostic> {
        match expr {
            RawExpr::IntLit(v) => Ok(ConstValue::Int(*v)),
            RawExpr::FixedLit(v) => Ok(ConstValue::Fixed(*v)),
            RawExpr::DecLit(v) => Ok(ConstValue::Dec64(*v)),
            RawExpr::BoolLit(b) => Ok(ConstValue::Bool(*b)),
            RawExpr::Var(name) => {
                if let Some(sub) = self.forma_subst.get(name) {
                    match sub {
                        Expr::IntLit(v) => return Ok(ConstValue::Int(*v)),
                        Expr::FixedLit(v) => return Ok(ConstValue::Fixed(*v)),
                        Expr::DecLit(v) => return Ok(ConstValue::Dec64(*v)),
                        Expr::BoolLit(b) => return Ok(ConstValue::Bool(*b)),
                        _ => {}
                    }
                }
                if let Some(sym) = self.lookup_const_sym(None, name, span)? {
                    if let Some(c) = self.consts.get(&sym.canonical_name) {
                        return Ok(c.value);
                    }
                }
                Err(InfimumDiagnostic::new(
                    "E064_CONST_EVAL",
                    "const-eval",
                    format!("Unknown constant '{name}' in constant expression"),
                    span,
                    "Declare the constant with 'const NAME: i64 = ...;' (or import a 'pub const' with 'use') before referencing it",
                ))
            }
            RawExpr::Path { segs, span: pspan } => self.resolve_path_const(segs, *pspan),
            RawExpr::Unary { op, expr: inner } => {
                let v = self.eval_const(inner, span)?;
                match (op, v) {
                    (UnaryOp::Neg, ConstValue::Int(n)) => n
                        .checked_neg()
                        .map(ConstValue::Int)
                        .ok_or_else(|| {
                            InfimumDiagnostic::new(
                                "E064_CONST_EVAL",
                                "const-eval",
                                format!("Integer overflow negating {n} in constant expression"),
                                span,
                                "Keep constant expressions within signed 64-bit integer bounds",
                            )
                        }),
                    (UnaryOp::Neg, ConstValue::Fixed(n)) => n
                        .checked_neg()
                        .map(ConstValue::Fixed)
                        .ok_or_else(|| const_overflow("-", span)),
                    (UnaryOp::Neg, ConstValue::Dec64(n)) => n
                        .checked_neg()
                        .map(ConstValue::Dec64)
                        .ok_or_else(|| const_overflow("-", span)),
                    (UnaryOp::Not, ConstValue::Bool(b)) => Ok(ConstValue::Bool(!b)),
                    _ => Err(InfimumDiagnostic::new(
                        "E064_CONST_EVAL",
                        "const-eval",
                        format!("Invalid unary operator '{}' in constant expression", op.as_str()),
                        span,
                        "Use '-' on i64 constants and '!' on bool constants",
                    )),
                }
            }
            RawExpr::Binary { op, lhs, rhs } => {
                let lv = self.eval_const(lhs, span)?;
                let rv = self.eval_const(rhs, span)?;
                match (op, lv, rv) {
                    (BinOp::Add, ConstValue::Int(a), ConstValue::Int(b)) => a
                        .checked_add(b)
                        .map(ConstValue::Int)
                        .ok_or_else(|| const_overflow("+", span)),
                    (BinOp::Sub, ConstValue::Int(a), ConstValue::Int(b)) => a
                        .checked_sub(b)
                        .map(ConstValue::Int)
                        .ok_or_else(|| const_overflow("-", span)),
                    (BinOp::Add, ConstValue::Fixed(a), ConstValue::Fixed(b)) => a
                        .checked_add(b)
                        .map(ConstValue::Fixed)
                        .ok_or_else(|| const_overflow("+", span)),
                    (BinOp::Sub, ConstValue::Fixed(a), ConstValue::Fixed(b)) => a
                        .checked_sub(b)
                        .map(ConstValue::Fixed)
                        .ok_or_else(|| const_overflow("-", span)),
                    (BinOp::Mul, ConstValue::Fixed(a), ConstValue::Fixed(b)) => {
                        let prod = (a as i128 * b as i128) / 65536;
                        i64::try_from(prod)
                            .map(ConstValue::Fixed)
                            .map_err(|_| const_overflow("*", span))
                    }
                    (BinOp::Div, ConstValue::Fixed(a), ConstValue::Fixed(b)) => {
                        if b == 0 {
                            return Err(InfimumDiagnostic::new(
                                "E064_CONST_EVAL",
                                "const-eval",
                                "Division by zero in fixed-point constant expression",
                                span,
                                "Ensure divisor is non-zero",
                            ));
                        }
                        let q = (a as i128 * 65536) / (b as i128);
                        i64::try_from(q)
                            .map(ConstValue::Fixed)
                            .map_err(|_| const_overflow("/", span))
                    }
                    (BinOp::Add, ConstValue::Dec64(a), ConstValue::Dec64(b)) => a
                        .checked_add(b)
                        .map(ConstValue::Dec64)
                        .ok_or_else(|| const_overflow("+", span)),
                    (BinOp::Sub, ConstValue::Dec64(a), ConstValue::Dec64(b)) => a
                        .checked_sub(b)
                        .map(ConstValue::Dec64)
                        .ok_or_else(|| const_overflow("-", span)),
                    (BinOp::Mul, ConstValue::Dec64(a), ConstValue::Dec64(b)) => {
                        let prod = (a as i128 * b as i128) / 10_000;
                        i64::try_from(prod)
                            .map(ConstValue::Dec64)
                            .map_err(|_| const_overflow("*", span))
                    }
                    (BinOp::Div, ConstValue::Dec64(a), ConstValue::Dec64(b)) => {
                        if b == 0 {
                            return Err(InfimumDiagnostic::new(
                                "E064_CONST_EVAL",
                                "const-eval",
                                "Division by zero in dec64 constant expression",
                                span,
                                "Ensure divisor is non-zero",
                            ));
                        }
                        let q = (a as i128 * 10_000) / (b as i128);
                        i64::try_from(q)
                            .map(ConstValue::Dec64)
                            .map_err(|_| const_overflow("/", span))
                    }
                    (BinOp::Mul, ConstValue::Int(a), ConstValue::Int(b)) => a
                        .checked_mul(b)
                        .map(ConstValue::Int)
                        .ok_or_else(|| const_overflow("*", span)),
                    (BinOp::Div, ConstValue::Int(a), ConstValue::Int(b)) => {
                        if b == 0 {
                            return Err(InfimumDiagnostic::new(
                                "E064_CONST_EVAL",
                                "const-eval",
                                "Division by zero in constant expression",
                                span,
                                "Ensure the divisor in a constant expression is non-zero",
                            ));
                        }
                        a.checked_div(b)
                            .map(ConstValue::Int)
                            .ok_or_else(|| const_overflow("/", span))
                    }
                    (BinOp::Mod, ConstValue::Int(a), ConstValue::Int(b)) => {
                        if b == 0 {
                            return Err(InfimumDiagnostic::new(
                                "E064_CONST_EVAL",
                                "const-eval",
                                "Modulo by zero in constant expression",
                                span,
                                "Ensure the divisor in a constant expression is non-zero",
                            ));
                        }
                        a.checked_rem(b)
                            .map(ConstValue::Int)
                            .ok_or_else(|| const_overflow("%", span))
                    }
                    (BinOp::BitAnd, ConstValue::Int(a), ConstValue::Int(b)) => {
                        Ok(ConstValue::Int(a & b))
                    }
                    (BinOp::BitOr, ConstValue::Int(a), ConstValue::Int(b)) => {
                        Ok(ConstValue::Int(a | b))
                    }
                    (BinOp::BitXor, ConstValue::Int(a), ConstValue::Int(b)) => {
                        Ok(ConstValue::Int(a ^ b))
                    }
                    (BinOp::Shl, ConstValue::Int(a), ConstValue::Int(b)) => {
                        if !(0..64).contains(&b) {
                            return Err(InfimumDiagnostic::new(
                                "E064_CONST_EVAL",
                                "const-eval",
                                format!("Invalid shift amount {b} in constant expression"),
                                span,
                                "Use a shift count in the range 0..63",
                            ));
                        }
                        Ok(ConstValue::Int(a.wrapping_shl(b as u32)))
                    }
                    (BinOp::Shr, ConstValue::Int(a), ConstValue::Int(b)) => {
                        if !(0..64).contains(&b) {
                            return Err(InfimumDiagnostic::new(
                                "E064_CONST_EVAL",
                                "const-eval",
                                format!("Invalid shift amount {b} in constant expression"),
                                span,
                                "Use a shift count in the range 0..63",
                            ));
                        }
                        Ok(ConstValue::Int(a.wrapping_shr(b as u32)))
                    }
                    (BinOp::Eq, ConstValue::Int(a), ConstValue::Int(b)) => {
                        Ok(ConstValue::Bool(a == b))
                    }
                    (BinOp::Ne, ConstValue::Int(a), ConstValue::Int(b)) => {
                        Ok(ConstValue::Bool(a != b))
                    }
                    (BinOp::Lt, ConstValue::Int(a), ConstValue::Int(b)) => {
                        Ok(ConstValue::Bool(a < b))
                    }
                    (BinOp::Le, ConstValue::Int(a), ConstValue::Int(b)) => {
                        Ok(ConstValue::Bool(a <= b))
                    }
                    (BinOp::Gt, ConstValue::Int(a), ConstValue::Int(b)) => {
                        Ok(ConstValue::Bool(a > b))
                    }
                    (BinOp::Ge, ConstValue::Int(a), ConstValue::Int(b)) => {
                        Ok(ConstValue::Bool(a >= b))
                    }
                    (BinOp::And, ConstValue::Bool(a), ConstValue::Bool(b)) => {
                        Ok(ConstValue::Bool(a && b))
                    }
                    (BinOp::Or, ConstValue::Bool(a), ConstValue::Bool(b)) => {
                        Ok(ConstValue::Bool(a || b))
                    }
                    (BinOp::Eq, ConstValue::Bool(a), ConstValue::Bool(b)) => {
                        Ok(ConstValue::Bool(a == b))
                    }
                    (BinOp::Ne, ConstValue::Bool(a), ConstValue::Bool(b)) => {
                        Ok(ConstValue::Bool(a != b))
                    }
                    _ => Err(InfimumDiagnostic::new(
                        "E064_CONST_EVAL",
                        "const-eval",
                        format!(
                            "Type mismatch for operator '{}' in constant expression",
                            op.as_str()
                        ),
                        span,
                        "Ensure operand types match the operator in constant expressions",
                    )),
                }
            }
            _ => Err(InfimumDiagnostic::new(
                "E064_CONST_EVAL",
                "const-eval",
                "Non-constant expression used where a compile-time constant is required",
                span,
                "Use integer/bool literals, arithmetic/bitwise operators, const names, Enum::Variant, or Layout::field",
            )),
        }
    }

    fn eval_const_i64(&self, expr: &RawExpr, span: Span, context: &str) -> Result<i64, InfimumDiagnostic> {
        match self.eval_const(expr, span)? {
            ConstValue::Int(v) | ConstValue::Fixed(v) | ConstValue::Dec64(v) => Ok(v),
            ConstValue::Bool(_) => Err(InfimumDiagnostic::new(
                "E064_CONST_EVAL",
                "const-eval",
                format!("Expected numeric constant for {context}, found bool"),
                span,
                "Provide an integer or fixed-point constant expression",
            )),
        }
    }

    fn resolve_layout_prop_by_canon(
        &self,
        lcanon: &str,
        disp_layout: &str,
        member: &str,
        prop: &str,
        span: Span,
    ) -> Result<i64, InfimumDiagnostic> {
        let ldef = self.layouts.get(lcanon).ok_or_else(|| {
            InfimumDiagnostic::new(
                "E061_UNKNOWN_LAYOUT_FIELD",
                "resolve",
                format!("Unknown layout '{disp_layout}' in '{disp_layout}::{member}::{prop}'"),
                span,
                format!("Declare 'layout {disp_layout}' before referencing its field properties"),
            )
        })?;
        let field = ldef
            .fields
            .iter()
            .find(|f| f.name == member)
            .ok_or_else(|| {
                InfimumDiagnostic::new(
                    "E061_UNKNOWN_LAYOUT_FIELD",
                    "resolve",
                    format!("Layout '{disp_layout}' has no field '{member}'"),
                    span,
                    format!("Check the fields declared in 'layout {disp_layout}'"),
                )
            })?;
        let meta = self
            .layout_field_meta
            .get(&(lcanon.to_string(), member.to_string()));
        match prop {
            "len" => Ok(field.len),
            "end" => Ok(field.offset + field.len),
            "stride" => Ok(meta.map(|m| m.stride).unwrap_or(1)),
            "count" => Ok(meta.map(|m| m.count).unwrap_or(field.len)),
            other => Err(InfimumDiagnostic::new(
                "E061_UNKNOWN_LAYOUT_FIELD",
                "resolve",
                format!("Unknown layout field property '{other}' on '{disp_layout}::{member}'"),
                span,
                "Supported layout field properties are '::len', '::end', '::stride', and '::count'",
            )),
        }
    }

    fn resolve_member_in_scope(
        &self,
        module: Option<&str>,
        head: &str,
        member: &str,
        span: Span,
    ) -> Result<Option<ConstValue>, InfimumDiagnostic> {
        let disp = match module {
            Some(m) => format!("{m}::{head}"),
            None => head.to_string(),
        };
        if let Some(sym) = self.lookup_enum_sym(module, head, span)? {
            if let Some(edef) = self.enums.get(&sym.canonical_name) {
                if let Some(v) = edef.variants.iter().find(|v| v.name == member) {
                    return Ok(Some(ConstValue::Int(v.value)));
                }
                return Err(InfimumDiagnostic::new(
                    "E061_UNKNOWN_ENUM_VARIANT",
                    "resolve",
                    format!("Enum '{disp}' has no variant '{member}'"),
                    span,
                    format!("Check the variants declared in 'enum {head}'"),
                ));
            }
        }
        if let Some(sym) = self.lookup_layout_sym(module, head, span)? {
            if let Some(ldef) = self.layouts.get(&sym.canonical_name) {
                if let Some(f) = ldef.fields.iter().find(|f| f.name == member) {
                    return Ok(Some(ConstValue::Int(f.offset)));
                }
                return Err(InfimumDiagnostic::new(
                    "E061_UNKNOWN_LAYOUT_FIELD",
                    "resolve",
                    format!("Layout '{disp}' has no field '{member}'"),
                    span,
                    format!("Check the fields declared in 'layout {head}'"),
                ));
            }
        }
        if let Some(sym) = self.lookup_struct_sym(module, head, span)? {
            if let Some(sdef) = self.structs.get(&sym.canonical_name) {
                if member == "SIZE" || member == "size" {
                    return Ok(Some(ConstValue::Int(sdef.size)));
                }
                if let Some(&off) = sdef.fields.get(member) {
                    return Ok(Some(ConstValue::Int(off)));
                }
                return Err(InfimumDiagnostic::new(
                    "E061_UNKNOWN_LAYOUT_FIELD",
                    "resolve",
                    format!("Struct '{disp}' has no field '{member}'"),
                    span,
                    format!(
                        "Available fields in 'struct {head}': {} (plus '::SIZE')",
                        sdef.field_names.join(", ")
                    ),
                ));
            }
        }
        Ok(None)
    }

    fn resolve_path_const(&self, segs: &[String], span: Span) -> Result<ConstValue, InfimumDiagnostic> {
        let full = segs.join("::");
        match segs {
            [head, member] => {
                // 1. Module constant: `m::CONST`
                if let Some(sym) = self.lookup_const_sym(Some(head), member, span)? {
                    if let Some(c) = self.consts.get(&sym.canonical_name) {
                        return Ok(c.value);
                    }
                }
                // 2. Local/imported Enum::Variant, Layout::field, Struct::SIZE/field
                if let Some(val) = self.resolve_member_in_scope(None, head, member, span)? {
                    return Ok(val);
                }
                Err(InfimumDiagnostic::new(
                    "E061_UNKNOWN_ENUM_VARIANT",
                    "resolve",
                    format!("Unknown module, enum, struct, or layout '{head}' in '{full}'"),
                    span,
                    format!("Check that '{head}' is declared or imported with 'use' and '{member}' is marked 'pub'"),
                ))
            }
            [a, b, c] => {
                // 1. Qualified module member: `m::Enum::Variant`, `m::Layout::field`, `m::Struct::SIZE`
                if self.lookup_namespace(a).is_some() {
                    if let Some(val) = self.resolve_member_in_scope(Some(a), b, c, span)? {
                        return Ok(val);
                    }
                    return Err(InfimumDiagnostic::new(
                        "E061_UNKNOWN_ENUM_VARIANT",
                        "resolve",
                        format!("Unknown exported enum, struct, or layout '{b}' in module '{a}' for '{full}'"),
                        span,
                        format!("Ensure '{b}' is marked 'pub' in module '{a}'"),
                    ));
                }
                // 2. Local/imported layout field property: `Layout::field::len/end/stride/count`
                let lcanon = self.resolve_layout_canon(None, a, span)?;
                Ok(ConstValue::Int(
                    self.resolve_layout_prop_by_canon(&lcanon, a, b, c, span)?,
                ))
            }
            [m, layout, field, prop] => {
                let lcanon = self.resolve_layout_canon(Some(m), layout, span)?;
                let disp = format!("{m}::{layout}");
                Ok(ConstValue::Int(
                    self.resolve_layout_prop_by_canon(&lcanon, &disp, field, prop, span)?,
                ))
            }
            _ => Err(InfimumDiagnostic::new(
                "E061_UNKNOWN_ENUM_VARIANT",
                "resolve",
                format!("Unsupported path '{full}'"),
                span,
                "Use up to 4 path segments (e.g. m::CONST, m::Enum::Var, m::Layout::field::count)",
            )),
        }
    }

    fn lower_layout_addr_expr(
        &mut self,
        layout: &str,
        field: &str,
        index: Option<&RawExpr>,
        subfield: Option<&str>,
        locals: &mut Vec<BTreeSet<String>>,
        span: Span,
    ) -> Result<Expr, InfimumDiagnostic> {
        let ldef = self.layouts.get(layout).ok_or_else(|| {
            InfimumDiagnostic::new(
                "E061_UNKNOWN_LAYOUT_FIELD",
                "resolve",
                format!("Unknown layout '{layout}' in '{layout}.{field}'"),
                span,
                format!("Declare 'layout {layout}' before accessing '{layout}.{field}'"),
            )
        })?;
        if !ldef.fields.iter().any(|f| f.name == field) {
            let names: Vec<&str> = ldef.fields.iter().take(12).map(|f| f.name.as_str()).collect();
            return Err(InfimumDiagnostic::new(
                "E061_UNKNOWN_LAYOUT_FIELD",
                "resolve",
                format!("Layout '{layout}' has no field '{field}'"),
                span,
                format!("Available fields in 'layout {layout}': {}", names.join(", ")),
            ));
        }
        let meta = self
            .layout_field_meta
            .get(&(layout.to_string(), field.to_string()))
            .cloned()
            .ok_or_else(|| {
                InfimumDiagnostic::new(
                    "E061_UNKNOWN_LAYOUT_FIELD",
                    "resolve",
                    format!("Missing layout metadata for '{layout}.{field}'"),
                    span,
                    "Internal layout metadata error",
                )
            })?;

        if meta.is_array && index.is_none() {
            let hint = match &meta.struct_type {
                Some(_) => format!(
                    "Use '{layout}.{field}[i].<field>' to access an element, or '{layout}::{field}' for the base word address"
                ),
                None => format!(
                    "Use '{layout}.{field}[i]' to access an element, or '{layout}::{field}' for the base word address"
                ),
            };
            return Err(InfimumDiagnostic::new(
                "E061_LAYOUT_ARRAY_ACCESS",
                "resolve",
                format!("Array field '{layout}.{field}' requires an index '[i]'"),
                span,
                hint,
            ));
        }
        if !meta.is_array && index.is_some() {
            return Err(InfimumDiagnostic::new(
                "E061_LAYOUT_ARRAY_ACCESS",
                "resolve",
                format!("Field '{layout}.{field}' is not an array; cannot index with '[...]'"),
                span,
                format!("Remove '[...]' or declare '{field}' as 'words[N]' / 'Struct[N]' in 'layout {layout}'"),
            ));
        }

        let sub_off: i64 = match (&meta.struct_type, subfield) {
            (Some(sname), Some(sf)) => {
                let sdef = self.structs.get(sname).ok_or_else(|| {
                    InfimumDiagnostic::new(
                        "E061_UNKNOWN_LAYOUT_FIELD",
                        "resolve",
                        format!("Unknown struct type '{sname}'"),
                        span,
                        format!("Declare 'struct {sname} {{ ... }}'"),
                    )
                })?;
                *sdef.fields.get(sf).ok_or_else(|| {
                    InfimumDiagnostic::new(
                        "E061_UNKNOWN_LAYOUT_FIELD",
                        "resolve",
                        format!("Struct '{sname}' has no field '{sf}'"),
                        span,
                        format!(
                            "Available fields in 'struct {sname}': {}",
                            sdef.field_names.join(", ")
                        ),
                    )
                })?
            }
            (Some(sname), None) => {
                let first = self
                    .structs
                    .get(sname)
                    .and_then(|s| s.field_names.first())
                    .map(|s| s.as_str())
                    .unwrap_or("x");
                return Err(InfimumDiagnostic::new(
                    "E061_UNKNOWN_LAYOUT_FIELD",
                    "resolve",
                    format!(
                        "Struct field '{layout}.{field}' of type '{sname}' requires a subfield access"
                    ),
                    span,
                    format!(
                        "Access a specific field, e.g. '{layout}.{field}{}.{first}'",
                        if meta.is_array { "[i]" } else { "" }
                    ),
                ));
            }
            (None, Some(sf)) => {
                return Err(InfimumDiagnostic::new(
                    "E061_UNKNOWN_LAYOUT_FIELD",
                    "resolve",
                    format!(
                        "Field '{layout}.{field}' is a plain word, not a struct; cannot access '.{sf}'"
                    ),
                    span,
                    format!("Remove '.{sf}' or declare '{field}' with a struct type"),
                ));
            }
            (None, None) => 0,
        };

        let data_offset = if meta.is_vec {
            meta.offset + 1
        } else {
            meta.offset
        };
        let base_unit = if meta.is_byte {
            data_offset * 4
        } else {
            data_offset + sub_off
        };
        match index {
            None => Ok(Expr::IntLit(base_unit)),
            Some(idx_raw) => {
                let idx_expr = self.lower_expr(idx_raw, locals)?;
                let idx_checked = if meta.is_vec {
                    Expr::BoundsCheck {
                        index: Box::new(idx_expr),
                        len: Box::new(Expr::MemLoad {
                            index: Box::new(Expr::IntLit(meta.offset)),
                            inv: Some((0, meta.count)),
                            fixed_ty: false,
                            region: meta.region_id,
                        }),
                        inclusive_hi: false,
                    }
                } else if meta.is_byte {
                    Expr::BoundsCheck {
                        index: Box::new(idx_expr),
                        len: Box::new(Expr::IntLit(meta.count)),
                        inclusive_hi: false,
                    }
                } else {
                    idx_expr
                };
                let scaled = if meta.stride == 1 || meta.is_byte {
                    idx_checked
                } else {
                    Expr::Binary {
                        op: BinOp::Mul,
                        lhs: Box::new(idx_checked),
                        rhs: Box::new(Expr::IntLit(meta.stride)),
                    }
                };
                if base_unit == 0 {
                    Ok(scaled)
                } else {
                    Ok(Expr::Binary {
                        op: BinOp::Add,
                        lhs: Box::new(Expr::IntLit(base_unit)),
                        rhs: Box::new(scaled),
                    })
                }
            }
        }
    }

    fn resolve_std_text_fn(&self, name: &str, span: Span) -> Result<String, InfimumDiagnostic> {
        if let Some(tid) = self.std_text_uid {
            if let Some(sym) = self.tables[tid].exports.fns.get(name) {
                return Ok(sym.canonical_name.clone());
            }
        }
        if let Some(sym) = self.lookup_fn_sym(None, name, span)? {
            return Ok(sym.canonical_name.clone());
        }
        Err(InfimumDiagnostic::new(
            "E064_CONST_EVAL",
            "resolve",
            format!("ui_fmt requires '{name}' from std/text.ifm"),
            span,
            "Import 'use \"std/text.ifm\";' or 'use \"std/prelude.ifm\";'",
        ))
    }

    fn inline_clamp_nonneg(&mut self, idx_expr: Expr, max_val: i64) -> Expr {
        let tmp = format!("__ifm_idx_{}", self.addr_counter);
        self.addr_counter += 1;
        Expr::Block {
            stmts: vec![Stmt::Let {
                name: tmp.clone(),
                mutable: false,
                ty: Some(Type::I64),
                value: idx_expr,
            }],
            tail: Box::new(Expr::If {
                cond: Box::new(Expr::Binary {
                    op: BinOp::Lt,
                    lhs: Box::new(Expr::Var(tmp.clone())),
                    rhs: Box::new(Expr::IntLit(0)),
                }),
                then_branch: Box::new(Expr::IntLit(0)),
                else_branch: Box::new(Expr::If {
                    cond: Box::new(Expr::Binary {
                        op: BinOp::Gt,
                        lhs: Box::new(Expr::Var(tmp.clone())),
                        rhs: Box::new(Expr::IntLit(max_val)),
                    }),
                    then_branch: Box::new(Expr::IntLit(max_val)),
                    else_branch: Box::new(Expr::Var(tmp)),
                }),
            }),
        }
    }

    pub(super) fn register_item(&mut self, item: RawItem, owner_u: &RawUnit) -> Result<(), InfimumDiagnostic> {
        match item {
            RawItem::Const(rc) => {
                let cname = unit_canonical_name(owner_u, &rc.name, false);
                let val = self.eval_const(&rc.expr, rc.span)?;
                let matches_ty = matches!(
                    (&rc.ty, val),
                    (Type::I64, ConstValue::Int(_))
                        | (Type::Fixed, ConstValue::Fixed(_))
                        | (Type::Dec64, ConstValue::Dec64(_))
                        | (Type::Bool, ConstValue::Bool(_))
                );
                if !matches_ty {
                    return Err(InfimumDiagnostic::new(
                        "E064_CONST_EVAL",
                        "const-eval",
                        format!(
                            "Constant '{}' declared as '{}' does not match initializer value",
                            rc.name, rc.ty
                        ),
                        rc.span,
                        "Ensure the constant's declared type matches its initializer expression",
                    ));
                }
                let def = ConstDef {
                    name: rc.name.clone(),
                    ty: rc.ty,
                    value: val,
                };
                self.consts.insert(cname, def);
            }
            RawItem::Enum(re) => {
                let cname = unit_canonical_name(owner_u, &re.name, false);
                let mut next_val: i64 = 0;
                let mut seen_variants = BTreeSet::new();
                let mut variants = Vec::with_capacity(re.variants.len());
                for rv in re.variants {
                    if !seen_variants.insert(rv.name.clone()) {
                        return Err(InfimumDiagnostic::new(
                            "E065_DUPLICATE_DECL",
                            "resolve",
                            format!("Duplicate variant '{}' in enum '{}'", rv.name, re.name),
                            rv.span,
                            "Ensure all enum variant names are unique",
                        ));
                    }
                    let val = match rv.value {
                        Some(expr) => self.eval_const_i64(
                            &expr,
                            rv.span,
                            &format!("enum variant {}::{}", re.name, rv.name),
                        )?,
                        None => next_val,
                    };
                    next_val = val.checked_add(1).ok_or_else(|| const_overflow("+", rv.span))?;
                    variants.push(EnumVariant {
                        name: rv.name,
                        value: val,
                    });
                }
                let def = EnumDef {
                    name: re.name.clone(),
                    variants,
                };
                self.enums.insert(cname, def);
            }
            RawItem::Struct(rs) => {
                let cname = unit_canonical_name(owner_u, &rs.name, false);
                if rs.fields.is_empty() {
                    return Err(InfimumDiagnostic::new(
                        "E064_CONST_EVAL",
                        "layout",
                        format!("Struct '{}' must declare at least one field", rs.name),
                        rs.span,
                        "Add at least one 'field: word' inside the struct body",
                    ));
                }
                let mut fields = BTreeMap::new();
                let mut field_invs = BTreeMap::new();
                let mut field_fixed = BTreeSet::new();
                let mut field_dec64 = BTreeSet::new();
                let mut field_names = Vec::with_capacity(rs.fields.len());
                let mut word_cursor: i64 = 0;
                for (fname, is_fixed, is_dec64, finv, fspan) in rs.fields.into_iter() {
                    if fields.insert(fname.clone(), word_cursor).is_some() {
                        return Err(InfimumDiagnostic::new(
                            "E065_DUPLICATE_DECL",
                            "layout",
                            format!("Duplicate field '{}' in struct '{}'", fname, rs.name),
                            fspan,
                            "Ensure all field names within a struct are unique",
                        ));
                    }
                    word_cursor += if is_dec64 { 2 } else { 1 };
                    if is_fixed {
                        field_fixed.insert(fname.clone());
                    }
                    if is_dec64 {
                        field_dec64.insert(fname.clone());
                    }
                    if let Some(ri) = finv {
                        let lo = self.eval_const_i64(&ri.lo, ri.span, "struct field invariant lower bound")?;
                        let hi_raw = self.eval_const_i64(&ri.hi, ri.span, "struct field invariant upper bound")?;
                        let hi = if ri.inclusive { hi_raw } else { hi_raw.saturating_sub(1) };
                        if lo > hi {
                            return Err(InfimumDiagnostic::new(
                                "E064_CONST_EVAL",
                                "layout",
                                format!("Empty invariant range {lo}..={hi} on struct field '{}::{}'", rs.name, fname),
                                ri.span,
                                "Ensure lower bound <= upper bound in 'inv lo..=hi'",
                            ));
                        }
                        field_invs.insert(fname.clone(), (lo, hi));
                    }
                    field_names.push(fname);
                }
                let size = word_cursor;
                self.structs.insert(
                    cname,
                    StructDef {
                        fields,
                        field_invs,
                        field_fixed,
                        field_dec64,
                        field_names,
                        size,
                    },
                );
            }
            RawItem::Layout(rl) => {
                let cname = unit_canonical_name(owner_u, &rl.name, false);
                let auto_placed = rl.base_expr.is_none();
                let base = match rl.base_expr {
                    Some(ref expr) => {
                        self.eval_const_i64(expr, rl.span, &format!("layout '{}' base", rl.name))?
                    }
                    None => self.auto_layout_cursor,
                };
                if base < 0 {
                    return Err(InfimumDiagnostic::new(
                        "E064_CONST_EVAL",
                        "layout",
                        format!("Layout '{}' base offset ({base}) cannot be negative", rl.name),
                        rl.span,
                        "Specify a non-negative base word offset (e.g. 'at 0')",
                    ));
                }
                let mut cursor = base;
                let mut seen_fields = BTreeSet::new();
                let mut fields = Vec::with_capacity(rl.fields.len());
                for rf in rl.fields {
                    if !seen_fields.insert(rf.name.clone()) {
                        return Err(InfimumDiagnostic::new(
                            "E065_DUPLICATE_DECL",
                            "layout",
                            format!("Duplicate field '{}' in layout '{}'", rf.name, rl.name),
                            rf.span,
                            "Ensure all field names within a layout are unique",
                        ));
                    }
                    let (resolved_struct_type, stride) = match &rf.struct_type {
                        Some(sname) => {
                            let scanon = self.resolve_struct_canon(
                                rf.struct_module.as_deref(),
                                sname,
                                rf.span,
                            )?;
                            let sdef = self.structs.get(&scanon).ok_or_else(|| {
                                InfimumDiagnostic::new(
                                    "E061_UNKNOWN_LAYOUT_FIELD",
                                    "layout",
                                    format!(
                                        "Unknown type '{}' for layout field '{}::{}'",
                                        sname, rl.name, rf.name
                                    ),
                                    rf.span,
                                    "Use 'word', 'words[N]', or declare 'struct TypeName { ... }' before this layout",
                                )
                            })?;
                            (Some(scanon), sdef.size)
                        }
                        None => (None, if rf.is_dec64 { 2 } else { 1 }),
                    };
                    let count = match rf.len_expr {
                        Some(ref expr) => {
                            let l = self.eval_const_i64(
                                expr,
                                rf.span,
                                &format!("layout field '{}::{}' length", rl.name, rf.name),
                            )?;
                            if l <= 0 {
                                return Err(InfimumDiagnostic::new(
                                    "E064_CONST_EVAL",
                                    "layout",
                                    format!(
                                        "Layout buffer '{}::{}' length ({l}) must be positive",
                                        rl.name, rf.name
                                    ),
                                    rf.span,
                                    "Use a positive integer length for '[N]'",
                                ));
                            }
                            l
                        }
                        None => 1,
                    };
                    let data_words = if rf.is_byte {
                        count
                            .checked_add(3)
                            .ok_or_else(|| const_overflow("+", rf.span))?
                            / 4
                    } else {
                        count
                            .checked_mul(stride)
                            .ok_or_else(|| const_overflow("*", rf.span))?
                    };
                    let len = if rf.is_vec {
                        data_words
                            .checked_add(1)
                            .ok_or_else(|| const_overflow("+", rf.span))?
                    } else {
                        data_words
                    };
                    let offset = match rf.at_expr {
                        Some(ref expr) => {
                            let o = self.eval_const_i64(
                                expr,
                                rf.span,
                                &format!("layout field '{}::{}' offset", rl.name, rf.name),
                            )?;
                            if o < 0 {
                                return Err(InfimumDiagnostic::new(
                                    "E064_CONST_EVAL",
                                    "layout",
                                    format!(
                                        "Layout field '{}::{}' offset ({o}) cannot be negative",
                                        rl.name, rf.name
                                    ),
                                    rf.span,
                                    "Specify a non-negative word offset after 'at'",
                                ));
                            }
                            o
                        }
                        None => cursor,
                    };
                    let end = offset
                        .checked_add(len)
                        .ok_or_else(|| const_overflow("+", rf.span))?;
                    cursor = end;
                    self.layout_spans.push((
                        offset,
                        end,
                        format!("{}::{}", rl.name, rf.name),
                        rf.span,
                    ));
                    let field_inv = match rf.inv {
                        Some(ri) => {
                            let lo = self.eval_const_i64(&ri.lo, ri.span, "layout field invariant lower bound")?;
                            let hi_raw = self.eval_const_i64(&ri.hi, ri.span, "layout field invariant upper bound")?;
                            let hi = if ri.inclusive { hi_raw } else { hi_raw.saturating_sub(1) };
                            if lo > hi {
                                return Err(InfimumDiagnostic::new(
                                    "E064_CONST_EVAL",
                                    "layout",
                                    format!("Empty invariant range {lo}..={hi} on layout field '{}::{}'", rl.name, rf.name),
                                    ri.span,
                                    "Ensure lower bound <= upper bound in 'inv lo..=hi'",
                                ));
                            }
                            Some((lo, hi))
                        }
                        None => None,
                    };
                    let (region_id, data_region_id) = if rf.is_vec {
                        (self.alloc_scalar_region(), self.alloc_array_region())
                    } else if rf.is_array {
                        let r = self.alloc_array_region();
                        (r, r)
                    } else {
                        let r = self.alloc_scalar_region();
                        (r, r)
                    };
                    self.layout_field_meta.insert(
                        (cname.clone(), rf.name.clone()),
                        LayoutFieldMeta {
                            offset,
                            is_array: rf.is_array,
                            is_vec: rf.is_vec,
                            is_fixed: rf.is_fixed,
                            is_dec64: rf.is_dec64,
                            is_byte: rf.is_byte,
                            struct_type: resolved_struct_type,
                            stride,
                            count,
                            inv: field_inv,
                            region_id,
                            data_region_id,
                        },
                    );
                    fields.push(LayoutField {
                        name: rf.name,
                        offset,
                        len,
                        is_array: rf.is_array,
                        is_vec: rf.is_vec,
                        cap: count,
                        stride,
                        elem_bytes: if rf.is_byte {
                            1
                        } else if rf.is_dec64 {
                            8
                        } else {
                            4
                        },
                    });
                }
                if auto_placed && cursor > self.auto_layout_cursor {
                    self.auto_layout_cursor = cursor;
                }
                let def = LayoutDef {
                    name: rl.name.clone(),
                    base,
                    fields,
                };
                self.layouts.insert(cname, def);
            }
            RawItem::Mod(_) => {}
        }
        Ok(())
    }

    pub(super) fn verify_no_layout_overlaps(&self) -> Result<(), InfimumDiagnostic> {
        // Protect all std/sys_mem reserved runtime words & ABI mailboxes in GPU apps.
        if self.has_std_gfx {
            const RESERVED_GPU_REGIONS: &[(i64, i64, &str)] = &[
                (16, 17, "SYS_SCRATCH_CURSOR_WORD"),
                (62, 63, "SYS_HOST_RET_WORD"),
                (64, 128, "SYS_CLIP_RECTS_WORD (hardware clip rects)"),
                (128, 192, "SYS_FORMA_MAILBOX_WORD (Forma input/action mailbox)"),
                (192, 224, "SYS_INPUT_BASE_WORD (unified input state)"),
                (256, 1024, "SYS_FONT_METRICS (proportional font advance table)"),
                (4096, 49152, "SYS_SCRATCH_BASE_WORD (FrameScratch bump arena)"),
                (49152, 65536, "SYS_CLIPBOARD_BASE_WORD (clipboard UTF-8 mailbox)"),
                (65536, 705536, "SYS_GPU_PRIMS_BASE_WORD (GPU primitive command stream)"),
            ];
            for (start, end, label, span) in &self.layout_spans {
                let field_name = label.rsplit("::").next().unwrap_or("");
                if *start <= 11 && 11 < *end && field_name != "cursor_kind" {
                    return Err(InfimumDiagnostic::new(
                        "E066_RESERVED_RUNTIME_ADDR",
                        "layout",
                        format!(
                            "Layout field '{label}' ([{start}..{end})) overwrites reserved std/gfx slot 11 (cursor_kind)"
                        ),
                        *span,
                        "Omit 'at 0' (layouts without 'at' auto-place safely at word 705536+) or explicitly pin 'cursor_kind: word at 11'",
                    ));
                }
                if *start <= 12 && 12 < *end && field_name != "prim_count" {
                    return Err(InfimumDiagnostic::new(
                        "E066_RESERVED_RUNTIME_ADDR",
                        "layout",
                        format!(
                            "Layout field '{label}' ([{start}..{end})) overwrites reserved std/gfx slot 12 (prim_count), which causes a black screen"
                        ),
                        *span,
                        "Omit 'at 0' (layouts without 'at' auto-place safely at word 705536+) or explicitly pin 'prim_count: word at 12'",
                    ));
                }
                for &(r_start, r_end, r_name) in RESERVED_GPU_REGIONS {
                    if *start < r_end && r_start < *end {
                        return Err(InfimumDiagnostic::new(
                            "E066_RESERVED_RUNTIME_ADDR",
                            "layout",
                            format!(
                                "Layout field '{label}' ([{start}..{end})) overlaps reserved std/sys_mem region {r_name} ([{r_start}..{r_end}))"
                            ),
                            *span,
                            "Remove explicit 'at <offset>' so the compiler auto-places this layout safely at word 705536+ (above all system ABI & GPU memory)",
                        ));
                    }
                }
            }
        }

        const LINEAR_MEM_MAX_WORDS: i64 = 16_777_216; // Up to 1024 Wasm pages = 64 MiB (auto-sized 8/16/32/64 MiB)
        for (start, end, label, span) in &self.layout_spans {
            if *start < 0 || *end > LINEAR_MEM_MAX_WORDS {
                return Err(InfimumDiagnostic::new(
                    "E067_LAYOUT_OUT_OF_MEMORY",
                    "layout",
                    format!(
                        "Layout field '{label}' ([{start}..{end})) exceeds the 64 MiB linear memory ceiling ({LINEAR_MEM_MAX_WORDS} words)"
                    ),
                    *span,
                    format!(
                        "Place '{label}' strictly within [0..{LINEAR_MEM_MAX_WORDS}) words (e.g. shrink large buffers or lower its 'at' offset) to prevent address wrap-around corruption"
                    ),
                ));
            }
        }

        let mut intervals = self.layout_spans.clone();
        intervals.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let mut max_end: Option<(i64, i64, String)> = None;
        for (start, end, label, span) in intervals {
            if let Some((prev_start, prev_end, ref prev_label)) = max_end {
                if prev_end > start {
                    return Err(InfimumDiagnostic::new(
                        "E062_LAYOUT_OVERLAP",
                        "layout",
                        format!(
                            "Linear memory layout overlap: '{prev_label}' ([{prev_start}..{prev_end})) overlaps '{label}' ([{start}..{end}))"
                        ),
                        span,
                        format!(
                            "Move '{label}' to at least word offset {prev_end} (or shrink '{prev_label}') so all layout regions are strictly disjoint"
                        ),
                    ));
                }
            }
            let replace = match &max_end {
                Some((_, prev_end, _)) => end > *prev_end,
                None => true,
            };
            if replace {
                max_end = Some((start, end, label));
            }
        }
        Ok(())
    }

    pub(super) fn lower_fn(&mut self, raw: RawFnDef) -> Result<FnDef, InfimumDiagnostic> {
        let mut params = Vec::with_capacity(raw.params.len());
        let mut init_struct_vars = BTreeMap::new();
        let mut init_slice_vars = BTreeMap::new();
        let mut init_tagged_vars = BTreeMap::new();
        for (pname, raw_ty) in &raw.params {
            let resolved_ty = self.resolve_raw_type(raw_ty)?;
            if let RawType::Named { module, name, span } = raw_ty {
                let scanon = self.resolve_struct_canon(module.as_deref(), name, *span)?;
                init_struct_vars.insert(pname.clone(), scanon);
            } else if let RawType::Slice(elem) = raw_ty {
                let smeta = self.resolve_slice_elem(elem)?;
                init_slice_vars.insert(pname.clone(), smeta);
            } else if matches!(raw_ty, RawType::Builtin(Type::Str)) {
                init_slice_vars.insert(pname.clone(), SliceElemMeta::utf8_str());
            } else if let Some(tmeta) = self.resolve_tagged_meta(raw_ty)? {
                init_tagged_vars.insert(pname.clone(), tmeta);
            }
            params.push(Param {
                name: pname.clone(),
                ty: resolved_ty,
            });
        }
        let ret_type = self.resolve_raw_type(&raw.ret_type)?;
        let ret_tagged_meta = self.resolve_tagged_meta(&raw.ret_type)?;
        if let RawType::Named { module, name, span } = &raw.ret_type {
            let scanon = self.resolve_struct_canon(module.as_deref(), name, *span)?;
            init_struct_vars.insert("result".to_string(), scanon);
        } else if let RawType::Slice(elem) = &raw.ret_type {
            let smeta = self.resolve_slice_elem(elem)?;
            init_slice_vars.insert("result".to_string(), smeta);
        } else if matches!(&raw.ret_type, RawType::Builtin(Type::Str)) {
            init_slice_vars.insert("result".to_string(), SliceElemMeta::utf8_str());
        } else if let Some(ref tmeta) = ret_tagged_meta {
            init_tagged_vars.insert("result".to_string(), tmeta.clone());
        }
        self.struct_vars.push(init_struct_vars);
        self.slice_vars.push(init_slice_vars);
        self.tagged_vars.push(init_tagged_vars);
        let prev_ret_ty = self.cur_fn_ret_type.replace(ret_type.clone());
        self.expected_tagged_stack.push(ret_tagged_meta);

        let mut locals: Vec<BTreeSet<String>> = vec![params.iter().map(|p| p.name.clone()).collect()];

        let mut requires = Vec::with_capacity(raw.requires.len());
        for r in &raw.requires {
            requires.push(self.lower_expr(r, &mut locals)?);
        }
        let mut ensures = Vec::with_capacity(raw.ensures.len());
        for e in &raw.ensures {
            ensures.push(self.lower_expr(e, &mut locals)?);
        }
        let body = self.lower_expr(&raw.body, &mut locals)?;
        self.expected_tagged_stack.pop();
        self.cur_fn_ret_type = prev_ret_ty;
        self.tagged_vars.pop();
        self.slice_vars.pop();
        self.struct_vars.pop();

        Ok(FnDef {
            name: raw.name,
            exported: raw.exported,
            params,
            effects: raw.effects,
            ret_type,
            requires,
            ensures,
            body,
            source_file: raw.source_file,
            span: Some(raw.span),
        })
    }

    fn lookup_layout_inv(
        &self,
        layout: &str,
        field: &str,
        subfield: Option<&str>,
    ) -> Option<(i64, i64)> {
        let meta = self
            .layout_field_meta
            .get(&(layout.to_string(), field.to_string()))?;
        if let Some(sub) = subfield {
            let sname = meta.struct_type.as_deref()?;
            let sdef = self.structs.get(sname)?;
            sdef.field_invs.get(sub).copied()
        } else {
            meta.inv
        }
    }

    fn lookup_layout_fixed(
        &self,
        layout: &str,
        field: &str,
        subfield: Option<&str>,
    ) -> bool {
        let Some(meta) = self
            .layout_field_meta
            .get(&(layout.to_string(), field.to_string()))
        else {
            return false;
        };
        if let Some(sub) = subfield {
            let Some(sname) = meta.struct_type.as_deref() else {
                return false;
            };
            let Some(sdef) = self.structs.get(sname) else {
                return false;
            };
            sdef.field_fixed.contains(sub)
        } else {
            meta.is_fixed
        }
    }

    fn lookup_layout_dec64(
        &self,
        layout: &str,
        field: &str,
        subfield: Option<&str>,
    ) -> bool {
        let Some(meta) = self
            .layout_field_meta
            .get(&(layout.to_string(), field.to_string()))
        else {
            return false;
        };
        if let Some(sub) = subfield {
            let Some(sname) = meta.struct_type.as_deref() else {
                return false;
            };
            let Some(sdef) = self.structs.get(sname) else {
                return false;
            };
            sdef.field_dec64.contains(sub)
        } else {
            meta.is_dec64
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn desugar_ui_fmt(
        &mut self,
        fmt_str: &str,
        x_raw: &RawExpr,
        y_raw: &RawExpr,
        sz_raw: &RawExpr,
        st_raw: &RawExpr,
        col_raw: &RawExpr,
        clip_raw: &RawExpr,
        locals: &mut Vec<BTreeSet<String>>,
    ) -> Result<Expr, InfimumDiagnostic> {
        enum Seg {
            Lit(String),
            Expr(RawExpr, Option<i64>),
        }
        let mut segs: Vec<Seg> = Vec::new();
        let mut lit = String::new();
        let chars: Vec<char> = fmt_str.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '{' {
                if i + 1 < chars.len() && chars[i + 1] == '{' {
                    lit.push('{');
                    i += 2;
                    continue;
                }
                if !lit.is_empty() {
                    segs.push(Seg::Lit(std::mem::take(&mut lit)));
                }
                i += 1;
                let start = i;
                let mut depth = 1usize;
                while i < chars.len() && depth > 0 {
                    if chars[i] == '{' {
                        depth += 1;
                    } else if chars[i] == '}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    i += 1;
                }
                if depth != 0 {
                    return Err(InfimumDiagnostic::new(
                        "E070_INVALID_FMT_STRING",
                        "parse",
                        format!("Unclosed '{{' in ui_fmt string \"{fmt_str}\""),
                        Span::zero(),
                        "Close each placeholder with '}' (or escape a literal brace as '{{')",
                    ));
                }
                let expr_src: String = chars[start..i].iter().collect();
                i += 1; // skip '}'
                let (expr_body, fixed_prec) = if let Some((lhs, prec_str)) = expr_src.rsplit_once(":.") {
                    let prec = prec_str.trim().parse::<i64>().map_err(|_| {
                        InfimumDiagnostic::new(
                            "E070_INVALID_FMT_STRING",
                            "parse",
                            format!("Invalid precision specifier ':.{prec_str}' in ui_fmt string \"{fmt_str}\""),
                            Span::zero(),
                            "Use ':.0', ':.1', ':.2', ':.3', or ':.4' for fixed-point formatting",
                        )
                    })?;
                    (lhs.trim(), Some(prec.clamp(0, 4)))
                } else {
                    (expr_src.trim(), None)
                };
                let toks = tokenize(expr_body)?;
                let mut sub_parser = Parser { tokens: toks, idx: 0 };
                let parsed_expr = sub_parser.parse_expr()?;
                segs.push(Seg::Expr(parsed_expr, fixed_prec));
            } else if chars[i] == '}' && i + 1 < chars.len() && chars[i + 1] == '}' {
                lit.push('}');
                i += 2;
            } else {
                lit.push(chars[i]);
                i += 1;
            }
        }
        if !lit.is_empty() {
            segs.push(Seg::Lit(lit));
        }

        let id = self.addr_counter;
        self.addr_counter += 1;
        let vx = format!("__ifm_fx_{id}");
        let vw = format!("__ifm_fw_{id}");
        let vy = format!("__ifm_fy_{id}");
        let vsz = format!("__ifm_fsz_{id}");
        let vst = format!("__ifm_fst_{id}");
        let vcol = format!("__ifm_fcol_{id}");
        let vclip = format!("__ifm_fclip_{id}");

        let mut stmts = vec![
            Stmt::Let {
                name: vx.clone(),
                mutable: false,
                ty: Some(Type::I64),
                value: self.lower_expr(x_raw, locals)?,
            },
            Stmt::Let {
                name: vw.clone(),
                mutable: true,
                ty: Some(Type::I64),
                value: Expr::IntLit(0),
            },
            Stmt::Let {
                name: vy.clone(),
                mutable: false,
                ty: Some(Type::I64),
                value: self.lower_expr(y_raw, locals)?,
            },
            Stmt::Let {
                name: vsz.clone(),
                mutable: false,
                ty: Some(Type::I64),
                value: self.lower_expr(sz_raw, locals)?,
            },
            Stmt::Let {
                name: vst.clone(),
                mutable: false,
                ty: Some(Type::I64),
                value: self.lower_expr(st_raw, locals)?,
            },
            Stmt::Let {
                name: vcol.clone(),
                mutable: false,
                ty: Some(Type::I64),
                value: self.lower_expr(col_raw, locals)?,
            },
            Stmt::Let {
                name: vclip.clone(),
                mutable: false,
                ty: Some(Type::I64),
                value: self.lower_expr(clip_raw, locals)?,
            },
        ];

        for seg in segs {
            let cur_x = Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(Expr::Var(vx.clone())),
                rhs: Box::new(Expr::Var(vw.clone())),
            };
            let call = match seg {
                Seg::Lit(s) => Expr::Call {
                    target: TargetRef::Named(self.resolve_std_text_fn("ui_text", Span::zero())?),
                    args: vec![
                        cur_x,
                        Expr::Var(vy.clone()),
                        Expr::StrLit(s),
                        Expr::Var(vsz.clone()),
                        Expr::Var(vst.clone()),
                        Expr::Var(vcol.clone()),
                        Expr::Var(vclip.clone()),
                    ],
                },
                Seg::Expr(e, Some(prec)) => Expr::Call {
                    target: TargetRef::Named(self.resolve_std_text_fn("ui_fixed", Span::zero())?),
                    args: vec![
                        cur_x,
                        Expr::Var(vy.clone()),
                        self.lower_expr(&e, locals)?,
                        Expr::IntLit(prec),
                        Expr::Var(vsz.clone()),
                        Expr::Var(vst.clone()),
                        Expr::Var(vcol.clone()),
                        Expr::Var(vclip.clone()),
                    ],
                },
                Seg::Expr(e, None) => Expr::Call {
                    target: TargetRef::Named(self.resolve_std_text_fn("ui_int", Span::zero())?),
                    args: vec![
                        cur_x,
                        Expr::Var(vy.clone()),
                        self.lower_expr(&e, locals)?,
                        Expr::Var(vsz.clone()),
                        Expr::Var(vst.clone()),
                        Expr::Var(vcol.clone()),
                        Expr::Var(vclip.clone()),
                    ],
                },
            };
            stmts.push(Stmt::Assign {
                name: vw.clone(),
                value: Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(Expr::Var(vw.clone())),
                    rhs: Box::new(call),
                },
            });
        }

        Ok(Expr::Block {
            stmts,
            tail: Box::new(Expr::Var(vw)),
        })
    }

    fn desugar_ui_fmt_width(
        &mut self,
        fmt_str: &str,
        sz_raw: &RawExpr,
        st_raw: &RawExpr,
        locals: &mut Vec<BTreeSet<String>>,
    ) -> Result<Expr, InfimumDiagnostic> {
        enum Seg {
            Lit(String),
            Expr(RawExpr, Option<i64>),
        }
        let mut segs: Vec<Seg> = Vec::new();
        let mut lit = String::new();
        let chars: Vec<char> = fmt_str.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '{' {
                if i + 1 < chars.len() && chars[i + 1] == '{' {
                    lit.push('{');
                    i += 2;
                    continue;
                }
                if !lit.is_empty() {
                    segs.push(Seg::Lit(std::mem::take(&mut lit)));
                }
                i += 1;
                let start = i;
                let mut depth = 1usize;
                while i < chars.len() && depth > 0 {
                    if chars[i] == '{' {
                        depth += 1;
                    } else if chars[i] == '}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    i += 1;
                }
                if depth != 0 {
                    return Err(InfimumDiagnostic::new(
                        "E070_INVALID_FMT_STRING",
                        "parse",
                        format!("Unclosed '{{' in ui_fmt_width string \"{fmt_str}\""),
                        Span::zero(),
                        "Close each placeholder with '}'",
                    ));
                }
                let expr_src: String = chars[start..i].iter().collect();
                i += 1;
                let (expr_body, fixed_prec) = if let Some((lhs, prec_str)) = expr_src.rsplit_once(":.") {
                    let prec = prec_str.trim().parse::<i64>().map_err(|_| {
                        InfimumDiagnostic::new(
                            "E070_INVALID_FMT_STRING",
                            "parse",
                            format!("Invalid precision specifier ':.{prec_str}' in ui_fmt_width string \"{fmt_str}\""),
                            Span::zero(),
                            "Use ':.0' .. ':.4' for fixed-point formatting",
                        )
                    })?;
                    (lhs.trim(), Some(prec.clamp(0, 4)))
                } else {
                    (expr_src.trim(), None)
                };
                let toks = tokenize(expr_body)?;
                let mut sub_parser = Parser { tokens: toks, idx: 0 };
                let parsed_expr = sub_parser.parse_expr()?;
                segs.push(Seg::Expr(parsed_expr, fixed_prec));
            } else if chars[i] == '}' && i + 1 < chars.len() && chars[i + 1] == '}' {
                lit.push('}');
                i += 2;
            } else {
                lit.push(chars[i]);
                i += 1;
            }
        }
        if !lit.is_empty() {
            segs.push(Seg::Lit(lit));
        }

        let id = self.addr_counter;
        self.addr_counter += 1;
        let vw = format!("__ifm_fw_{id}");
        let vsz = format!("__ifm_fwsz_{id}");
        let vst = format!("__ifm_fwst_{id}");
        let mut stmts = vec![
            Stmt::Let {
                name: vw.clone(),
                mutable: true,
                ty: Some(Type::I64),
                value: Expr::IntLit(0),
            },
            Stmt::Let {
                name: vsz.clone(),
                mutable: false,
                ty: Some(Type::I64),
                value: self.lower_expr(sz_raw, locals)?,
            },
            Stmt::Let {
                name: vst.clone(),
                mutable: false,
                ty: Some(Type::I64),
                value: self.lower_expr(st_raw, locals)?,
            },
        ];
        for seg in segs {
            let add_call = match seg {
                Seg::Lit(s) => Expr::Call {
                    target: TargetRef::Named(self.resolve_std_text_fn("ui_text_width", Span::zero())?),
                    args: vec![Expr::StrLit(s), Expr::Var(vsz.clone()), Expr::Var(vst.clone())],
                },
                Seg::Expr(e, Some(prec)) => Expr::Call {
                    target: TargetRef::Named(self.resolve_std_text_fn("ui_fixed_width", Span::zero())?),
                    args: vec![
                        self.lower_expr(&e, locals)?,
                        Expr::IntLit(prec),
                        Expr::Var(vsz.clone()),
                        Expr::Var(vst.clone()),
                    ],
                },
                Seg::Expr(e, None) => Expr::Call {
                    target: TargetRef::Named(self.resolve_std_text_fn("ui_int_width", Span::zero())?),
                    args: vec![
                        self.lower_expr(&e, locals)?,
                        Expr::Var(vsz.clone()),
                        Expr::Var(vst.clone()),
                    ],
                },
            };
            stmts.push(Stmt::Assign {
                name: vw.clone(),
                value: Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(Expr::Var(vw.clone())),
                    rhs: Box::new(add_call),
                },
            });
        }
        Ok(Expr::Block {
            stmts,
            tail: Box::new(Expr::Var(vw)),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn desugar_ui_fmt_centered(
        &mut self,
        fmt_str: &str,
        cx_raw: &RawExpr,
        y_raw: &RawExpr,
        sz_raw: &RawExpr,
        st_raw: &RawExpr,
        col_raw: &RawExpr,
        clip_raw: &RawExpr,
        locals: &mut Vec<BTreeSet<String>>,
    ) -> Result<Expr, InfimumDiagnostic> {
        let id = self.addr_counter;
        self.addr_counter += 1;
        let vtw = format!("__ifm_fctw_{id}");
        let vcx = format!("__ifm_fccx_{id}");
        let w_expr = self.desugar_ui_fmt_width(fmt_str, sz_raw, st_raw, locals)?;
        let start_x_raw = RawExpr::Binary {
            op: BinOp::Sub,
            lhs: Box::new(RawExpr::Var(vcx.clone())),
            rhs: Box::new(RawExpr::Binary {
                op: BinOp::Div,
                lhs: Box::new(RawExpr::Var(vtw.clone())),
                rhs: Box::new(RawExpr::IntLit(2)),
            }),
        };
        let draw_expr = self.desugar_ui_fmt(
            fmt_str,
            &start_x_raw,
            y_raw,
            sz_raw,
            st_raw,
            col_raw,
            clip_raw,
            locals,
        )?;
        Ok(Expr::Block {
            stmts: vec![
                Stmt::Let {
                    name: vcx,
                    mutable: false,
                    ty: Some(Type::I64),
                    value: self.lower_expr(cx_raw, locals)?,
                },
                Stmt::Let {
                    name: vtw,
                    mutable: false,
                    ty: Some(Type::I64),
                    value: w_expr,
                },
            ],
            tail: Box::new(draw_expr),
        })
    }

    fn is_shadowed(locals: &[BTreeSet<String>], name: &str) -> bool {
        locals.iter().any(|frame| frame.contains(name))
    }

    fn active_loop_guard(&self) -> Option<Expr> {
        let ctx = self.loop_stack.last()?;
        match (&ctx.brk_var, &ctx.cont_var) {
            (Some(b), Some(c)) => Some(Expr::Binary {
                op: BinOp::And,
                lhs: Box::new(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(Expr::Var(b.clone())),
                }),
                rhs: Box::new(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(Expr::Var(c.clone())),
                }),
            }),
            (Some(b), None) => Some(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(Expr::Var(b.clone())),
            }),
            (None, Some(c)) => Some(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(Expr::Var(c.clone())),
            }),
            (None, None) => None,
        }
    }

    fn lower_stmts(
        &mut self,
        stmts: &[RawStmt],
        locals: &mut Vec<BTreeSet<String>>,
    ) -> Result<Vec<Stmt>, InfimumDiagnostic> {
        let mut out = Vec::with_capacity(stmts.len());
        let mut idx = 0;
        while idx < stmts.len() {
            let s = &stmts[idx];
            match s {
                RawStmt::Let {
                    name,
                    mutable,
                    ty,
                    value,
                } => {
                    let resolved_ty = match ty {
                        Some(rt) => Some(self.resolve_raw_type(rt)?),
                        None => None,
                    };
                    let inferred_struct = match ty {
                        Some(RawType::Named { module, name, span }) => {
                            Some(self.resolve_struct_canon(module.as_deref(), name, *span)?)
                        }
                        _ => self.infer_raw_expr_struct(value),
                    };
                    let inferred_slice = match ty {
                        Some(RawType::Slice(elem)) => Some(self.resolve_slice_elem(elem)?),
                        Some(RawType::Builtin(Type::Str)) => Some(SliceElemMeta::utf8_str()),
                        _ => self.infer_raw_expr_slice(value),
                    };
                    let explicit_tagged = match ty {
                        Some(rt) => self.resolve_tagged_meta(rt)?,
                        None => None,
                    };
                    let inferred_tagged = explicit_tagged
                        .clone()
                        .or_else(|| self.infer_raw_expr_tagged(value));
                    self.expected_tagged_stack.push(explicit_tagged);
                    let v = self.lower_expr(value, locals)?;
                    self.expected_tagged_stack.pop();
                    if let Some(top) = locals.last_mut() {
                        top.insert(name.clone());
                    }
                    if let Some(sname) = inferred_struct {
                        if let Some(sv_top) = self.struct_vars.last_mut() {
                            sv_top.insert(name.clone(), sname);
                        }
                    }
                    if let Some(smeta) = inferred_slice {
                        if let Some(sl_top) = self.slice_vars.last_mut() {
                            sl_top.insert(name.clone(), smeta);
                        }
                    }
                    if let Some(tmeta) = inferred_tagged {
                        if let Some(tg_top) = self.tagged_vars.last_mut() {
                            tg_top.insert(name.clone(), tmeta);
                        }
                    }
                    out.push(Stmt::Let {
                        name: name.clone(),
                        mutable: *mutable,
                        ty: resolved_ty,
                        value: v,
                    });
                }
                RawStmt::LetTuple { names, value } => {
                    let v = self.lower_expr(value, locals)?;
                    if let Some(top) = locals.last_mut() {
                        for (n, _) in names {
                            top.insert(n.clone());
                        }
                    }
                    out.push(Stmt::LetTuple {
                        names: names.clone(),
                        value: v,
                    });
                }
                RawStmt::Assign { name, op, value } => {
                    let rhs = self.lower_expr(value, locals)?;
                    let final_val = match op {
                        None => rhs,
                        Some(binop) => Expr::Binary {
                            op: *binop,
                            lhs: Box::new(Expr::Var(name.clone())),
                            rhs: Box::new(rhs),
                        },
                    };
                    out.push(Stmt::Assign {
                        name: name.clone(),
                        value: final_val,
                    });
                }
                RawStmt::LayoutStore {
                    module,
                    layout,
                    field,
                    index,
                    subfield,
                    op,
                    value,
                    span,
                } => {
                    // Case A: Local value-struct field mutation (`v.x = e;` / `v.x += e;`)
                    if module.is_none() && index.is_none() && subfield.is_none() {
                        if let Some(sname) = self.lookup_struct_var(layout) {
                            let sdef = self.structs.get(&sname).cloned().ok_or_else(|| {
                                InfimumDiagnostic::new(
                                    "E061_UNKNOWN_STRUCT",
                                    "parse",
                                    format!("Unknown struct '{sname}'"),
                                    *span,
                                    "Declare the struct before using it",
                                )
                            })?;
                            let fidx = sdef
                                .field_names
                                .iter()
                                .position(|n| n == field)
                                .ok_or_else(|| {
                                    InfimumDiagnostic::new(
                                        "E063_UNKNOWN_FIELD",
                                        "parse",
                                        format!("Struct '{sname}' has no field '{field}'"),
                                        *span,
                                        format!(
                                            "Available fields on '{sname}': {}",
                                            sdef.field_names.join(", ")
                                        ),
                                    )
                                })?;
                            let rhs = self.lower_expr(value, locals)?;
                            let new_fval = match op {
                                None => rhs,
                                Some(binop) => Expr::Binary {
                                    op: *binop,
                                    lhs: Box::new(Expr::TupleField {
                                        expr: Box::new(Expr::Var(layout.clone())),
                                        index: fidx,
                                    }),
                                    rhs: Box::new(rhs),
                                },
                            };
                            let mut elems = Vec::with_capacity(sdef.field_names.len());
                            for k in 0..sdef.field_names.len() {
                                if k == fidx {
                                    elems.push(new_fval.clone());
                                } else {
                                    elems.push(Expr::TupleField {
                                        expr: Box::new(Expr::Var(layout.clone())),
                                        index: k,
                                    });
                                }
                            }
                            out.push(Stmt::Assign {
                                name: layout.clone(),
                                value: Expr::TupleLit(elems),
                            });
                            idx += 1;
                            continue;
                        }
                    }
                    let lcanon = self.resolve_layout_canon(module.as_deref(), layout, *span)?;
                    if let Some(meta) = self
                        .layout_field_meta
                        .get(&(lcanon.clone(), field.clone()))
                        .cloned()
                    {
                        if meta.is_vec && index.is_none() {
                            return Err(InfimumDiagnostic::new(
                                "E061_LAYOUT_ARRAY_ACCESS",
                                "resolve",
                                format!(
                                    "Cannot assign directly to vec field '{layout}.{field}{}'",
                                    subfield
                                        .as_deref()
                                        .map(|s| format!(".{s}"))
                                        .unwrap_or_default()
                                ),
                                *span,
                                format!(
                                    "Use '{layout}.{field}.push(v)', '{layout}.{field}.try_push(v)', '{layout}.{field}.pop()', '{layout}.{field}.clear()', '{layout}.{field}.swap_remove(i)', or '{layout}.{field}[i] = v'"
                                ),
                            ));
                        }
                    }
                    // Case B: Whole-struct store into layout (`World.hero = v;` or `World.flock[i] = s;`)
                    if subfield.is_none() && op.is_none() {
                        if let Some(meta) = self
                            .layout_field_meta
                            .get(&(lcanon.clone(), field.clone()))
                            .cloned()
                        {
                            if let Some(sname) = meta.struct_type {
                                let sdef = self.structs.get(&sname).cloned().ok_or_else(|| {
                                    InfimumDiagnostic::new(
                                        "E061_UNKNOWN_STRUCT",
                                        "layout",
                                        format!("Unknown struct '{sname}'"),
                                        *span,
                                        "Declare the struct before using it",
                                    )
                                })?;
                                let rhs = self.lower_expr(value, locals)?;
                                let sv_tmp = format!("__ifm_sv_{}", self.addr_counter);
                                self.addr_counter += 1;
                                out.push(Stmt::Let {
                                    name: sv_tmp.clone(),
                                    mutable: false,
                                    ty: Some(self.struct_tuple_type(&sdef)),
                                    value: rhs,
                                });
                                let base_addr_var = if let Some(idx_raw) = index {
                                    let idx_e = self.lower_expr(idx_raw, locals)?;
                                    let (data_base, safe_idx) = if meta.is_vec {
                                        (
                                            meta.offset + 1,
                                            Expr::BoundsCheck {
                                                index: Box::new(idx_e),
                                                len: Box::new(Expr::MemLoad {
                                                    index: Box::new(Expr::IntLit(meta.offset)),
                                                    inv: Some((0, meta.count)),
                                                    fixed_ty: false,
                                                    region: meta.region_id,
                                                }),
                                                inclusive_hi: false,
                                            },
                                        )
                                    } else {
                                        (
                                            meta.offset,
                                            self.inline_clamp_nonneg(idx_e, (meta.count - 1).max(0)),
                                        )
                                    };
                                    let base_expr = Expr::Binary {
                                        op: BinOp::Add,
                                        lhs: Box::new(Expr::IntLit(data_base)),
                                        rhs: Box::new(Expr::Binary {
                                            op: BinOp::Mul,
                                            lhs: Box::new(safe_idx),
                                            rhs: Box::new(Expr::IntLit(meta.stride)),
                                        }),
                                    };
                                    let bvar = format!("__ifm_saddr_{}", self.addr_counter);
                                    self.addr_counter += 1;
                                    out.push(Stmt::Let {
                                        name: bvar.clone(),
                                        mutable: false,
                                        ty: Some(Type::I64),
                                        value: base_expr,
                                    });
                                    Some(bvar)
                                } else {
                                    None
                                };
                                for (k, fname) in sdef.field_names.iter().enumerate() {
                                    let foff = sdef.fields[fname];
                                    let f_addr = if let Some(ref bvar) = base_addr_var {
                                        if foff == 0 {
                                            Expr::Var(bvar.clone())
                                        } else {
                                            Expr::Binary {
                                                op: BinOp::Add,
                                                lhs: Box::new(Expr::Var(bvar.clone())),
                                                rhs: Box::new(Expr::IntLit(foff)),
                                            }
                                        }
                                    } else {
                                        Expr::IntLit(meta.offset + foff)
                                    };
                                    let fval = Box::new(Expr::TupleField {
                                        expr: Box::new(Expr::Var(sv_tmp.clone())),
                                        index: k,
                                    });
                                    let finv = sdef.field_invs.get(fname).copied();
                                    if sdef.field_dec64.contains(fname) {
                                        out.push(Stmt::Expr(Expr::MemStore64 {
                                            index: Box::new(f_addr),
                                            value: fval,
                                            inv: finv,
                                            region: meta.data_region_id,
                                        }));
                                    } else {
                                        out.push(Stmt::Expr(Expr::MemStore {
                                            index: Box::new(f_addr),
                                            value: fval,
                                            inv: finv,
                                            fixed_ty: sdef.field_fixed.contains(fname),
                                            region: meta.data_region_id,
                                        }));
                                    }
                                }
                                idx += 1;
                                continue;
                            }
                        }
                    }
                    let field_meta = self
                        .layout_field_meta
                        .get(&(lcanon.clone(), field.clone()))
                        .cloned();
                    let field_is_byte = field_meta.as_ref().is_some_and(|m| m.is_byte);
                    let field_region = field_meta
                        .as_ref()
                        .map(|m| m.data_region_id)
                        .unwrap_or(0);
                    let addr_expr = self.lower_layout_addr_expr(
                        &lcanon,
                        field,
                        index.as_ref(),
                        subfield.as_deref(),
                        locals,
                        *span,
                    )?;
                    let field_inv = self.lookup_layout_inv(&lcanon, field, subfield.as_deref());
                    let field_fixed = self.lookup_layout_fixed(&lcanon, field, subfield.as_deref());
                    let field_dec64 = self.lookup_layout_dec64(&lcanon, field, subfield.as_deref());
                    let rhs = self.lower_expr(value, locals)?;
                    let mk_load = |addr: Expr| -> Expr {
                        if field_is_byte {
                            Expr::ByteLoad {
                                index: Box::new(addr),
                                region: field_region,
                            }
                        } else if field_dec64 {
                            Expr::MemLoad64 {
                                index: Box::new(addr),
                                inv: field_inv,
                                region: field_region,
                            }
                        } else {
                            Expr::MemLoad {
                                index: Box::new(addr),
                                inv: field_inv,
                                fixed_ty: field_fixed,
                                region: field_region,
                            }
                        }
                    };
                    let mk_store = |addr: Expr, val: Expr| -> Expr {
                        if field_is_byte {
                            Expr::ByteStore {
                                index: Box::new(addr),
                                value: Box::new(val),
                                region: field_region,
                            }
                        } else if field_dec64 {
                            Expr::MemStore64 {
                                index: Box::new(addr),
                                value: Box::new(val),
                                inv: field_inv,
                                region: field_region,
                            }
                        } else {
                            Expr::MemStore {
                                index: Box::new(addr),
                                value: Box::new(val),
                                inv: field_inv,
                                fixed_ty: field_fixed,
                                region: field_region,
                            }
                        }
                    };
                    match op {
                        None => {
                            out.push(Stmt::Expr(mk_store(addr_expr, rhs)));
                        }
                        Some(binop) => {
                            if index.is_some() {
                                let tmp = format!("__ifm_laddr_{}", self.addr_counter);
                                self.addr_counter += 1;
                                out.push(Stmt::Let {
                                    name: tmp.clone(),
                                    mutable: false,
                                    ty: Some(Type::I64),
                                    value: addr_expr,
                                });
                                let final_val = Expr::Binary {
                                    op: *binop,
                                    lhs: Box::new(mk_load(Expr::Var(tmp.clone()))),
                                    rhs: Box::new(rhs),
                                };
                                out.push(Stmt::Expr(mk_store(Expr::Var(tmp), final_val)));
                            } else {
                                let final_val = Expr::Binary {
                                    op: *binop,
                                    lhs: Box::new(mk_load(addr_expr.clone())),
                                    rhs: Box::new(rhs),
                                };
                                out.push(Stmt::Expr(mk_store(addr_expr, final_val)));
                            }
                        }
                    }
                }
                RawStmt::SliceStore(ss) => {
                    let RawSliceStore {
                        base,
                        index,
                        subfield,
                        op,
                        value,
                        span,
                    } = ss.as_ref();
                    let smeta = self.infer_raw_expr_slice(base).ok_or_else(|| {
                        InfimumDiagnostic::new(
                            "E060_TYPE_MISMATCH",
                            "parse",
                            "Cannot index-assign into non-slice expression",
                            *span,
                            "Index assignment 's[i] = val' requires a slice value of type '[T]'",
                        )
                    })?;
                    if smeta.is_str {
                        return Err(InfimumDiagnostic::new(
                            "E060_TYPE_MISMATCH",
                            "parse",
                            "Cannot mutate read-only 'str' through index assignment",
                            *span,
                            "Copy the bytes into a mutable 'vec<u8>[N]' or '[u8]' buffer to modify them",
                        ));
                    }
                    let base_e = self.lower_expr(base, locals)?;
                    let idx_e = self.lower_expr(index, locals)?;
                    let sb_var = format!("__ifm_sb_{}", self.addr_counter);
                    self.addr_counter += 1;
                    let si_var = format!("__ifm_si_{}", self.addr_counter);
                    self.addr_counter += 1;
                    out.push(Stmt::Let {
                        name: sb_var.clone(),
                        mutable: false,
                        ty: Some(smeta.binding_ty()),
                        value: base_e,
                    });
                    out.push(Stmt::Let {
                        name: si_var.clone(),
                        mutable: false,
                        ty: Some(Type::I64),
                        value: Expr::BoundsCheck {
                            index: Box::new(idx_e),
                            len: Box::new(Expr::SliceLen(Box::new(Expr::Var(sb_var.clone())))),
                            inclusive_hi: false,
                        },
                    });
                    let elem_offset = if smeta.stride == 1 {
                        Expr::Var(si_var)
                    } else {
                        Expr::Binary {
                            op: BinOp::Mul,
                            lhs: Box::new(Expr::Var(si_var)),
                            rhs: Box::new(Expr::IntLit(smeta.stride)),
                        }
                    };
                    let elem_addr = Expr::Binary {
                        op: BinOp::Add,
                        lhs: Box::new(Expr::SlicePtr(Box::new(Expr::Var(sb_var)))),
                        rhs: Box::new(elem_offset),
                    };

                    if let Some(sf) = subfield {
                        let scanon = smeta.struct_canon.as_ref().ok_or_else(|| {
                            InfimumDiagnostic::new(
                                "E063_UNKNOWN_FIELD",
                                "parse",
                                format!("Cannot access subfield '.{sf}' on scalar slice element"),
                                *span,
                                "Use 's[i] = val' for scalar slices '[i64]' / '[fixed]'",
                            )
                        })?;
                        let sdef = self.structs.get(scanon).cloned().ok_or_else(|| {
                            InfimumDiagnostic::new(
                                "E061_UNKNOWN_STRUCT",
                                "parse",
                                format!("Unknown struct '{scanon}'"),
                                *span,
                                "Declare the struct before using it",
                            )
                        })?;
                        let foff = *sdef.fields.get(sf).ok_or_else(|| {
                            InfimumDiagnostic::new(
                                "E063_UNKNOWN_FIELD",
                                "parse",
                                format!("Struct '{scanon}' has no field '{sf}'"),
                                *span,
                                format!("Available fields: {}", sdef.field_names.join(", ")),
                            )
                        })?;
                        let finv = sdef.field_invs.get(sf).copied();
                        let ffixed = sdef.field_fixed.contains(sf);
                        let fdec64 = sdef.field_dec64.contains(sf);
                        let addr_var = format!("__ifm_sa_{}", self.addr_counter);
                        self.addr_counter += 1;
                        let faddr = if foff == 0 {
                            elem_addr
                        } else {
                            Expr::Binary {
                                op: BinOp::Add,
                                lhs: Box::new(elem_addr),
                                rhs: Box::new(Expr::IntLit(foff)),
                            }
                        };
                        out.push(Stmt::Let {
                            name: addr_var.clone(),
                            mutable: false,
                            ty: Some(Type::I64),
                            value: faddr,
                        });
                        let rhs = self.lower_expr(value, locals)?;
                        let final_val = match op {
                            None => rhs,
                            Some(binop) => Expr::Binary {
                                op: *binop,
                                lhs: Box::new(if fdec64 {
                                    Expr::MemLoad64 {
                                        index: Box::new(Expr::Var(addr_var.clone())),
                                        inv: finv,
                                        region: crate::ast::REGION_SLICE_DATA,
                                    }
                                } else {
                                    Expr::MemLoad {
                                        index: Box::new(Expr::Var(addr_var.clone())),
                                        inv: finv,
                                        fixed_ty: ffixed,
                                        region: crate::ast::REGION_SLICE_DATA,
                                    }
                                }),
                                rhs: Box::new(rhs),
                            },
                        };
                        if fdec64 {
                            out.push(Stmt::Expr(Expr::MemStore64 {
                                index: Box::new(Expr::Var(addr_var)),
                                value: Box::new(final_val),
                                inv: finv,
                                region: crate::ast::REGION_SLICE_DATA,
                            }));
                        } else {
                            out.push(Stmt::Expr(Expr::MemStore {
                                index: Box::new(Expr::Var(addr_var)),
                                value: Box::new(final_val),
                                inv: finv,
                                fixed_ty: ffixed,
                                region: crate::ast::REGION_SLICE_DATA,
                            }));
                        }
                    } else if let Some(ref scanon) = smeta.struct_canon {
                        if op.is_some() {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "parse",
                                "Compound assignment (+=, -=, ...) is not supported on whole struct elements",
                                *span,
                                "Assign a whole struct with '=' or mutate an individual field like 's[i].hp += 1'",
                            ));
                        }
                        let sdef = self.structs.get(scanon).cloned().ok_or_else(|| {
                            InfimumDiagnostic::new(
                                "E061_UNKNOWN_STRUCT",
                                "parse",
                                format!("Unknown struct '{scanon}'"),
                                *span,
                                "Declare the struct before using it",
                            )
                        })?;
                        let rhs = self.lower_expr(value, locals)?;
                        out.extend(self.emit_store_struct_at(
                            elem_addr,
                            rhs,
                            &sdef,
                            crate::ast::REGION_SLICE_DATA,
                        ));
                    } else {
                        let addr_var = format!("__ifm_sa_{}", self.addr_counter);
                        self.addr_counter += 1;
                        out.push(Stmt::Let {
                            name: addr_var.clone(),
                            mutable: false,
                            ty: Some(Type::I64),
                            value: elem_addr,
                        });
                        let rhs = self.lower_expr(value, locals)?;
                        let final_val = match op {
                            None => rhs,
                            Some(binop) => Expr::Binary {
                                op: *binop,
                                lhs: Box::new(if smeta.is_byte {
                                    Expr::ByteLoad {
                                        index: Box::new(Expr::Var(addr_var.clone())),
                                        region: crate::ast::REGION_SLICE_DATA,
                                    }
                                } else if smeta.is_dec64 {
                                    Expr::MemLoad64 {
                                        index: Box::new(Expr::Var(addr_var.clone())),
                                        inv: None,
                                        region: crate::ast::REGION_SLICE_DATA,
                                    }
                                } else {
                                    Expr::MemLoad {
                                        index: Box::new(Expr::Var(addr_var.clone())),
                                        inv: None,
                                        fixed_ty: smeta.is_fixed,
                                        region: crate::ast::REGION_SLICE_DATA,
                                    }
                                }),
                                rhs: Box::new(rhs),
                            },
                        };
                        out.push(Stmt::Expr(if smeta.is_byte {
                            Expr::ByteStore {
                                index: Box::new(Expr::Var(addr_var)),
                                value: Box::new(final_val),
                                region: crate::ast::REGION_SLICE_DATA,
                            }
                        } else if smeta.is_dec64 {
                            Expr::MemStore64 {
                                index: Box::new(Expr::Var(addr_var)),
                                value: Box::new(final_val),
                                inv: None,
                                region: crate::ast::REGION_SLICE_DATA,
                            }
                        } else {
                            Expr::MemStore {
                                index: Box::new(Expr::Var(addr_var)),
                                value: Box::new(final_val),
                                inv: None,
                                fixed_ty: smeta.is_fixed,
                                region: crate::ast::REGION_SLICE_DATA,
                            }
                        }));
                    }
                }
                RawStmt::While {
                    cond,
                    max_iters,
                    body,
                    span,
                } => {
                    let max_val = self.eval_const_i64(max_iters, *span, "'while ... max' bound")?;
                    if max_val <= 0 || max_val > u32::MAX as i64 {
                        return Err(InfimumDiagnostic::new(
                            "E017_INVALID_LOOP_BOUND",
                            "parse",
                            format!("Loop bound 'max {max_val}' must be in range 1..={}", u32::MAX),
                            *span,
                            "Provide a positive 32-bit compile-time iteration bound after 'max'",
                        ));
                    }
                    let (has_brk, has_cont) = stmts_have_loop_ctrl(body);
                    let lid = self.loop_counter;
                    self.loop_counter += 1;
                    let brk_var = if has_brk {
                        let v = format!("__ifm_brk_{lid}");
                        out.push(Stmt::Let {
                            name: v.clone(),
                            mutable: true,
                            ty: Some(Type::Bool),
                            value: Expr::BoolLit(false),
                        });
                        Some(v)
                    } else {
                        None
                    };
                    let cont_var = if has_cont {
                        Some(format!("__ifm_cont_{lid}"))
                    } else {
                        None
                    };

                    let orig_c = self.lower_expr(cond, locals)?;
                    let c = match &brk_var {
                        Some(bv) => Expr::Binary {
                            op: BinOp::And,
                            lhs: Box::new(Expr::Unary {
                                op: UnaryOp::Not,
                                expr: Box::new(Expr::Var(bv.clone())),
                            }),
                            rhs: Box::new(orig_c),
                        },
                        None => orig_c,
                    };

                    locals.push(BTreeSet::new());
                    let mut b = Vec::new();
                    if let Some(cv) = &cont_var {
                        b.push(Stmt::Let {
                            name: cv.clone(),
                            mutable: true,
                            ty: Some(Type::Bool),
                            value: Expr::BoolLit(false),
                        });
                    }
                    self.loop_stack.push(LoopCtrlCtx {
                        brk_var: brk_var.clone(),
                        cont_var: cont_var.clone(),
                    });
                    b.extend(self.lower_stmts(body, locals)?);
                    self.loop_stack.pop();
                    locals.pop();

                    out.push(Stmt::While {
                        cond: c,
                        max_iters: max_val as u32,
                        body: b,
                    });
                }
                RawStmt::For {
                    var,
                    start,
                    end,
                    inclusive,
                    max_iters,
                    body,
                    span,
                } => {
                    let max_val: i64 = match max_iters {
                        Some(m_expr) => {
                            let mv = self.eval_const_i64(m_expr, *span, "'for ... max' bound")?;
                            if mv <= 0 || mv > u32::MAX as i64 {
                                return Err(InfimumDiagnostic::new(
                                    "E017_INVALID_LOOP_BOUND",
                                    "parse",
                                    format!("Loop bound 'max {mv}' must be in range 1..={}", u32::MAX),
                                    *span,
                                    "Provide a positive 32-bit compile-time iteration bound after 'max'",
                                ));
                            }
                            mv
                        }
                        None => {
                            let s_const = self.eval_const_i64(start, *span, "'for' range start");
                            let e_const = self.eval_const_i64(end, *span, "'for' range end");
                            match (s_const, e_const) {
                                (Ok(sv), Ok(ev)) => {
                                    let diff = ev.saturating_sub(sv) + if *inclusive { 1 } else { 0 };
                                    if diff > u32::MAX as i64 {
                                        return Err(InfimumDiagnostic::new(
                                            "E017_INVALID_LOOP_BOUND",
                                            "parse",
                                            format!("'for' range length ({diff}) exceeds u32::MAX"),
                                            *span,
                                            "Use a smaller static range or an explicit 'max N'",
                                        ));
                                    }
                                    diff.max(1)
                                }
                                _ => {
                                    return Err(InfimumDiagnostic::new(
                                        "E017_INVALID_LOOP_BOUND",
                                        "parse",
                                        "'for' loop with non-constant bounds requires an explicit 'max N'",
                                        *span,
                                        "Add a static upper bound: e.g. 'for i in 0..count max 128 { ... }'",
                                    ));
                                }
                            }
                        }
                    };

                    let lid = self.loop_counter;
                    self.loop_counter += 1;
                    let start_var = format!("__ifm_fstart_{lid}");
                    let end_var = format!("__ifm_fend_{lid}");
                    let start_expr = self.lower_expr(start, locals)?;
                    let end_expr = self.lower_expr(end, locals)?;

                    let (has_brk, has_cont) = stmts_have_loop_ctrl(body);
                    let mut scope_stmts = Vec::new();
                    let brk_var = if has_brk {
                        let v = format!("__ifm_brk_{lid}");
                        scope_stmts.push(Stmt::Let {
                            name: v.clone(),
                            mutable: true,
                            ty: Some(Type::Bool),
                            value: Expr::BoolLit(false),
                        });
                        Some(v)
                    } else {
                        None
                    };
                    let cont_var = if has_cont {
                        Some(format!("__ifm_cont_{lid}"))
                    } else {
                        None
                    };

                    scope_stmts.push(Stmt::Let {
                        name: start_var.clone(),
                        mutable: false,
                        ty: Some(Type::I64),
                        value: start_expr,
                    });
                    scope_stmts.push(Stmt::Let {
                        name: var.clone(),
                        mutable: true,
                        ty: Some(Type::I64),
                        value: Expr::Var(start_var.clone()),
                    });
                    scope_stmts.push(Stmt::Let {
                        name: end_var.clone(),
                        mutable: false,
                        ty: Some(Type::I64),
                        value: end_expr,
                    });

                    let cmp_op = if *inclusive { BinOp::Le } else { BinOp::Lt };
                    let range_cond = Expr::Binary {
                        op: BinOp::And,
                        lhs: Box::new(Expr::Binary {
                            op: BinOp::Ge,
                            lhs: Box::new(Expr::Var(var.clone())),
                            rhs: Box::new(Expr::Var(start_var)),
                        }),
                        rhs: Box::new(Expr::Binary {
                            op: cmp_op,
                            lhs: Box::new(Expr::Var(var.clone())),
                            rhs: Box::new(Expr::Var(end_var)),
                        }),
                    };
                    let while_cond = match &brk_var {
                        Some(bv) => Expr::Binary {
                            op: BinOp::And,
                            lhs: Box::new(Expr::Unary {
                                op: UnaryOp::Not,
                                expr: Box::new(Expr::Var(bv.clone())),
                            }),
                            rhs: Box::new(range_cond),
                        },
                        None => range_cond,
                    };

                    locals.push(BTreeSet::new());
                    if let Some(top) = locals.last_mut() {
                        top.insert(var.clone());
                    }
                    let mut b = Vec::new();
                    if let Some(cv) = &cont_var {
                        b.push(Stmt::Let {
                            name: cv.clone(),
                            mutable: true,
                            ty: Some(Type::Bool),
                            value: Expr::BoolLit(false),
                        });
                    }
                    self.loop_stack.push(LoopCtrlCtx {
                        brk_var: brk_var.clone(),
                        cont_var: cont_var.clone(),
                    });
                    b.extend(self.lower_stmts(body, locals)?);
                    self.loop_stack.pop();
                    locals.pop();

                    let inc_stmt = Stmt::Assign {
                        name: var.clone(),
                        value: Expr::Binary {
                            op: BinOp::Add,
                            lhs: Box::new(Expr::Var(var.clone())),
                            rhs: Box::new(Expr::IntLit(1)),
                        },
                    };
                    match &brk_var {
                        Some(bv) => {
                            b.push(Stmt::Expr(Expr::If {
                                cond: Box::new(Expr::Unary {
                                    op: UnaryOp::Not,
                                    expr: Box::new(Expr::Var(bv.clone())),
                                }),
                                then_branch: Box::new(Expr::Block {
                                    stmts: vec![inc_stmt],
                                    tail: Box::new(Expr::UnitLit),
                                }),
                                else_branch: Box::new(Expr::UnitLit),
                            }));
                        }
                        None => b.push(inc_stmt),
                    }

                    scope_stmts.push(Stmt::While {
                        cond: while_cond,
                        max_iters: max_val as u32,
                        body: b,
                    });
                    out.push(Stmt::Expr(Expr::Block {
                        stmts: scope_stmts,
                        tail: Box::new(Expr::UnitLit),
                    }));
                }
                RawStmt::Break(span) => {
                    let Some(ctx) = self.loop_stack.last() else {
                        return Err(InfimumDiagnostic::new(
                            "E067_BREAK_OUTSIDE_LOOP",
                            "resolve",
                            "'break' can only be used inside a 'while' or 'for' loop",
                            *span,
                            "Move 'break' inside an enclosing loop body",
                        ));
                    };
                    if let Some(bv) = &ctx.brk_var {
                        out.push(Stmt::Assign {
                            name: bv.clone(),
                            value: Expr::BoolLit(true),
                        });
                    }
                }
                RawStmt::Continue(span) => {
                    let Some(ctx) = self.loop_stack.last() else {
                        return Err(InfimumDiagnostic::new(
                            "E067_CONTINUE_OUTSIDE_LOOP",
                            "resolve",
                            "'continue' can only be used inside a 'while' or 'for' loop",
                            *span,
                            "Move 'continue' inside an enclosing loop body",
                        ));
                    };
                    if let Some(cv) = &ctx.cont_var {
                        out.push(Stmt::Assign {
                            name: cv.clone(),
                            value: Expr::BoolLit(true),
                        });
                    }
                }
                RawStmt::Expr(e) => {
                    out.push(Stmt::Expr(self.lower_expr(e, locals)?));
                }
            }

            // If this statement may trigger break/continue and more statements follow, guard the remainder
            let (sb, sc) = stmt_has_loop_ctrl(s);
            if (sb || sc) && idx + 1 < stmts.len() {
                if let Some(guard) = self.active_loop_guard() {
                    let rest = self.lower_stmts(&stmts[idx + 1..], locals)?;
                    out.push(Stmt::Expr(Expr::If {
                        cond: Box::new(guard),
                        then_branch: Box::new(Expr::Block {
                            stmts: rest,
                            tail: Box::new(Expr::UnitLit),
                        }),
                        else_branch: Box::new(Expr::UnitLit),
                    }));
                    break;
                }
            }
            idx += 1;
        }
        Ok(out)
    }

    pub(super) fn lower_expr(
        &mut self,
        expr: &RawExpr,
        locals: &mut Vec<BTreeSet<String>>,
    ) -> Result<Expr, InfimumDiagnostic> {
        match expr {
            RawExpr::IntLit(v) => Ok(Expr::IntLit(*v)),
            RawExpr::FixedLit(v) => Ok(Expr::FixedLit(*v)),
            RawExpr::DecLit(v) => Ok(Expr::DecLit(*v)),
            RawExpr::BoolLit(b) => Ok(Expr::BoolLit(*b)),
            RawExpr::StrLit(s) => Ok(Expr::StrLit(s.clone())),
            RawExpr::UnitLit => Ok(Expr::UnitLit),
            RawExpr::Var(name) => {
                if !Self::is_shadowed(locals, name) {
                    if let Some(sub) = self.forma_subst.get(name) {
                        return Ok(sub.clone());
                    }
                    if let Some(sym) = self.lookup_const_sym(None, name, Span::zero())? {
                        if let Some(cdef) = self.consts.get(&sym.canonical_name) {
                            return Ok(match cdef.value {
                                ConstValue::Int(v) => Expr::IntLit(v),
                                ConstValue::Fixed(v) => Expr::FixedLit(v),
                                ConstValue::Dec64(v) => Expr::DecLit(v),
                                ConstValue::Bool(b) => Expr::BoolLit(b),
                            });
                        }
                    }
                }
                Ok(Expr::Var(name.clone()))
            }
            RawExpr::Path { segs, span } => {
                let v = self.resolve_path_const(segs, *span)?;
                Ok(match v {
                    ConstValue::Int(n) => Expr::IntLit(n),
                    ConstValue::Fixed(n) => Expr::FixedLit(n),
                    ConstValue::Dec64(n) => Expr::DecLit(n),
                    ConstValue::Bool(b) => Expr::BoolLit(b),
                })
            }
            RawExpr::LayoutLoad(ll) => {
                let RawLayoutLoad {
                    module,
                    layout,
                    field,
                    index,
                    subfield,
                    span,
                } = ll.as_ref();
                // Case A: Local value-struct or slice property read (`v.x`, `s.len`, `s.ptr`)
                if module.is_none() && index.is_none() && subfield.is_none() {
                    if self.lookup_slice_var(layout).is_some() {
                        return match field.as_str() {
                            "len" => Ok(Expr::SliceLen(Box::new(Expr::Var(layout.clone())))),
                            "ptr" => Ok(Expr::SlicePtr(Box::new(Expr::Var(layout.clone())))),
                            _ => Err(InfimumDiagnostic::new(
                                "E063_UNKNOWN_FIELD",
                                "parse",
                                format!("Slice '{layout}' has no property '.{field}'"),
                                *span,
                                "Supported slice properties are '.len' and '.ptr'",
                            )),
                        };
                    }
                    if let Some(sname) = self.lookup_struct_var(layout) {
                        let sdef = self.structs.get(&sname).ok_or_else(|| {
                            InfimumDiagnostic::new(
                                "E061_UNKNOWN_STRUCT",
                                "parse",
                                format!("Unknown struct '{sname}'"),
                                *span,
                                "Declare the struct before using it",
                            )
                        })?;
                        let fidx = sdef
                            .field_names
                            .iter()
                            .position(|n| n == field)
                            .ok_or_else(|| {
                                InfimumDiagnostic::new(
                                    "E063_UNKNOWN_FIELD",
                                    "parse",
                                    format!("Struct '{sname}' has no field '{field}'"),
                                    *span,
                                    format!(
                                        "Available fields on '{sname}': {}",
                                        sdef.field_names.join(", ")
                                    ),
                                )
                            })?;
                        return Ok(Expr::TupleField {
                            expr: Box::new(Expr::Var(layout.clone())),
                            index: fidx,
                        });
                    }
                }
                let lcanon = self.resolve_layout_canon(module.as_deref(), layout, *span)?;
                // Case A2: `vec<T>[CAP]` properties (`L.v.len`, `L.v.cap`)
                if index.is_none() {
                    if let Some(sf) = subfield.as_deref() {
                        if let Some(meta) = self
                            .layout_field_meta
                            .get(&(lcanon.clone(), field.clone()))
                            .cloned()
                        {
                            if meta.is_vec {
                                return match sf {
                                    "len" => Ok(Expr::MemLoad {
                                        index: Box::new(Expr::IntLit(meta.offset)),
                                        inv: Some((0, meta.count)),
                                        fixed_ty: false,
                                        region: meta.region_id,
                                    }),
                                    "cap" => Ok(Expr::IntLit(meta.count)),
                                    _ => Err(InfimumDiagnostic::new(
                                        "E063_UNKNOWN_FIELD",
                                        "parse",
                                        format!("Vec field '{layout}.{field}' has no property '.{sf}'"),
                                        *span,
                                        "Supported vec properties are '.len' and '.cap' (or call .as_slice(), .push(), .try_push(), .pop(), .clear(), .swap_remove())",
                                    )),
                                };
                            }
                        }
                    }
                }
                // Case B: Whole-struct load from layout (`let h = World.hero;` or `let s = World.flock[i];`)
                if subfield.is_none() {
                    if let Some(meta) = self
                        .layout_field_meta
                        .get(&(lcanon.clone(), field.clone()))
                        .cloned()
                    {
                        if let Some(sname) = meta.struct_type {
                            let sdef = self.structs.get(&sname).cloned().ok_or_else(|| {
                                InfimumDiagnostic::new(
                                    "E061_UNKNOWN_STRUCT",
                                    "layout",
                                    format!("Unknown struct '{sname}'"),
                                    *span,
                                    "Declare the struct before using it",
                                )
                            })?;
                            if let Some(idx_raw) = index {
                                let idx_e = self.lower_expr(idx_raw, locals)?;
                                let (data_base, safe_idx) = if meta.is_vec {
                                    (
                                        meta.offset + 1,
                                        Expr::BoundsCheck {
                                            index: Box::new(idx_e),
                                            len: Box::new(Expr::MemLoad {
                                                index: Box::new(Expr::IntLit(meta.offset)),
                                                inv: Some((0, meta.count)),
                                                fixed_ty: false,
                                                region: meta.region_id,
                                            }),
                                            inclusive_hi: false,
                                        },
                                    )
                                } else {
                                    (
                                        meta.offset,
                                        self.inline_clamp_nonneg(idx_e, (meta.count - 1).max(0)),
                                    )
                                };
                                let base_expr = Expr::Binary {
                                    op: BinOp::Add,
                                    lhs: Box::new(Expr::IntLit(data_base)),
                                    rhs: Box::new(Expr::Binary {
                                        op: BinOp::Mul,
                                        lhs: Box::new(safe_idx),
                                        rhs: Box::new(Expr::IntLit(meta.stride)),
                                    }),
                                };
                                let bvar = format!("__ifm_sladdr_{}", self.addr_counter);
                                self.addr_counter += 1;
                                let mut loads = Vec::with_capacity(sdef.field_names.len());
                                for fname in &sdef.field_names {
                                    let foff = sdef.fields[fname];
                                    let f_addr = if foff == 0 {
                                        Expr::Var(bvar.clone())
                                    } else {
                                        Expr::Binary {
                                            op: BinOp::Add,
                                            lhs: Box::new(Expr::Var(bvar.clone())),
                                            rhs: Box::new(Expr::IntLit(foff)),
                                        }
                                    };
                                    let finv = sdef.field_invs.get(fname).copied();
                                    if sdef.field_dec64.contains(fname) {
                                        loads.push(Expr::MemLoad64 {
                                            index: Box::new(f_addr),
                                            inv: finv,
                                            region: meta.data_region_id,
                                        });
                                    } else {
                                        loads.push(Expr::MemLoad {
                                            index: Box::new(f_addr),
                                            inv: finv,
                                            fixed_ty: sdef.field_fixed.contains(fname),
                                            region: meta.data_region_id,
                                        });
                                    }
                                }
                                return Ok(Expr::Block {
                                    stmts: vec![Stmt::Let {
                                        name: bvar,
                                        mutable: false,
                                        ty: Some(Type::I64),
                                        value: base_expr,
                                    }],
                                    tail: Box::new(Expr::TupleLit(loads)),
                                });
                            } else {
                                let mut loads = Vec::with_capacity(sdef.field_names.len());
                                for fname in &sdef.field_names {
                                    let foff = sdef.fields[fname];
                                    let finv = sdef.field_invs.get(fname).copied();
                                    if sdef.field_dec64.contains(fname) {
                                        loads.push(Expr::MemLoad64 {
                                            index: Box::new(Expr::IntLit(meta.offset + foff)),
                                            inv: finv,
                                            region: meta.data_region_id,
                                        });
                                    } else {
                                        loads.push(Expr::MemLoad {
                                            index: Box::new(Expr::IntLit(meta.offset + foff)),
                                            inv: finv,
                                            fixed_ty: sdef.field_fixed.contains(fname),
                                            region: meta.data_region_id,
                                        });
                                    }
                                }
                                return Ok(Expr::TupleLit(loads));
                            }
                        }
                    }
                }
                let field_meta = self
                    .layout_field_meta
                    .get(&(lcanon.clone(), field.clone()))
                    .cloned();
                let field_is_byte = field_meta.as_ref().is_some_and(|m| m.is_byte);
                let field_region = field_meta
                    .as_ref()
                    .map(|m| m.data_region_id)
                    .unwrap_or(0);
                let addr_expr = self.lower_layout_addr_expr(
                    &lcanon,
                    field,
                    index.as_deref(),
                    subfield.as_deref(),
                    locals,
                    *span,
                )?;
                if field_is_byte {
                    return Ok(Expr::ByteLoad {
                        index: Box::new(addr_expr),
                        region: field_region,
                    });
                }
                let field_inv = self.lookup_layout_inv(&lcanon, field, subfield.as_deref());
                let field_fixed = self.lookup_layout_fixed(&lcanon, field, subfield.as_deref());
                let field_dec64 = self.lookup_layout_dec64(&lcanon, field, subfield.as_deref());
                if field_dec64 {
                    Ok(Expr::MemLoad64 {
                        index: Box::new(addr_expr),
                        inv: field_inv,
                        region: field_region,
                    })
                } else {
                    Ok(Expr::MemLoad {
                        index: Box::new(addr_expr),
                        inv: field_inv,
                        fixed_ty: field_fixed,
                        region: field_region,
                    })
                }
            }
            RawExpr::Unary { op, expr: inner } => Ok(Expr::Unary {
                op: *op,
                expr: Box::new(self.lower_expr(inner, locals)?),
            }),
            RawExpr::Binary { op, lhs, rhs } => Ok(Expr::Binary {
                op: *op,
                lhs: Box::new(self.lower_expr(lhs, locals)?),
                rhs: Box::new(self.lower_expr(rhs, locals)?),
            }),
            RawExpr::If {
                cond,
                then_branch,
                else_branch,
            } => {
                // Flatten `if ... else if ... else ...` iteratively so long chains never overflow the stack
                let mut branches: Vec<(Expr, Expr)> = Vec::new();
                let mut cur_cond = cond.as_ref();
                let mut cur_then = then_branch.as_ref();
                let mut cur_else = else_branch.as_ref();
                loop {
                    let lc = self.lower_expr(cur_cond, locals)?;
                    let lt = self.lower_expr(cur_then, locals)?;
                    branches.push((lc, lt));
                    if let RawExpr::If {
                        cond: nc,
                        then_branch: nt,
                        else_branch: ne,
                    } = cur_else
                    {
                        cur_cond = nc.as_ref();
                        cur_then = nt.as_ref();
                        cur_else = ne.as_ref();
                    } else {
                        break;
                    }
                }
                let mut acc = self.lower_expr(cur_else, locals)?;
                for (lc, lt) in branches.into_iter().rev() {
                    acc = Expr::If {
                        cond: Box::new(lc),
                        then_branch: Box::new(lt),
                        else_branch: Box::new(acc),
                    };
                }
                Ok(acc)
            }
            RawExpr::Match {
                scrutinee,
                arms,
                span,
            } => self.desugar_match(scrutinee, arms, *span, locals),
            RawExpr::Call { target, args, span } => {
                if let TargetRef::Named(n) = target {
                    if args.len() == 1 && n == "byte_load" {
                        self.forbid_raw_mem("byte_load", *span)?;
                        return Ok(Expr::ByteLoad {
                            index: Box::new(self.lower_expr(&args[0], locals)?),
                            region: 0,
                        });
                    }
                    if args.len() == 2 && n == "byte_store" {
                        self.forbid_raw_mem("byte_store", *span)?;
                        return Ok(Expr::ByteStore {
                            index: Box::new(self.lower_expr(&args[0], locals)?),
                            value: Box::new(self.lower_expr(&args[1], locals)?),
                            region: 0,
                        });
                    }
                    if args.len() == 2
                        && (n == "slice_i64"
                            || n == "slice_fixed"
                            || n == "slice_dec64"
                            || n == "slice_u8")
                    {
                        let ptr_e = self.lower_expr(&args[0], locals)?;
                        let len_e = self.lower_expr(&args[1], locals)?;
                        let elem_ty = match n.as_str() {
                            "slice_fixed" => Type::Fixed,
                            "slice_dec64" => Type::Dec64,
                            "slice_u8" => Type::U8,
                            _ => Type::I64,
                        };
                        return Ok(Expr::SliceLit {
                            ptr: Box::new(ptr_e),
                            len: Box::new(len_e),
                            elem_ty,
                        });
                    }
                    if args.len() == 1 && n == "str_as_bytes" {
                        let s_e = self.lower_expr(&args[0], locals)?;
                        return Ok(Expr::StrToBytes(Box::new(s_e)));
                    }
                    if args.len() == 1 && n == "str_from_bytes" {
                        let b_e = self.lower_expr(&args[0], locals)?;
                        return Ok(Expr::StrFromBytes(Box::new(b_e)));
                    }
                    if args.len() == 1 && n == "dec64_from_cents" {
                        let cents_e = self.lower_expr(&args[0], locals)?;
                        return Ok(Expr::Unary {
                            op: UnaryOp::RawToDec64,
                            expr: Box::new(Expr::Binary {
                                op: BinOp::Mul,
                                lhs: Box::new(cents_e),
                                rhs: Box::new(Expr::IntLit(100)),
                            }),
                        });
                    }
                }
                if args.len() == 1 {
                    if let TargetRef::Named(n) = target {
                        let fixed_uop = match n.as_str() {
                            "fixed" => Some(UnaryOp::IntToFixed),
                            "fixed_to_int" => Some(UnaryOp::FixedToInt),
                            "fixed_raw" => Some(UnaryOp::FixedToRaw),
                            "fixed_from_raw" => Some(UnaryOp::RawToFixed),
                            "dec64" => Some(UnaryOp::IntToDec64),
                            "dec64_to_int" => Some(UnaryOp::Dec64ToInt),
                            "dec64_raw" => Some(UnaryOp::Dec64ToRaw),
                            "dec64_from_raw" => Some(UnaryOp::RawToDec64),
                            "u8" => Some(UnaryOp::ToU8),
                            _ => None,
                        };
                        if let Some(op) = fixed_uop {
                            let inner = self.lower_expr(&args[0], locals)?;
                            return Ok(Expr::Unary {
                                op,
                                expr: Box::new(inner),
                            });
                        }
                    }
                }
                if matches!(target, TargetRef::Named(n) if n == "ui_fmt")
                    && args.len() == 7
                {
                    if let RawExpr::StrLit(fmt_str) = &args[2] {
                        return self.desugar_ui_fmt(
                            fmt_str,
                            &args[0],
                            &args[1],
                            &args[3],
                            &args[4],
                            &args[5],
                            &args[6],
                            locals,
                        );
                    }
                }
                if matches!(target, TargetRef::Named(n) if n == "ui_fmt_centered")
                    && args.len() == 7
                {
                    if let RawExpr::StrLit(fmt_str) = &args[2] {
                        return self.desugar_ui_fmt_centered(
                            fmt_str,
                            &args[0],
                            &args[1],
                            &args[3],
                            &args[4],
                            &args[5],
                            &args[6],
                            locals,
                        );
                    }
                }
                if matches!(target, TargetRef::Named(n) if n == "ui_fmt_width")
                    && args.len() == 3
                {
                    if let RawExpr::StrLit(fmt_str) = &args[0] {
                        return self.desugar_ui_fmt_width(fmt_str, &args[1], &args[2], locals);
                    }
                }
                let mut largs = Vec::with_capacity(args.len());
                for a in args {
                    largs.push(self.lower_expr(a, locals)?);
                }
                let resolved_target = match target {
                    TargetRef::Named(fname) => {
                        if let Some(sym) = self.lookup_fn_sym(None, fname, *span)? {
                            TargetRef::Named(sym.canonical_name.clone())
                        } else if fname.starts_with("$forma_") || fname.starts_with("__forma_") {
                            TargetRef::Named(fname.clone())
                        } else if self.tables.len() > 1 {
                            let cur_file = &self.unit_labels[self.cur_uid];
                            return Err(InfimumDiagnostic::new(
                                "E022_UNKNOWN_FUNCTION",
                                "resolve",
                                format!(
                                    "{cur_file}: Unknown or unimported function '{fname}'"
                                ),
                                *span,
                                format!(
                                    "Declare 'fn {fname}(...)' in '{cur_file}' or import a 'pub fn {fname}' with 'use'"
                                ),
                            ));
                        } else {
                            TargetRef::Named(fname.clone())
                        }
                    }
                    other => other.clone(),
                };
                Ok(Expr::Call {
                    target: resolved_target,
                    args: largs,
                })
            }
            RawExpr::ModCall(mc) => {
                let RawModCall {
                    module,
                    func,
                    args,
                    span,
                } = mc.as_ref();
                let Some(sym) = self.lookup_fn_sym(Some(module), func, *span)? else {
                    if self.lookup_namespace(module).is_none() {
                        return Err(InfimumDiagnostic::new(
                            "E065_UNKNOWN_MOD_FN",
                            "resolve",
                            format!("Unknown module namespace '{module}' in '{module}::{func}'"),
                            *span,
                            format!("Import the module with 'use \"file.ifm\" as {module};'"),
                        ));
                    }
                    return Err(InfimumDiagnostic::new(
                        "E065_UNKNOWN_MOD_FN",
                        "resolve",
                        format!("Unknown function '{module}::{func}'"),
                        *span,
                        format!("Declare 'pub fn {func}(...)' in module '{module}'"),
                    ));
                };
                let target_name = sym.canonical_name.clone();
                let mut largs = Vec::with_capacity(args.len());
                for a in args {
                    largs.push(self.lower_expr(a, locals)?);
                }
                Ok(Expr::Call {
                    target: TargetRef::Named(target_name),
                    args: largs,
                })
            }
            RawExpr::Perform { effect, op, args } => {
                let mut largs = Vec::with_capacity(args.len());
                for a in args {
                    largs.push(self.lower_expr(a, locals)?);
                }
                Ok(Expr::Perform {
                    effect: effect.clone(),
                    op: op.clone(),
                    args: largs,
                })
            }
            RawExpr::MemLoad { index } => {
                self.forbid_raw_mem("mem_load", Span::zero())?;
                Ok(Expr::MemLoad {
                    index: Box::new(self.lower_expr(index, locals)?),
                    inv: None,
                    fixed_ty: false,
                    region: 0,
                })
            }
            RawExpr::MemStore { index, value } => {
                self.forbid_raw_mem("mem_store", Span::zero())?;
                Ok(Expr::MemStore {
                    index: Box::new(self.lower_expr(index, locals)?),
                    value: Box::new(self.lower_expr(value, locals)?),
                    inv: None,
                    fixed_ty: false,
                    region: 0,
                })
            }
            RawExpr::SecretWrap(inner) => {
                Ok(Expr::SecretWrap(Box::new(self.lower_expr(inner, locals)?)))
            }
            RawExpr::Reveal { domain, expr: inner } => Ok(Expr::Reveal {
                domain: domain.clone(),
                expr: Box::new(self.lower_expr(inner, locals)?),
            }),
            RawExpr::Block { stmts, tail } => {
                locals.push(BTreeSet::new());
                self.struct_vars.push(BTreeMap::new());
                self.slice_vars.push(BTreeMap::new());
                self.tagged_vars.push(BTreeMap::new());
                let lstmts = self.lower_stmts(stmts, locals)?;
                let ltail = self.lower_expr(tail, locals)?;
                self.tagged_vars.pop();
                self.slice_vars.pop();
                self.struct_vars.pop();
                locals.pop();
                if lstmts.is_empty() {
                    Ok(ltail)
                } else {
                    Ok(Expr::Block {
                        stmts: lstmts,
                        tail: Box::new(ltail),
                    })
                }
            }
            RawExpr::TupleLit(elems) => {
                let mut out = Vec::with_capacity(elems.len());
                for e in elems {
                    out.push(self.lower_expr(e, locals)?);
                }
                Ok(Expr::TupleLit(out))
            }
            RawExpr::TupleField { expr, index } => Ok(Expr::TupleField {
                expr: Box::new(self.lower_expr(expr, locals)?),
                index: *index,
            }),
            RawExpr::StructLit(sl) => {
                let RawStructLit {
                    module,
                    name,
                    fields,
                    span,
                } = sl.as_ref();
                let scanon = self.resolve_struct_canon(module.as_deref(), name, *span)?;
                let sdef = self.structs.get(&scanon).cloned().ok_or_else(|| {
                    InfimumDiagnostic::new(
                        "E061_UNKNOWN_STRUCT",
                        "parse",
                        format!("Unknown struct '{name}'"),
                        *span,
                        "Declare the struct with 'struct Name { field: i64, ... }' before constructing it",
                    )
                })?;
                let mut provided: BTreeMap<String, Expr> = BTreeMap::new();
                for (fname, fraw, fspan) in fields {
                    if !sdef.fields.contains_key(fname) {
                        return Err(InfimumDiagnostic::new(
                            "E063_UNKNOWN_FIELD",
                            "parse",
                            format!("Struct '{name}' has no field '{fname}'"),
                            *fspan,
                            format!(
                                "Available fields on '{name}': {}",
                                sdef.field_names.join(", ")
                            ),
                        ));
                    }
                    if provided.contains_key(fname) {
                        return Err(InfimumDiagnostic::new(
                            "E063_DUPLICATE_FIELD",
                            "parse",
                            format!("Duplicate field '{fname}' in struct literal '{name}'"),
                            *fspan,
                            "Specify each struct field at most once",
                        ));
                    }
                    let lowered = self.lower_expr(fraw, locals)?;
                    provided.insert(fname.clone(), lowered);
                }
                let mut missing = Vec::new();
                let mut ordered = Vec::with_capacity(sdef.field_names.len());
                for fname in &sdef.field_names {
                    if let Some(val) = provided.remove(fname) {
                        ordered.push(val);
                    } else {
                        missing.push(fname.clone());
                    }
                }
                if !missing.is_empty() {
                    return Err(InfimumDiagnostic::new(
                        "E063_MISSING_FIELD",
                        "parse",
                        format!(
                            "Struct literal '{name}' is missing field(s): {}",
                            missing.join(", ")
                        ),
                        *span,
                        format!(
                            "Provide all fields of '{name}': {}",
                            sdef.field_names.join(", ")
                        ),
                    ));
                }
                Ok(Expr::TupleLit(ordered))
            }
            RawExpr::FieldAccess { expr, field, span } => {
                if self.infer_raw_expr_slice(expr).is_some() {
                    let lowered = self.lower_expr(expr, locals)?;
                    return match field.as_str() {
                        "len" => Ok(Expr::SliceLen(Box::new(lowered))),
                        "ptr" => Ok(Expr::SlicePtr(Box::new(lowered))),
                        _ => Err(InfimumDiagnostic::new(
                            "E063_UNKNOWN_FIELD",
                            "parse",
                            format!("Slice has no property '.{field}'"),
                            *span,
                            "Supported slice properties are '.len' and '.ptr'",
                        )),
                    };
                }
                let sname = self.infer_raw_expr_struct(expr).ok_or_else(|| {
                    InfimumDiagnostic::new(
                        "E063_UNKNOWN_FIELD",
                        "parse",
                        format!("Cannot access field '.{field}' on non-struct expression"),
                        *span,
                        "Field access '.name' is supported on struct values (e.g. 'let v = Vec3 { ... }; v.x' or 'add(a, b).x')",
                    )
                })?;
                let sdef = self.structs.get(&sname).ok_or_else(|| {
                    InfimumDiagnostic::new(
                        "E061_UNKNOWN_STRUCT",
                        "parse",
                        format!("Unknown struct '{sname}'"),
                        *span,
                        "Declare the struct before using it",
                    )
                })?;
                let fidx = sdef
                    .field_names
                    .iter()
                    .position(|n| n == field)
                    .ok_or_else(|| {
                        InfimumDiagnostic::new(
                            "E063_UNKNOWN_FIELD",
                            "parse",
                            format!("Struct '{sname}' has no field '{field}'"),
                            *span,
                            format!(
                                "Available fields on '{sname}': {}",
                                sdef.field_names.join(", ")
                            ),
                        )
                    })?;
                let lowered = self.lower_expr(expr, locals)?;
                Ok(Expr::TupleField {
                    expr: Box::new(lowered),
                    index: fidx,
                })
            }
            RawExpr::SliceIndex(si) => {
                let RawSliceIndex {
                    base,
                    index,
                    subfield,
                    span,
                } = si.as_ref();
                let smeta = self.infer_raw_expr_slice(base).ok_or_else(|| {
                    InfimumDiagnostic::new(
                        "E060_TYPE_MISMATCH",
                        "parse",
                        "Cannot index into non-slice expression",
                        *span,
                        "Indexing 's[i]' requires a slice '[T]' or a layout array 'Layout.arr[i]'",
                    )
                })?;
                let base_e = self.lower_expr(base, locals)?;
                let idx_e = self.lower_expr(index, locals)?;
                let sb_var = format!("__ifm_sb_{}", self.addr_counter);
                self.addr_counter += 1;
                let si_var = format!("__ifm_si_{}", self.addr_counter);
                self.addr_counter += 1;
                let pre_stmts = vec![
                    Stmt::Let {
                        name: sb_var.clone(),
                        mutable: false,
                        ty: Some(smeta.binding_ty()),
                        value: base_e,
                    },
                    Stmt::Let {
                        name: si_var.clone(),
                        mutable: false,
                        ty: Some(Type::I64),
                        value: Expr::BoundsCheck {
                            index: Box::new(idx_e),
                            len: Box::new(Expr::SliceLen(Box::new(Expr::Var(sb_var.clone())))),
                            inclusive_hi: false,
                        },
                    },
                ];
                let elem_offset = if smeta.stride == 1 {
                    Expr::Var(si_var)
                } else {
                    Expr::Binary {
                        op: BinOp::Mul,
                        lhs: Box::new(Expr::Var(si_var)),
                        rhs: Box::new(Expr::IntLit(smeta.stride)),
                    }
                };
                let elem_addr = Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(Expr::SlicePtr(Box::new(Expr::Var(sb_var)))),
                    rhs: Box::new(elem_offset),
                };
                let tail = if let Some(sf) = subfield {
                    let scanon = smeta.struct_canon.as_ref().ok_or_else(|| {
                        InfimumDiagnostic::new(
                            "E063_UNKNOWN_FIELD",
                            "parse",
                            format!("Cannot access subfield '.{sf}' on scalar slice element"),
                            *span,
                            "Use 's[i]' directly for scalar slices '[i64]' / '[fixed]'",
                        )
                    })?;
                    let sdef = self.structs.get(scanon).cloned().ok_or_else(|| {
                        InfimumDiagnostic::new(
                            "E061_UNKNOWN_STRUCT",
                            "parse",
                            format!("Unknown struct '{scanon}'"),
                            *span,
                            "Declare the struct before using it",
                        )
                    })?;
                    let foff = *sdef.fields.get(sf).ok_or_else(|| {
                        InfimumDiagnostic::new(
                            "E063_UNKNOWN_FIELD",
                            "parse",
                            format!("Struct '{scanon}' has no field '{sf}'"),
                            *span,
                            format!("Available fields: {}", sdef.field_names.join(", ")),
                        )
                    })?;
                    let finv = sdef.field_invs.get(sf).copied();
                    let ffixed = sdef.field_fixed.contains(sf);
                    let fdec64 = sdef.field_dec64.contains(sf);
                    let faddr = if foff == 0 {
                        elem_addr
                    } else {
                        Expr::Binary {
                            op: BinOp::Add,
                            lhs: Box::new(elem_addr),
                            rhs: Box::new(Expr::IntLit(foff)),
                        }
                    };
                    if fdec64 {
                        Expr::MemLoad64 {
                            index: Box::new(faddr),
                            inv: finv,
                            region: crate::ast::REGION_SLICE_DATA,
                        }
                    } else {
                        Expr::MemLoad {
                            index: Box::new(faddr),
                            inv: finv,
                            fixed_ty: ffixed,
                            region: crate::ast::REGION_SLICE_DATA,
                        }
                    }
                } else if let Some(ref scanon) = smeta.struct_canon {
                    let sdef = self.structs.get(scanon).cloned().ok_or_else(|| {
                        InfimumDiagnostic::new(
                            "E061_UNKNOWN_STRUCT",
                            "parse",
                            format!("Unknown struct '{scanon}'"),
                            *span,
                            "Declare the struct before using it",
                        )
                    })?;
                    self.emit_load_struct_at(elem_addr, &sdef, crate::ast::REGION_SLICE_DATA)
                } else if smeta.is_byte {
                    Expr::ByteLoad {
                        index: Box::new(elem_addr),
                        region: crate::ast::REGION_SLICE_DATA,
                    }
                } else if smeta.is_dec64 {
                    Expr::MemLoad64 {
                        index: Box::new(elem_addr),
                        inv: None,
                        region: crate::ast::REGION_SLICE_DATA,
                    }
                } else {
                    Expr::MemLoad {
                        index: Box::new(elem_addr),
                        inv: None,
                        fixed_ty: smeta.is_fixed,
                        region: crate::ast::REGION_SLICE_DATA,
                    }
                };
                Ok(Expr::Block {
                    stmts: pre_stmts,
                    tail: Box::new(tail),
                })
            }
            RawExpr::VecOp(vo) => {
                let RawVecOp {
                    module,
                    layout,
                    field,
                    method,
                    args,
                    span,
                } = vo.as_ref();
                let lcanon = self.resolve_layout_canon(module.as_deref(), layout, *span)?;
                let meta = self
                    .layout_field_meta
                    .get(&(lcanon.clone(), field.clone()))
                    .cloned()
                    .ok_or_else(|| {
                        InfimumDiagnostic::new(
                            "E061_UNKNOWN_LAYOUT_FIELD",
                            "resolve",
                            format!("Layout '{layout}' has no field '{field}'"),
                            *span,
                            format!("Check the field name in 'layout {layout}'"),
                        )
                    })?;
                if !meta.is_vec {
                    return Err(InfimumDiagnostic::new(
                        "E061_LAYOUT_ARRAY_ACCESS",
                        "resolve",
                        format!(
                            "Field '{layout}.{field}' is not a 'vec<T>[CAP]'; cannot call '.{method}(...)'"
                        ),
                        *span,
                        format!("Declare '{field}: vec<T>[CAP]' in 'layout {layout}' to use vec methods"),
                    ));
                }
                let cap = meta.count;
                let len_word = meta.offset;
                let data_base = if meta.is_byte {
                    (meta.offset + 1) * 4
                } else {
                    meta.offset + 1
                };
                let stride = meta.stride;
                let len_region = meta.region_id;
                let data_region = meta.data_region_id;
                let smeta = self.slice_meta_from_layout_field(&meta).ok_or_else(|| {
                    InfimumDiagnostic::new(
                        "E061_UNKNOWN_STRUCT",
                        "resolve",
                        format!("Unknown element struct on '{layout}.{field}'"),
                        *span,
                        "Declare the struct before using it in a vec",
                    )
                })?;
                let sdef_opt = smeta
                    .struct_canon
                    .as_ref()
                    .and_then(|sc| self.structs.get(sc).cloned());
                let mk_len_load = || Expr::MemLoad {
                    index: Box::new(Expr::IntLit(len_word)),
                    inv: Some((0, cap)),
                    fixed_ty: false,
                    region: len_region,
                };
                let mk_elem_addr = |idx_expr: Expr| {
                    let scaled = if stride == 1 || meta.is_byte {
                        idx_expr
                    } else {
                        Expr::Binary {
                            op: BinOp::Mul,
                            lhs: Box::new(idx_expr),
                            rhs: Box::new(Expr::IntLit(stride)),
                        }
                    };
                    Expr::Binary {
                        op: BinOp::Add,
                        lhs: Box::new(Expr::IntLit(data_base)),
                        rhs: Box::new(scaled),
                    }
                };
                match method.as_str() {
                    "as_slice" | "as_bytes" => {
                        if !args.is_empty() {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                format!("'{layout}.{field}.{method}()' takes 0 arguments, got {}", args.len()),
                                *span,
                                format!("Call '.{method}()' with no arguments"),
                            ));
                        }
                        Ok(Expr::SliceLit {
                            ptr: Box::new(Expr::IntLit(data_base)),
                            len: Box::new(mk_len_load()),
                            elem_ty: smeta.elem_ty,
                        })
                    }
                    "as_str" => {
                        if !args.is_empty() {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                format!("'{layout}.{field}.as_str()' takes 0 arguments, got {}", args.len()),
                                *span,
                                "Call '.as_str()' with no arguments",
                            ));
                        }
                        if !meta.is_byte {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                format!("'{layout}.{field}.as_str()' requires 'vec<u8>[N]'"),
                                *span,
                                "Declare the field as 'vec<u8>[N]' to view it as 'str'",
                            ));
                        }
                        Ok(Expr::StrFromBytes(Box::new(Expr::SliceLit {
                            ptr: Box::new(Expr::IntLit(data_base)),
                            len: Box::new(mk_len_load()),
                            elem_ty: Type::U8,
                        })))
                    }
                    "clear" => {
                        if !args.is_empty() {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                format!("'{layout}.{field}.clear()' takes 0 arguments, got {}", args.len()),
                                *span,
                                "Call '.clear()' with no arguments",
                            ));
                        }
                        Ok(Expr::MemStore {
                            index: Box::new(Expr::IntLit(len_word)),
                            value: Box::new(Expr::IntLit(0)),
                            inv: Some((0, cap)),
                            fixed_ty: false,
                            region: len_region,
                        })
                    }
                    "push" => {
                        if args.len() != 1 {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                format!("'{layout}.{field}.push(val)' takes 1 argument, got {}", args.len()),
                                *span,
                                "Pass the element value to '.push(val)'",
                            ));
                        }
                        let val_e = self.lower_expr(&args[0], locals)?;
                        let n_var = format!("__ifm_vn_{}", self.addr_counter);
                        self.addr_counter += 1;
                        let mut stmts = vec![Stmt::Let {
                            name: n_var.clone(),
                            mutable: false,
                            ty: Some(Type::I64),
                            value: Expr::BoundsCheck {
                                index: Box::new(mk_len_load()),
                                len: Box::new(Expr::IntLit(cap)),
                                inclusive_hi: false,
                            },
                        }];
                        let elem_addr = mk_elem_addr(Expr::Var(n_var.clone()));
                        if let Some(ref sdef) = sdef_opt {
                            let store_stmts =
                                self.emit_store_struct_at(elem_addr, val_e, sdef, data_region);
                            stmts.extend(store_stmts);
                        } else if meta.is_byte {
                            stmts.push(Stmt::Expr(Expr::ByteStore {
                                index: Box::new(elem_addr),
                                value: Box::new(val_e),
                                region: data_region,
                            }));
                        } else if meta.is_dec64 {
                            stmts.push(Stmt::Expr(Expr::MemStore64 {
                                index: Box::new(elem_addr),
                                value: Box::new(val_e),
                                inv: meta.inv,
                                region: data_region,
                            }));
                        } else {
                            stmts.push(Stmt::Expr(Expr::MemStore {
                                index: Box::new(elem_addr),
                                value: Box::new(val_e),
                                inv: meta.inv,
                                fixed_ty: meta.is_fixed,
                                region: data_region,
                            }));
                        }
                        let tail = Expr::MemStore {
                            index: Box::new(Expr::IntLit(len_word)),
                            value: Box::new(Expr::Binary {
                                op: BinOp::Add,
                                lhs: Box::new(Expr::Var(n_var)),
                                rhs: Box::new(Expr::IntLit(1)),
                            }),
                            inv: Some((0, cap)),
                            fixed_ty: false,
                            region: len_region,
                        };
                        Ok(Expr::Block {
                            stmts,
                            tail: Box::new(tail),
                        })
                    }
                    "try_push" => {
                        if args.len() != 1 {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                format!("'{layout}.{field}.try_push(val)' takes 1 argument, got {}", args.len()),
                                *span,
                                "Pass the element value to '.try_push(val)'",
                            ));
                        }
                        let val_e = self.lower_expr(&args[0], locals)?;
                        let n_var = format!("__ifm_vn_{}", self.addr_counter);
                        self.addr_counter += 1;
                        let mut then_stmts = Vec::new();
                        let elem_addr = mk_elem_addr(Expr::Var(n_var.clone()));
                        if let Some(ref sdef) = sdef_opt {
                            let store_stmts =
                                self.emit_store_struct_at(elem_addr, val_e, sdef, data_region);
                            then_stmts.extend(store_stmts);
                        } else if meta.is_byte {
                            then_stmts.push(Stmt::Expr(Expr::ByteStore {
                                index: Box::new(elem_addr),
                                value: Box::new(val_e),
                                region: data_region,
                            }));
                        } else if meta.is_dec64 {
                            then_stmts.push(Stmt::Expr(Expr::MemStore64 {
                                index: Box::new(elem_addr),
                                value: Box::new(val_e),
                                inv: meta.inv,
                                region: data_region,
                            }));
                        } else {
                            then_stmts.push(Stmt::Expr(Expr::MemStore {
                                index: Box::new(elem_addr),
                                value: Box::new(val_e),
                                inv: meta.inv,
                                fixed_ty: meta.is_fixed,
                                region: data_region,
                            }));
                        }
                        then_stmts.push(Stmt::Expr(Expr::MemStore {
                            index: Box::new(Expr::IntLit(len_word)),
                            value: Box::new(Expr::Binary {
                                op: BinOp::Add,
                                lhs: Box::new(Expr::Var(n_var.clone())),
                                rhs: Box::new(Expr::IntLit(1)),
                            }),
                            inv: Some((0, cap)),
                            fixed_ty: false,
                            region: len_region,
                        }));
                        Ok(Expr::Block {
                            stmts: vec![Stmt::Let {
                                name: n_var.clone(),
                                mutable: false,
                                ty: Some(Type::I64),
                                value: mk_len_load(),
                            }],
                            tail: Box::new(Expr::If {
                                cond: Box::new(Expr::Binary {
                                    op: BinOp::Lt,
                                    lhs: Box::new(Expr::Var(n_var)),
                                    rhs: Box::new(Expr::IntLit(cap)),
                                }),
                                then_branch: Box::new(Expr::Block {
                                    stmts: then_stmts,
                                    tail: Box::new(Expr::BoolLit(true)),
                                }),
                                else_branch: Box::new(Expr::BoolLit(false)),
                            }),
                        })
                    }
                    "pop" => {
                        if !args.is_empty() {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                format!("'{layout}.{field}.pop()' takes 0 arguments, got {}", args.len()),
                                *span,
                                "Call '.pop()' with no arguments",
                            ));
                        }
                        let last_var = format!("__ifm_vlast_{}", self.addr_counter);
                        let val_var = format!("__ifm_vpop_{}", self.addr_counter);
                        self.addr_counter += 1;
                        let last_expr = Expr::BoundsCheck {
                            index: Box::new(Expr::Binary {
                                op: BinOp::Sub,
                                lhs: Box::new(mk_len_load()),
                                rhs: Box::new(Expr::IntLit(1)),
                            }),
                            len: Box::new(Expr::IntLit(cap)),
                            inclusive_hi: false,
                        };
                        let elem_addr = mk_elem_addr(Expr::Var(last_var.clone()));
                        let (load_expr, val_ty) = if let Some(ref sdef) = sdef_opt {
                            (
                                self.emit_load_struct_at(elem_addr, sdef, data_region),
                                Some(self.struct_tuple_type(sdef)),
                            )
                        } else if meta.is_byte {
                            (
                                Expr::ByteLoad {
                                    index: Box::new(elem_addr),
                                    region: data_region,
                                },
                                Some(Type::U8),
                            )
                        } else if meta.is_dec64 {
                            (
                                Expr::MemLoad64 {
                                    index: Box::new(elem_addr),
                                    inv: meta.inv,
                                    region: data_region,
                                },
                                Some(Type::Dec64),
                            )
                        } else {
                            (
                                Expr::MemLoad {
                                    index: Box::new(elem_addr),
                                    inv: meta.inv,
                                    fixed_ty: meta.is_fixed,
                                    region: data_region,
                                },
                                Some(if meta.is_fixed { Type::Fixed } else { Type::I64 }),
                            )
                        };
                        Ok(Expr::Block {
                            stmts: vec![
                                Stmt::Let {
                                    name: last_var.clone(),
                                    mutable: false,
                                    ty: Some(Type::I64),
                                    value: last_expr,
                                },
                                Stmt::Let {
                                    name: val_var.clone(),
                                    mutable: false,
                                    ty: val_ty,
                                    value: load_expr,
                                },
                                Stmt::Expr(Expr::MemStore {
                                    index: Box::new(Expr::IntLit(len_word)),
                                    value: Box::new(Expr::Var(last_var)),
                                    inv: Some((0, cap)),
                                    fixed_ty: false,
                                    region: len_region,
                                }),
                            ],
                            tail: Box::new(Expr::Var(val_var)),
                        })
                    }
                    "swap_remove" => {
                        if args.len() != 1 {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                format!(
                                    "'{layout}.{field}.swap_remove(i)' takes 1 argument, got {}",
                                    args.len()
                                ),
                                *span,
                                "Pass the element index to '.swap_remove(i)'",
                            ));
                        }
                        let idx_e = self.lower_expr(&args[0], locals)?;
                        let n_var = format!("__ifm_vn_{}", self.addr_counter);
                        let i_var = format!("__ifm_vi_{}", self.addr_counter);
                        let last_var = format!("__ifm_vlast_{}", self.addr_counter);
                        self.addr_counter += 1;
                        let mut copy_stmts = Vec::new();
                        let dst_base = format!("__ifm_vdst_{}", self.addr_counter);
                        let src_base = format!("__ifm_vsrc_{}", self.addr_counter);
                        self.addr_counter += 1;
                        copy_stmts.push(Stmt::Let {
                            name: dst_base.clone(),
                            mutable: false,
                            ty: Some(Type::I64),
                            value: mk_elem_addr(Expr::Var(i_var.clone())),
                        });
                        copy_stmts.push(Stmt::Let {
                            name: src_base.clone(),
                            mutable: false,
                            ty: Some(Type::I64),
                            value: mk_elem_addr(Expr::Var(last_var.clone())),
                        });
                        if let Some(ref sdef) = sdef_opt {
                            for fname in &sdef.field_names {
                                let foff = sdef.fields[fname];
                                let src_a = if foff == 0 {
                                    Expr::Var(src_base.clone())
                                } else {
                                    Expr::Binary {
                                        op: BinOp::Add,
                                        lhs: Box::new(Expr::Var(src_base.clone())),
                                        rhs: Box::new(Expr::IntLit(foff)),
                                    }
                                };
                                let dst_a = if foff == 0 {
                                    Expr::Var(dst_base.clone())
                                } else {
                                    Expr::Binary {
                                        op: BinOp::Add,
                                        lhs: Box::new(Expr::Var(dst_base.clone())),
                                        rhs: Box::new(Expr::IntLit(foff)),
                                    }
                                };
                                let finv = sdef.field_invs.get(fname).copied();
                                let ffx = sdef.field_fixed.contains(fname);
                                if sdef.field_dec64.contains(fname) {
                                    copy_stmts.push(Stmt::Expr(Expr::MemStore64 {
                                        index: Box::new(dst_a),
                                        value: Box::new(Expr::MemLoad64 {
                                            index: Box::new(src_a),
                                            inv: finv,
                                            region: data_region,
                                        }),
                                        inv: finv,
                                        region: data_region,
                                    }));
                                } else {
                                    copy_stmts.push(Stmt::Expr(Expr::MemStore {
                                        index: Box::new(dst_a),
                                        value: Box::new(Expr::MemLoad {
                                            index: Box::new(src_a),
                                            inv: finv,
                                            fixed_ty: ffx,
                                            region: data_region,
                                        }),
                                        inv: finv,
                                        fixed_ty: ffx,
                                        region: data_region,
                                    }));
                                }
                            }
                        } else if meta.is_byte {
                            copy_stmts.push(Stmt::Expr(Expr::ByteStore {
                                index: Box::new(Expr::Var(dst_base)),
                                value: Box::new(Expr::ByteLoad {
                                    index: Box::new(Expr::Var(src_base)),
                                    region: data_region,
                                }),
                                region: data_region,
                            }));
                        } else if meta.is_dec64 {
                            copy_stmts.push(Stmt::Expr(Expr::MemStore64 {
                                index: Box::new(Expr::Var(dst_base)),
                                value: Box::new(Expr::MemLoad64 {
                                    index: Box::new(Expr::Var(src_base)),
                                    inv: meta.inv,
                                    region: data_region,
                                }),
                                inv: meta.inv,
                                region: data_region,
                            }));
                        } else {
                            copy_stmts.push(Stmt::Expr(Expr::MemStore {
                                index: Box::new(Expr::Var(dst_base)),
                                value: Box::new(Expr::MemLoad {
                                    index: Box::new(Expr::Var(src_base)),
                                    inv: meta.inv,
                                    fixed_ty: meta.is_fixed,
                                    region: data_region,
                                }),
                                inv: meta.inv,
                                fixed_ty: meta.is_fixed,
                                region: data_region,
                            }));
                        }
                        Ok(Expr::Block {
                            stmts: vec![
                                Stmt::Let {
                                    name: n_var.clone(),
                                    mutable: false,
                                    ty: Some(Type::I64),
                                    value: mk_len_load(),
                                },
                                Stmt::Let {
                                    name: i_var.clone(),
                                    mutable: false,
                                    ty: Some(Type::I64),
                                    value: Expr::BoundsCheck {
                                        index: Box::new(idx_e),
                                        len: Box::new(Expr::Var(n_var.clone())),
                                        inclusive_hi: false,
                                    },
                                },
                                Stmt::Let {
                                    name: last_var.clone(),
                                    mutable: false,
                                    ty: Some(Type::I64),
                                    value: Expr::Binary {
                                        op: BinOp::Sub,
                                        lhs: Box::new(Expr::Var(n_var)),
                                        rhs: Box::new(Expr::IntLit(1)),
                                    },
                                },
                                Stmt::Expr(Expr::If {
                                    cond: Box::new(Expr::Binary {
                                        op: BinOp::Ne,
                                        lhs: Box::new(Expr::Var(i_var)),
                                        rhs: Box::new(Expr::Var(last_var.clone())),
                                    }),
                                    then_branch: Box::new(Expr::Block {
                                        stmts: copy_stmts,
                                        tail: Box::new(Expr::UnitLit),
                                    }),
                                    else_branch: Box::new(Expr::UnitLit),
                                }),
                            ],
                            tail: Box::new(Expr::MemStore {
                                index: Box::new(Expr::IntLit(len_word)),
                                value: Box::new(Expr::Var(last_var)),
                                inv: Some((0, cap)),
                                fixed_ty: false,
                                region: len_region,
                            }),
                        })
                    }
                    other => Err(InfimumDiagnostic::new(
                        "E063_UNKNOWN_FIELD",
                        "resolve",
                        format!("Unknown vec method '.{other}(...)' on '{layout}.{field}'"),
                        *span,
                        "Supported vec methods: .as_slice(), .clear(), .push(val), .try_push(val), .pop(), .swap_remove(i)",
                    )),
                }
            }
            RawExpr::SliceRange(sr) => {
                let RawSliceRange { base, lo, hi, span } = sr.as_ref();
                // Case 1: Slicing a layout array (`[m::]Layout.arr[lo..hi]` or `Layout.arr[..]`)
                let mut pre_stmts: Vec<Stmt> = Vec::new();
                let (base_ptr, base_len, smeta) = if let RawExpr::LayoutLoad(ll) = base {
                    if ll.index.is_none() && ll.subfield.is_none() {
                        if let Some(sym) = self.lookup_layout_sym(
                            ll.module.as_deref(),
                            &ll.layout,
                            ll.span,
                        )? {
                            if let Some(meta) = self
                                .layout_field_meta
                                .get(&(sym.canonical_name.clone(), ll.field.clone()))
                                .cloned()
                            {
                                if meta.is_vec {
                                    let smeta =
                                        self.slice_meta_from_layout_field(&meta).ok_or_else(
                                            || {
                                                InfimumDiagnostic::new(
                                                    "E061_UNKNOWN_STRUCT",
                                                    "parse",
                                                    format!("Unknown element struct on '{}.{}'", ll.layout, ll.field),
                                                    *span,
                                                    "Declare the struct before slicing its vec",
                                                )
                                            },
                                        )?;
                                    let vlen_var = format!("__ifm_vlen_{}", self.addr_counter);
                                    self.addr_counter += 1;
                                    pre_stmts.push(Stmt::Let {
                                        name: vlen_var.clone(),
                                        mutable: false,
                                        ty: Some(Type::I64),
                                        value: Expr::MemLoad {
                                            index: Box::new(Expr::IntLit(meta.offset)),
                                            inv: Some((0, meta.count)),
                                            fixed_ty: false,
                                            region: meta.region_id,
                                        },
                                    });
                                    let ptr_base = if meta.is_byte {
                                        (meta.offset + 1) * 4
                                    } else {
                                        meta.offset + 1
                                    };
                                    (Expr::IntLit(ptr_base), Expr::Var(vlen_var), smeta)
                                } else if meta.is_array {
                                    let smeta =
                                        self.slice_meta_from_layout_field(&meta).ok_or_else(
                                            || {
                                                InfimumDiagnostic::new(
                                                    "E061_UNKNOWN_STRUCT",
                                                    "parse",
                                                    format!("Unknown element struct on '{}.{}'", ll.layout, ll.field),
                                                    *span,
                                                    "Declare the struct before slicing its layout array",
                                                )
                                            },
                                        )?;
                                    let ptr_base = if meta.is_byte {
                                        meta.offset * 4
                                    } else {
                                        meta.offset
                                    };
                                    (Expr::IntLit(ptr_base), Expr::IntLit(meta.count), smeta)
                                } else {
                                    return Err(InfimumDiagnostic::new(
                                        "E061_LAYOUT_ARRAY_ACCESS",
                                        "parse",
                                        format!("Layout field '{}.{}' is not an array and cannot be sliced", ll.layout, ll.field),
                                        *span,
                                        "Slicing '[lo..hi]' / '[..]' is supported on layout arrays (words[N], fixed[N], Struct[N]) and slices",
                                    ));
                                }
                            } else {
                                return Err(InfimumDiagnostic::new(
                                    "E061_UNKNOWN_LAYOUT_FIELD",
                                    "parse",
                                    format!("Unknown field '{}' on layout '{}'", ll.field, ll.layout),
                                    *span,
                                    "Check the field name in the layout declaration",
                                ));
                            }
                        } else {
                            // Not a layout: fall through to slice expression
                            let smeta = self.infer_raw_expr_slice(base).ok_or_else(|| {
                                InfimumDiagnostic::new(
                                    "E060_TYPE_MISMATCH",
                                    "parse",
                                    "Cannot slice non-slice expression",
                                    *span,
                                    "Slicing '[lo..hi]' requires a layout array or slice '[T]'",
                                )
                            })?;
                            let base_e = self.lower_expr(base, locals)?;
                            let sb_var = format!("__ifm_sb_{}", self.addr_counter);
                            self.addr_counter += 1;
                            pre_stmts.push(Stmt::Let {
                                name: sb_var.clone(),
                                mutable: false,
                                ty: Some(smeta.binding_ty()),
                                value: base_e,
                            });
                            (
                                Expr::SlicePtr(Box::new(Expr::Var(sb_var.clone()))),
                                Expr::SliceLen(Box::new(Expr::Var(sb_var))),
                                smeta,
                            )
                        }
                    } else {
                        return Err(InfimumDiagnostic::new(
                            "E060_TYPE_MISMATCH",
                            "parse",
                            "Cannot slice an already-indexed layout element",
                            *span,
                            "Slice the array directly: e.g. 'Layout.arr[lo..hi]'",
                        ));
                    }
                } else {
                    let smeta = self.infer_raw_expr_slice(base).ok_or_else(|| {
                        InfimumDiagnostic::new(
                            "E060_TYPE_MISMATCH",
                            "parse",
                            "Cannot slice non-slice expression",
                            *span,
                            "Slicing '[lo..hi]' requires a layout array or slice '[T]'",
                        )
                    })?;
                    let base_e = self.lower_expr(base, locals)?;
                    let sb_var = format!("__ifm_sb_{}", self.addr_counter);
                    self.addr_counter += 1;
                    pre_stmts.push(Stmt::Let {
                        name: sb_var.clone(),
                        mutable: false,
                        ty: Some(smeta.binding_ty()),
                        value: base_e,
                    });
                    (
                        Expr::SlicePtr(Box::new(Expr::Var(sb_var.clone()))),
                        Expr::SliceLen(Box::new(Expr::Var(sb_var))),
                        smeta,
                    )
                };

                if lo.is_none() && hi.is_none() {
                    let slit = Expr::SliceLit {
                        ptr: Box::new(base_ptr),
                        len: Box::new(base_len),
                        elem_ty: smeta.elem_ty,
                    };
                    if pre_stmts.is_empty() {
                        return Ok(slit);
                    }
                    return Ok(Expr::Block {
                        stmts: pre_stmts,
                        tail: Box::new(slit),
                    });
                }

                let lo_e = match lo {
                    Some(e) => self.lower_expr(e, locals)?,
                    None => Expr::IntLit(0),
                };
                let hi_e = match hi {
                    Some(e) => self.lower_expr(e, locals)?,
                    None => base_len.clone(),
                };
                let lo_var = format!("__ifm_slo_{}", self.addr_counter);
                self.addr_counter += 1;
                let hi_var = format!("__ifm_shi_{}", self.addr_counter);
                self.addr_counter += 1;
                let chk_var = format!("__ifm_schk_{}", self.addr_counter);
                self.addr_counter += 1;
                pre_stmts.push(Stmt::Let {
                    name: lo_var.clone(),
                    mutable: false,
                    ty: Some(Type::I64),
                    value: lo_e,
                });
                pre_stmts.push(Stmt::Let {
                    name: hi_var.clone(),
                    mutable: false,
                    ty: Some(Type::I64),
                    value: hi_e,
                });
                pre_stmts.push(Stmt::Let {
                    name: chk_var.clone(),
                    mutable: false,
                    ty: Some(Type::I64),
                    value: Expr::RangeCheck {
                        lo: Box::new(Expr::Var(lo_var.clone())),
                        hi: Box::new(Expr::Var(hi_var.clone())),
                        len: Box::new(base_len),
                    },
                });
                let ptr_off = if smeta.stride == 1 {
                    Expr::Var(chk_var)
                } else {
                    Expr::Binary {
                        op: BinOp::Mul,
                        lhs: Box::new(Expr::Var(chk_var)),
                        rhs: Box::new(Expr::IntLit(smeta.stride)),
                    }
                };
                let new_ptr = Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(base_ptr),
                    rhs: Box::new(ptr_off),
                };
                let new_len = Expr::Binary {
                    op: BinOp::Sub,
                    lhs: Box::new(Expr::Var(hi_var)),
                    rhs: Box::new(Expr::Var(lo_var)),
                };
                Ok(Expr::Block {
                    stmts: pre_stmts,
                    tail: Box::new(Expr::SliceLit {
                        ptr: Box::new(new_ptr),
                        len: Box::new(new_len),
                        elem_ty: smeta.elem_ty,
                    }),
                })
            }
            RawExpr::OptionSome(inner) => {
                let expected = self.current_expected_tagged().filter(|m| !m.is_result);
                let inner_ty = expected
                    .map(|m| m.inner_ty)
                    .unwrap_or_else(|| self.infer_raw_expr_basic_ty(inner));
                self.expected_tagged_stack.push(None);
                let v = self.lower_expr(inner, locals)?;
                self.expected_tagged_stack.pop();
                Ok(Expr::OptionSome {
                    value: Box::new(v),
                    inner_ty,
                })
            }
            RawExpr::OptionNone(span) => {
                let expected = self.current_expected_tagged().filter(|m| !m.is_result);
                let Some(meta) = expected else {
                    return Err(InfimumDiagnostic::new(
                        "E078_CANNOT_INFER_TAGGED_TYPE",
                        "resolve",
                        "Cannot infer inner type 'T' for 'None'",
                        *span,
                        "Annotate the binding (e.g. 'let x: Option<i64> = None;') or return 'None' from a function returning 'Option<T>'",
                    ));
                };
                Ok(Expr::OptionNone {
                    inner_ty: meta.inner_ty,
                })
            }
            RawExpr::ResultOk(inner) => {
                let expected = self.current_expected_tagged().filter(|m| m.is_result);
                let ok_ty = expected
                    .map(|m| m.inner_ty)
                    .unwrap_or_else(|| self.infer_raw_expr_basic_ty(inner));
                self.expected_tagged_stack.push(None);
                let v = self.lower_expr(inner, locals)?;
                self.expected_tagged_stack.pop();
                Ok(Expr::ResultOk {
                    value: Box::new(v),
                    ok_ty,
                })
            }
            RawExpr::ResultErr(code, span) => {
                let expected = self.current_expected_tagged().filter(|m| m.is_result);
                let Some(meta) = expected else {
                    return Err(InfimumDiagnostic::new(
                        "E078_CANNOT_INFER_TAGGED_TYPE",
                        "resolve",
                        "Cannot infer Ok type 'T' for 'Err(...)'",
                        *span,
                        "Annotate the binding (e.g. 'let r: Result<dec64, i64> = Err(400);') or return 'Err(...)' from a function returning 'Result<T, i64>'",
                    ));
                };
                self.expected_tagged_stack.push(None);
                let c = self.lower_expr(code, locals)?;
                self.expected_tagged_stack.pop();
                Ok(Expr::ResultErr {
                    code: Box::new(c),
                    ok_ty: meta.inner_ty,
                })
            }
            RawExpr::Try(inner, span) => {
                let tmeta = self.infer_raw_expr_tagged(inner).ok_or_else(|| {
                    InfimumDiagnostic::new(
                        "E080_TRY_TYPE_MISMATCH",
                        "resolve",
                        "Operator '?' can only be applied to Option<T> or Result<T, i64> expressions",
                        *span,
                        "Ensure the expression before '?' returns Option<T> or Result<T, i64>",
                    )
                })?;
                let ret_ty = self.cur_fn_ret_type.clone();
                let (fn_is_res, fn_inner_ty) = match ret_ty {
                    Some(Type::Option(t)) => (false, *t),
                    Some(Type::Result(t)) => (true, *t),
                    other => {
                        return Err(InfimumDiagnostic::new(
                            "E080_TRY_TYPE_MISMATCH",
                            "resolve",
                            format!(
                                "Operator '?' used in a function returning '{}', expected Option<_> or Result<_, i64>",
                                other.map(|t| t.to_string()).unwrap_or_else(|| "unknown".to_string())
                            ),
                            *span,
                            "Change the enclosing function return type to Option<T> or Result<T, i64>, or handle the value with 'match'",
                        ));
                    }
                };
                if fn_is_res != tmeta.is_result {
                    return Err(InfimumDiagnostic::new(
                        "E080_TRY_TYPE_MISMATCH",
                        "resolve",
                        if tmeta.is_result {
                            "Operator '?' on Result<T, i64> cannot be used in a function returning Option<_>"
                        } else {
                            "Operator '?' on Option<T> cannot be used in a function returning Result<_, i64>"
                        },
                        *span,
                        "Match the enclosing function's Option/Result return kind with the '?' operand",
                    ));
                }
                self.expected_tagged_stack.push(None);
                let scrut = self.lower_expr(inner, locals)?;
                self.expected_tagged_stack.pop();
                let ok_var = format!("__ifm_try_ok_{}", self.match_counter);
                let err_var = format!("__ifm_try_err_{}", self.match_counter);
                self.match_counter += 1;
                let (err_binding, err_body) = if tmeta.is_result {
                    (
                        Some(err_var.clone()),
                        Expr::Return(Box::new(Expr::ResultErr {
                            code: Box::new(Expr::Var(err_var)),
                            ok_ty: fn_inner_ty,
                        })),
                    )
                } else {
                    (
                        None,
                        Expr::Return(Box::new(Expr::OptionNone {
                            inner_ty: fn_inner_ty,
                        })),
                    )
                };
                Ok(Expr::MatchTagged {
                    scrutinee: Box::new(scrut),
                    ok_binding: Some(ok_var.clone()),
                    ok_body: Box::new(Expr::Var(ok_var)),
                    err_binding,
                    err_body: Box::new(err_body),
                })
            }
            RawExpr::TaggedMethod {
                base,
                method,
                arg,
                span,
            } => {
                let tmeta = self.infer_raw_expr_tagged(base);
                if let Some(ref m) = tmeta {
                    if (method == "is_some" || method == "is_none") && m.is_result {
                        return Err(InfimumDiagnostic::new(
                            "E060_TYPE_MISMATCH",
                            "resolve",
                            format!("Method '.{method}()' is for Option<T>, not Result<T, i64>"),
                            *span,
                            "Use '.is_ok()' or '.is_err()' on Result<T, i64>",
                        ));
                    }
                    if (method == "is_ok" || method == "is_err") && !m.is_result {
                        return Err(InfimumDiagnostic::new(
                            "E060_TYPE_MISMATCH",
                            "resolve",
                            format!("Method '.{method}()' is for Result<T, i64>, not Option<T>"),
                            *span,
                            "Use '.is_some()' or '.is_none()' on Option<T>",
                        ));
                    }
                }
                self.expected_tagged_stack.push(None);
                let scrut = self.lower_expr(base, locals)?;
                self.expected_tagged_stack.pop();
                match method.as_str() {
                    "is_some" | "is_ok" => Ok(Expr::MatchTagged {
                        scrutinee: Box::new(scrut),
                        ok_binding: None,
                        ok_body: Box::new(Expr::BoolLit(true)),
                        err_binding: None,
                        err_body: Box::new(Expr::BoolLit(false)),
                    }),
                    "is_none" | "is_err" => Ok(Expr::MatchTagged {
                        scrutinee: Box::new(scrut),
                        ok_binding: None,
                        ok_body: Box::new(Expr::BoolLit(false)),
                        err_binding: None,
                        err_body: Box::new(Expr::BoolLit(true)),
                    }),
                    "unwrap_or" => {
                        let def_raw = arg.as_ref().ok_or_else(|| {
                            InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                "'.unwrap_or(default)' requires 1 argument",
                                *span,
                                "Pass a default value to '.unwrap_or(default)'",
                            )
                        })?;
                        self.expected_tagged_stack.push(None);
                        let def_e = self.lower_expr(def_raw, locals)?;
                        self.expected_tagged_stack.pop();
                        let vname = format!("__ifm_unwrap_{}", self.match_counter);
                        self.match_counter += 1;
                        Ok(Expr::MatchTagged {
                            scrutinee: Box::new(scrut),
                            ok_binding: Some(vname.clone()),
                            ok_body: Box::new(Expr::Var(vname)),
                            err_binding: None,
                            err_body: Box::new(def_e),
                        })
                    }
                    _ => Err(InfimumDiagnostic::new(
                        "E063_UNKNOWN_FIELD",
                        "resolve",
                        format!("Unknown tagged method '.{method}(...)'"),
                        *span,
                        "Supported methods: .is_some(), .is_none(), .is_ok(), .is_err(), .unwrap_or(default)",
                    )),
                }
            }
        }
    }

    fn desugar_match(
        &mut self,
        scrutinee: &RawExpr,
        arms: &[RawMatchArm],
        span: Span,
        locals: &mut Vec<BTreeSet<String>>,
    ) -> Result<Expr, InfimumDiagnostic> {
        if arms.is_empty() {
            return Err(InfimumDiagnostic::new(
                "E063_NON_EXHAUSTIVE_MATCH",
                "resolve",
                "Empty 'match' expression is not exhaustive",
                span,
                "Add at least one arm ending with a wildcard '_ => ...' or covering all enum variants",
            ));
        }

        // Tagged Option<T> / Result<T, i64> match handling
        let has_tagged_pat = arms.iter().any(|arm| {
            arm.patterns.iter().any(|p| {
                matches!(
                    p,
                    RawMatchPattern::Some(_, _)
                        | RawMatchPattern::None(_)
                        | RawMatchPattern::Ok(_, _)
                        | RawMatchPattern::Err(_, _)
                )
            })
        });
        let scrut_tagged = self.infer_raw_expr_tagged(scrutinee);
        if has_tagged_pat || scrut_tagged.is_some() {
            let is_result = if let Some(ref tm) = scrut_tagged {
                tm.is_result
            } else {
                arms.iter().any(|arm| {
                    arm.patterns
                        .iter()
                        .any(|p| matches!(p, RawMatchPattern::Ok(_, _) | RawMatchPattern::Err(_, _)))
                })
            };
            let mut ok_arm: Option<(Option<String>, &RawExpr)> = None;
            let mut err_arm: Option<(Option<String>, &RawExpr)> = None;
            let mut wild_arm: Option<&RawExpr> = None;
            for arm in arms {
                for pat in &arm.patterns {
                    match pat {
                        RawMatchPattern::Some(b, pspan) => {
                            if is_result {
                                return Err(InfimumDiagnostic::new(
                                    "E060_TYPE_MISMATCH",
                                    "resolve",
                                    "Cannot match 'Some(...)' on a Result<T, i64> value",
                                    *pspan,
                                    "Use 'Ok(v) => ...' and 'Err(e) => ...' for Result<T, i64>",
                                ));
                            }
                            ok_arm = Some((b.clone(), &arm.body));
                        }
                        RawMatchPattern::None(pspan) => {
                            if is_result {
                                return Err(InfimumDiagnostic::new(
                                    "E060_TYPE_MISMATCH",
                                    "resolve",
                                    "Cannot match 'None' on a Result<T, i64> value",
                                    *pspan,
                                    "Use 'Ok(v) => ...' and 'Err(e) => ...' for Result<T, i64>",
                                ));
                            }
                            err_arm = Some((None, &arm.body));
                        }
                        RawMatchPattern::Ok(b, pspan) => {
                            if !is_result {
                                return Err(InfimumDiagnostic::new(
                                    "E060_TYPE_MISMATCH",
                                    "resolve",
                                    "Cannot match 'Ok(...)' on an Option<T> value",
                                    *pspan,
                                    "Use 'Some(v) => ...' and 'None => ...' for Option<T>",
                                ));
                            }
                            ok_arm = Some((b.clone(), &arm.body));
                        }
                        RawMatchPattern::Err(b, pspan) => {
                            if !is_result {
                                return Err(InfimumDiagnostic::new(
                                    "E060_TYPE_MISMATCH",
                                    "resolve",
                                    "Cannot match 'Err(...)' on an Option<T> value",
                                    *pspan,
                                    "Use 'Some(v) => ...' and 'None => ...' for Option<T>",
                                ));
                            }
                            err_arm = Some((b.clone(), &arm.body));
                        }
                        RawMatchPattern::Wildcard(_) => {
                            wild_arm = Some(&arm.body);
                        }
                        _ => {
                            return Err(InfimumDiagnostic::new(
                                "E060_TYPE_MISMATCH",
                                "resolve",
                                "Invalid pattern in Option/Result match",
                                span,
                                if is_result {
                                    "Use 'Ok(v) => ...' and 'Err(e) => ...'"
                                } else {
                                    "Use 'Some(v) => ...' and 'None => ...'"
                                },
                            ));
                        }
                    }
                }
            }
            if ok_arm.is_none() {
                if let Some(wb) = wild_arm {
                    ok_arm = Some((None, wb));
                }
            }
            if err_arm.is_none() {
                if let Some(wb) = wild_arm {
                    err_arm = Some((None, wb));
                }
            }
            let (Some((ok_binding, ok_raw)), Some((err_binding, err_raw))) = (ok_arm, err_arm) else {
                return Err(InfimumDiagnostic::new(
                    "E079_NON_EXHAUSTIVE_MATCH",
                    "resolve",
                    if is_result {
                        "Non-exhaustive 'match' on Result<T, i64>: must handle both 'Ok(...)' and 'Err(...)'"
                    } else {
                        "Non-exhaustive 'match' on Option<T>: must handle both 'Some(...)' and 'None'"
                    },
                    span,
                    if is_result {
                        "Add both 'Ok(v) => ...' and 'Err(e) => ...' arms"
                    } else {
                        "Add both 'Some(v) => ...' and 'None => ...' arms"
                    },
                ));
            };
            self.expected_tagged_stack.push(None);
            let scrut_e = self.lower_expr(scrutinee, locals)?;
            self.expected_tagged_stack.pop();

            // Lower ok_body with binding registered in locals / struct_vars / slice_vars
            locals.push(BTreeSet::new());
            self.struct_vars.push(BTreeMap::new());
            self.slice_vars.push(BTreeMap::new());
            self.tagged_vars.push(BTreeMap::new());
            if let Some(ref b) = ok_binding {
                locals.last_mut().unwrap().insert(b.clone());
                if let Some(ref tm) = scrut_tagged {
                    if let Some(ref sc) = tm.inner_struct {
                        self.struct_vars
                            .last_mut()
                            .unwrap()
                            .insert(b.clone(), sc.clone());
                    }
                    if let Some(ref sl) = tm.inner_slice {
                        self.slice_vars
                            .last_mut()
                            .unwrap()
                            .insert(b.clone(), sl.clone());
                    }
                }
            }
            let ok_body_e = self.lower_expr(ok_raw, locals)?;
            self.tagged_vars.pop();
            self.slice_vars.pop();
            self.struct_vars.pop();
            locals.pop();

            // Lower err_body with err_binding registered in locals
            locals.push(BTreeSet::new());
            self.struct_vars.push(BTreeMap::new());
            self.slice_vars.push(BTreeMap::new());
            self.tagged_vars.push(BTreeMap::new());
            if let Some(ref b) = err_binding {
                locals.last_mut().unwrap().insert(b.clone());
            }
            let err_body_e = self.lower_expr(err_raw, locals)?;
            self.tagged_vars.pop();
            self.slice_vars.pop();
            self.struct_vars.pop();
            locals.pop();

            return Ok(Expr::MatchTagged {
                scrutinee: Box::new(scrut_e),
                ok_binding,
                ok_body: Box::new(ok_body_e),
                err_binding,
                err_body: Box::new(err_body_e),
            });
        }

        enum ResolvedPat {
            Wildcard,
            Int(i64),
            Bool(bool),
            Enum {
                enum_name: String,
                variant: String,
                value: i64,
            },
        }

        let mut resolved_arms: Vec<(Vec<ResolvedPat>, Expr)> = Vec::with_capacity(arms.len());
        let mut wildcard_arm_idx: Option<usize> = None;

        for (arm_idx, arm) in arms.iter().enumerate() {
            let mut rpats = Vec::with_capacity(arm.patterns.len());
            for pat in &arm.patterns {
                let rp = match pat {
                    RawMatchPattern::Wildcard(pspan) => {
                        if arm_idx + 1 != arms.len() {
                            return Err(InfimumDiagnostic::new(
                                "E063_UNREACHABLE_MATCH_ARM",
                                "resolve",
                                "Wildcard '_' arm must be the final arm of a 'match' expression",
                                *pspan,
                                "Move the '_ => ...' fallback arm to the end of the match block",
                            ));
                        }
                        wildcard_arm_idx = Some(arm_idx);
                        ResolvedPat::Wildcard
                    }
                    RawMatchPattern::Int(v) => ResolvedPat::Int(*v),
                    RawMatchPattern::Bool(b) => ResolvedPat::Bool(*b),
                    RawMatchPattern::Some(..)
                    | RawMatchPattern::None(..)
                    | RawMatchPattern::Ok(..)
                    | RawMatchPattern::Err(..) => unreachable!(),
                    RawMatchPattern::ConstRef(name, pspan) => {
                        let sym = self.lookup_const_sym(None, name, *pspan)?;
                        let cdef = sym.and_then(|s| self.consts.get(&s.canonical_name)).ok_or_else(|| {
                            InfimumDiagnostic::new(
                                "E064_CONST_EVAL",
                                "resolve",
                                format!("Unknown constant '{name}' in match pattern"),
                                *pspan,
                                "Use a declared 'const', literal, Enum::Variant, or '_' wildcard in match patterns",
                            )
                        })?;
                        match cdef.value {
                            ConstValue::Int(v) | ConstValue::Fixed(v) | ConstValue::Dec64(v) => ResolvedPat::Int(v),
                            ConstValue::Bool(b) => ResolvedPat::Bool(b),
                        }
                    }
                    RawMatchPattern::Path(segs, pspan) => {
                        let enum_hit: Option<(String, String, i64)> = match segs.as_slice() {
                            [head, member] => {
                                if let Some(sym) = self.lookup_enum_sym(None, head, *pspan)? {
                                    if let Some(edef) = self.enums.get(&sym.canonical_name) {
                                        let v = edef.variants.iter().find(|v| v.name == *member).ok_or_else(|| {
                                            InfimumDiagnostic::new(
                                                "E061_UNKNOWN_ENUM_VARIANT",
                                                "resolve",
                                                format!("Enum '{head}' has no variant '{member}'"),
                                                *pspan,
                                                format!("Check the variants declared in 'enum {head}'"),
                                            )
                                        })?;
                                        Some((sym.canonical_name.clone(), member.clone(), v.value))
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                }
                            }
                            [m, ename, member] if self.lookup_namespace(m).is_some() => {
                                if let Some(sym) = self.lookup_enum_sym(Some(m), ename, *pspan)? {
                                    if let Some(edef) = self.enums.get(&sym.canonical_name) {
                                        let v = edef.variants.iter().find(|v| v.name == *member).ok_or_else(|| {
                                            InfimumDiagnostic::new(
                                                "E061_UNKNOWN_ENUM_VARIANT",
                                                "resolve",
                                                format!("Enum '{m}::{ename}' has no variant '{member}'"),
                                                *pspan,
                                                format!("Check the variants declared in 'enum {ename}'"),
                                            )
                                        })?;
                                        Some((sym.canonical_name.clone(), member.clone(), v.value))
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        };
                        if let Some((enum_name, variant, value)) = enum_hit {
                            ResolvedPat::Enum { enum_name, variant, value }
                        } else {
                            match self.resolve_path_const(segs, *pspan)? {
                                ConstValue::Int(v) | ConstValue::Fixed(v) | ConstValue::Dec64(v) => ResolvedPat::Int(v),
                                ConstValue::Bool(b) => ResolvedPat::Bool(b),
                            }
                        }
                    }
                };
                rpats.push(rp);
            }
            let body = self.lower_expr(&arm.body, locals)?;
            resolved_arms.push((rpats, body));
        }

        // Verify exhaustiveness when there is no wildcard arm
        if wildcard_arm_idx.is_none() {
            let mut all_bool = true;
            let mut seen_true = false;
            let mut seen_false = false;
            let mut single_enum: Option<String> = None;
            let mut all_same_enum = true;
            let mut covered_variants: BTreeSet<String> = BTreeSet::new();

            for (pats, _) in &resolved_arms {
                for p in pats {
                    match p {
                        ResolvedPat::Bool(true) => {
                            seen_true = true;
                            all_same_enum = false;
                        }
                        ResolvedPat::Bool(false) => {
                            seen_false = true;
                            all_same_enum = false;
                        }
                        ResolvedPat::Enum {
                            enum_name, variant, ..
                        } => {
                            all_bool = false;
                            match &single_enum {
                                None => single_enum = Some(enum_name.clone()),
                                Some(prev) if prev != enum_name => all_same_enum = false,
                                Some(_) => {}
                            }
                            covered_variants.insert(variant.clone());
                        }
                        ResolvedPat::Int(_) | ResolvedPat::Wildcard => {
                            all_bool = false;
                            all_same_enum = false;
                        }
                    }
                }
            }

            let exhaustive = if all_bool && seen_true && seen_false {
                true
            } else if all_same_enum {
                if let Some(ref ename) = single_enum {
                    if let Some(edef) = self.enums.get(ename) {
                        let missing: Vec<String> = edef
                            .variants
                            .iter()
                            .filter(|v| !covered_variants.contains(&v.name))
                            .map(|v| format!("{ename}::{}", v.name))
                            .collect();
                        if !missing.is_empty() {
                            return Err(InfimumDiagnostic::new(
                                "E063_NON_EXHAUSTIVE_MATCH",
                                "resolve",
                                format!(
                                    "Non-exhaustive 'match' on enum '{ename}': missing variant(s) {}",
                                    missing.join(", ")
                                ),
                                span,
                                "Cover all enum variants or add a wildcard fallback arm '_ => ...'",
                            ));
                        }
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };

            if !exhaustive {
                return Err(InfimumDiagnostic::new(
                    "E063_NON_EXHAUSTIVE_MATCH",
                    "resolve",
                    "Non-exhaustive 'match' expression: missing wildcard fallback '_ => ...'",
                    span,
                    "Add a wildcard fallback arm '_ => ...' (or cover all variants of a single enum / both bool values)",
                ));
            }
        }

        let lowered_scrut = self.lower_expr(scrutinee, locals)?;
        let scrut_var = format!("$match_{}", self.match_counter);
        self.match_counter += 1;

        // Build nested if/else chain from the last arm backwards
        let (_, last_body) = resolved_arms.pop().unwrap();
        let mut acc = last_body;

        for (pats, arm_body) in resolved_arms.into_iter().rev() {
            let mut cond_opt: Option<Expr> = None;
            for p in pats {
                let lit = match p {
                    ResolvedPat::Int(v) | ResolvedPat::Enum { value: v, .. } => Expr::IntLit(v),
                    ResolvedPat::Bool(b) => Expr::BoolLit(b),
                    ResolvedPat::Wildcard => continue,
                };
                let eq = Expr::Binary {
                    op: BinOp::Eq,
                    lhs: Box::new(Expr::Var(scrut_var.clone())),
                    rhs: Box::new(lit),
                };
                cond_opt = Some(match cond_opt {
                    None => eq,
                    Some(prev) => Expr::Binary {
                        op: BinOp::Or,
                        lhs: Box::new(prev),
                        rhs: Box::new(eq),
                    },
                });
            }
            if let Some(cond) = cond_opt {
                acc = Expr::If {
                    cond: Box::new(cond),
                    then_branch: Box::new(arm_body),
                    else_branch: Box::new(acc),
                };
            }
        }

        Ok(Expr::Block {
            stmts: vec![Stmt::Let {
                name: scrut_var,
                mutable: false,
                ty: None,
                value: lowered_scrut,
            }],
            tail: Box::new(acc),
        })
    }
}

pub(super) fn const_overflow(op: &str, span: Span) -> InfimumDiagnostic {
    InfimumDiagnostic::new(
        "E064_CONST_EVAL",
        "const-eval",
        format!("Signed 64-bit overflow evaluating '{op}' in constant expression"),
        span,
        "Keep constant arithmetic within signed 64-bit integer bounds",
    )
}


pub(super) fn rewrite_forma_slot_callbacks<E>(
    node: &mut crate::forma::FormaNode<E>,
    resolver: &ModuleResolver,
) -> Result<(), InfimumDiagnostic> {
    let resolve_cb = |raw: &str, span: Span| -> Result<String, InfimumDiagnostic> {
        if let Some((m, f)) = raw.split_once("::") {
            let Some(sym) = resolver.lookup_fn_sym(Some(m), f, span)? else {
                return Err(InfimumDiagnostic::new(
                    "E065_UNKNOWN_MOD_FN",
                    "resolve",
                    format!("Unknown callback function '{raw}' in Forma Slot"),
                    span,
                    format!("Ensure module '{m}' declares 'pub fn {f}'"),
                ));
            };
            Ok(sym.canonical_name.clone())
        } else if let Some(sym) = resolver.lookup_fn_sym(None, raw, span)? {
            Ok(sym.canonical_name.clone())
        } else if raw.starts_with("$forma_") || raw.starts_with("__forma_") {
            Ok(raw.to_string())
        } else if resolver.tables.len() > 1 {
            let cur_file = &resolver.unit_labels[resolver.cur_uid];
            Err(InfimumDiagnostic::new(
                "E022_UNKNOWN_FUNCTION",
                "resolve",
                format!("{cur_file}: Unknown or unimported Slot callback '{raw}'"),
                span,
                format!("Declare 'fn {raw}(...)' in '{cur_file}' or import a 'pub fn {raw}' with 'use'"),
            ))
        } else {
            Ok(raw.to_string())
        }
    };
    if let Some(ref mut rfn) = node.props.render {
        *rfn = resolve_cb(rfn, node.span)?;
    }
    if let Some(ref mut wfn) = node.props.on_wheel {
        *wfn = resolve_cb(wfn, node.span)?;
    }
    for ch in &mut node.children {
        rewrite_forma_slot_callbacks(ch, resolver)?;
    }
    if let Some((_, ref mut else_nodes)) = node.forma_if {
        for ch in else_nodes {
            rewrite_forma_slot_callbacks(ch, resolver)?;
        }
    }
    Ok(())
}


pub(super) fn infer_and_rewrite_fixed_expr(
    expr: &mut Expr,
    env: &mut BTreeMap<String, Type>,
    fn_rets: &BTreeMap<String, Type>,
) -> Type {
    match expr {
        Expr::IntLit(_) => Type::I64,
        Expr::FixedLit(_) => Type::Fixed,
        Expr::DecLit(_) => Type::Dec64,
        Expr::BoolLit(_) => Type::Bool,
        Expr::StrLit(_) => Type::Str,
        Expr::UnitLit => Type::Unit,
        Expr::Var(n) => env.get(n).cloned().unwrap_or(Type::I64),
        Expr::MemLoad { index, fixed_ty, .. } => {
            infer_and_rewrite_fixed_expr(index, env, fn_rets);
            if *fixed_ty {
                Type::Fixed
            } else {
                Type::I64
            }
        }
        Expr::MemStore { index, value, .. } => {
            infer_and_rewrite_fixed_expr(index, env, fn_rets);
            infer_and_rewrite_fixed_expr(value, env, fn_rets);
            Type::Unit
        }
        Expr::MemLoad64 { index, .. } => {
            infer_and_rewrite_fixed_expr(index, env, fn_rets);
            Type::Dec64
        }
        Expr::MemStore64 { index, value, .. } => {
            infer_and_rewrite_fixed_expr(index, env, fn_rets);
            infer_and_rewrite_fixed_expr(value, env, fn_rets);
            Type::Unit
        }
        Expr::ByteLoad { index, .. } => {
            infer_and_rewrite_fixed_expr(index, env, fn_rets);
            Type::U8
        }
        Expr::ByteStore { index, value, .. } => {
            infer_and_rewrite_fixed_expr(index, env, fn_rets);
            infer_and_rewrite_fixed_expr(value, env, fn_rets);
            Type::Unit
        }
        Expr::Unary { op, expr: inner } => {
            let t = infer_and_rewrite_fixed_expr(inner, env, fn_rets);
            match op {
                UnaryOp::Neg => t,
                UnaryOp::Not => Type::Bool,
                UnaryOp::IntToFixed | UnaryOp::RawToFixed => Type::Fixed,
                UnaryOp::FixedToInt | UnaryOp::FixedToRaw => Type::I64,
                UnaryOp::IntToDec64 | UnaryOp::RawToDec64 => Type::Dec64,
                UnaryOp::Dec64ToInt | UnaryOp::Dec64ToRaw => Type::I64,
                UnaryOp::ToU8 => Type::U8,
            }
        }
        Expr::Binary { op, lhs, rhs } => {
            let lt = infer_and_rewrite_fixed_expr(lhs, env, fn_rets);
            let rt = infer_and_rewrite_fixed_expr(rhs, env, fn_rets);
            if lt == Type::Fixed && rt == Type::Fixed {
                if *op == BinOp::Mul {
                    *op = BinOp::FixedMul;
                } else if *op == BinOp::Div {
                    *op = BinOp::FixedDiv;
                }
            } else if lt == Type::Dec64 && rt == Type::Dec64 {
                if *op == BinOp::Mul {
                    *op = BinOp::DecMul;
                } else if *op == BinOp::Div {
                    *op = BinOp::DecDiv;
                }
            }
            match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::And | BinOp::Or => Type::Bool,
                BinOp::FixedMul | BinOp::FixedDiv => Type::Fixed,
                BinOp::DecMul | BinOp::DecDiv => Type::Dec64,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                    if lt == Type::Fixed || rt == Type::Fixed {
                        Type::Fixed
                    } else if lt == Type::Dec64 || rt == Type::Dec64 {
                        Type::Dec64
                    } else {
                        Type::I64
                    }
                }
                _ => Type::I64,
            }
        }
        Expr::If { cond, then_branch, else_branch } => {
            infer_and_rewrite_fixed_expr(cond, env, fn_rets);
            let tt = infer_and_rewrite_fixed_expr(then_branch, env, fn_rets);
            let _ = infer_and_rewrite_fixed_expr(else_branch, env, fn_rets);
            tt
        }
        Expr::Call { target, args } => {
            let mut arg_types = Vec::with_capacity(args.len());
            for a in args.iter_mut() {
                arg_types.push(infer_and_rewrite_fixed_expr(a, env, fn_rets));
            }
            if let TargetRef::Named(n) = target {
                if (n == "ui_int" || n.ends_with("__ui_int"))
                    && args.len() == 7
                    && arg_types.get(2) == Some(&Type::Fixed)
                {
                    let rewritten = format!("{}ui_fixed", &n[..n.len() - "ui_int".len()]);
                    *target = TargetRef::Named(rewritten);
                    args.insert(3, Expr::IntLit(2));
                } else if (n == "ui_int_width" || n.ends_with("__ui_int_width"))
                    && args.len() == 3
                    && arg_types.first() == Some(&Type::Fixed)
                {
                    let rewritten = format!("{}ui_fixed_width", &n[..n.len() - "ui_int_width".len()]);
                    *target = TargetRef::Named(rewritten);
                    args.insert(1, Expr::IntLit(2));
                }
            }
            match target {
                TargetRef::Named(n) => fn_rets.get(n).cloned().unwrap_or(Type::I64),
                _ => Type::I64,
            }
        }
        Expr::Perform { args, .. } => {
            for a in args {
                infer_and_rewrite_fixed_expr(a, env, fn_rets);
            }
            Type::Unit
        }
        Expr::SecretWrap(inner) => Type::Secret(Box::new(infer_and_rewrite_fixed_expr(inner, env, fn_rets))),
        Expr::Reveal { expr: inner, .. } => match infer_and_rewrite_fixed_expr(inner, env, fn_rets) {
            Type::Secret(t) => *t,
            other => other,
        },
        Expr::TupleLit(elems) => Type::Tuple(
            elems
                .iter_mut()
                .map(|e| infer_and_rewrite_fixed_expr(e, env, fn_rets))
                .collect(),
        ),
        Expr::TupleField { expr: inner, index } => match infer_and_rewrite_fixed_expr(inner, env, fn_rets) {
            Type::Tuple(ts) => ts.get(*index).cloned().unwrap_or(Type::I64),
            _ => Type::I64,
        },
        Expr::SliceLit { ptr, len, elem_ty } => {
            infer_and_rewrite_fixed_expr(ptr, env, fn_rets);
            infer_and_rewrite_fixed_expr(len, env, fn_rets);
            Type::Slice(Box::new(elem_ty.clone()))
        }
        Expr::SlicePtr(inner) | Expr::SliceLen(inner) => {
            infer_and_rewrite_fixed_expr(inner, env, fn_rets);
            Type::I64
        }
        Expr::StrToBytes(inner) => {
            infer_and_rewrite_fixed_expr(inner, env, fn_rets);
            Type::Slice(Box::new(Type::U8))
        }
        Expr::StrFromBytes(inner) => {
            infer_and_rewrite_fixed_expr(inner, env, fn_rets);
            Type::Str
        }
        Expr::BoundsCheck { index, len, .. } => {
            infer_and_rewrite_fixed_expr(index, env, fn_rets);
            infer_and_rewrite_fixed_expr(len, env, fn_rets);
            Type::I64
        }
        Expr::RangeCheck { lo, hi, len } => {
            infer_and_rewrite_fixed_expr(lo, env, fn_rets);
            infer_and_rewrite_fixed_expr(hi, env, fn_rets);
            infer_and_rewrite_fixed_expr(len, env, fn_rets);
            Type::I64
        }
        Expr::OptionSome { value, inner_ty } => {
            let vt = infer_and_rewrite_fixed_expr(value, env, fn_rets);
            if *inner_ty == Type::I64 && vt != Type::I64 {
                *inner_ty = vt.clone();
            }
            Type::Option(Box::new(inner_ty.clone()))
        }
        Expr::OptionNone { inner_ty } => Type::Option(Box::new(inner_ty.clone())),
        Expr::ResultOk { value, ok_ty } => {
            let vt = infer_and_rewrite_fixed_expr(value, env, fn_rets);
            if *ok_ty == Type::I64 && vt != Type::I64 {
                *ok_ty = vt.clone();
            }
            Type::Result(Box::new(ok_ty.clone()))
        }
        Expr::ResultErr { code, ok_ty } => {
            infer_and_rewrite_fixed_expr(code, env, fn_rets);
            Type::Result(Box::new(ok_ty.clone()))
        }
        Expr::MatchTagged {
            scrutinee,
            ok_binding,
            ok_body,
            err_binding,
            err_body,
        } => {
            let st = infer_and_rewrite_fixed_expr(scrutinee, env, fn_rets);
            let inner_ty = match st {
                Type::Option(t) | Type::Result(t) => *t,
                _ => Type::I64,
            };
            let mut ok_env = env.clone();
            if let Some(b) = ok_binding {
                ok_env.insert(b.clone(), inner_ty);
            }
            let t_ok = infer_and_rewrite_fixed_expr(ok_body, &mut ok_env, fn_rets);

            let mut err_env = env.clone();
            if let Some(b) = err_binding {
                err_env.insert(b.clone(), Type::I64);
            }
            let t_err = infer_and_rewrite_fixed_expr(err_body, &mut err_env, fn_rets);
            if matches!(ok_body.as_ref(), Expr::Return(_)) {
                t_err
            } else {
                t_ok
            }
        }
        Expr::Return(inner) => infer_and_rewrite_fixed_expr(inner, env, fn_rets),
        Expr::Block { stmts, tail } => {
            let mut inner_env = env.clone();
            infer_and_rewrite_fixed_stmts(stmts, &mut inner_env, fn_rets);
            infer_and_rewrite_fixed_expr(tail, &mut inner_env, fn_rets)
        }
    }
}

pub(super) fn infer_and_rewrite_fixed_stmts(
    stmts: &mut [Stmt],
    env: &mut BTreeMap<String, Type>,
    fn_rets: &BTreeMap<String, Type>,
) {
    for s in stmts {
        match s {
            Stmt::Let { name, ty, value, .. } => {
                let vt = infer_and_rewrite_fixed_expr(value, env, fn_rets);
                env.insert(name.clone(), ty.clone().unwrap_or(vt));
            }
            Stmt::LetTuple { names, value } => {
                let vt = infer_and_rewrite_fixed_expr(value, env, fn_rets);
                if let Type::Tuple(ts) = vt {
                    for (i, (n, _)) in names.iter().enumerate() {
                        env.insert(n.clone(), ts.get(i).cloned().unwrap_or(Type::I64));
                    }
                } else {
                    for (n, _) in names {
                        env.insert(n.clone(), Type::I64);
                    }
                }
            }
            Stmt::Assign { value, .. } | Stmt::Expr(value) => {
                infer_and_rewrite_fixed_expr(value, env, fn_rets);
            }
            Stmt::While { cond, body, .. } => {
                infer_and_rewrite_fixed_expr(cond, env, fn_rets);
                let mut loop_env = env.clone();
                infer_and_rewrite_fixed_stmts(body, &mut loop_env, fn_rets);
            }
        }
    }
}

pub(super) fn resolve_fixed_ops_in_fns(functions: &mut [FnDef]) {
    let mut fn_rets = BTreeMap::new();
    for f in functions.iter() {
        fn_rets.insert(f.name.clone(), f.ret_type.clone());
    }
    for f in functions.iter_mut() {
        let mut env = BTreeMap::new();
        for p in &f.params {
            env.insert(p.name.clone(), p.ty.clone());
        }
        for r in &mut f.requires {
            infer_and_rewrite_fixed_expr(r, &mut env, &fn_rets);
        }
        let mut ens_env = env.clone();
        ens_env.insert("result".to_string(), f.ret_type.clone());
        for e in &mut f.ensures {
            infer_and_rewrite_fixed_expr(e, &mut ens_env, &fn_rets);
        }
        infer_and_rewrite_fixed_expr(&mut f.body, &mut env, &fn_rets);
    }
}

fn attach_forma_visible_expr(
    mut node: crate::forma::FormaNode<Expr>,
    cond: Expr,
) -> crate::forma::FormaNode<Expr> {
    node.props.visible = match node.props.visible {
        Some(prev) => Some(Expr::Binary {
            op: BinOp::And,
            lhs: Box::new(cond),
            rhs: Box::new(prev),
        }),
        None => Some(cond),
    };
    node
}

pub(super) fn expand_and_lower_forma_node(
    mut node: crate::forma::FormaNode<RawExpr>,
    defs: &BTreeMap<String, (UnitId, crate::forma::FormaDef<RawExpr>)>,
    resolver: &mut ModuleResolver,
    visiting: &mut Vec<String>,
    param_locals: &mut Vec<BTreeSet<String>>,
) -> Result<Vec<crate::forma::FormaNode<Expr>>, InfimumDiagnostic> {
    // 1. Conditional UI: `if cond { then... } [else { else... }]`
    if let Some((cond_raw, else_nodes)) = node.forma_if.take() {
        let cond_expr = resolver.lower_expr(&cond_raw, param_locals)?;
        let mut out = Vec::new();
        for ch in node.children {
            for exp in expand_and_lower_forma_node(ch, defs, resolver, visiting, param_locals)? {
                out.push(attach_forma_visible_expr(exp, cond_expr.clone()));
            }
        }
        if !else_nodes.is_empty() {
            let neg_cond = Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(cond_expr),
            };
            for ch in else_nodes {
                for exp in
                    expand_and_lower_forma_node(ch, defs, resolver, visiting, param_locals)?
                {
                    out.push(attach_forma_visible_expr(exp, neg_cond.clone()));
                }
            }
        }
        return Ok(out);
    }

    // 2. Static unrolled loop: `for i in start..end { body... }`
    if let Some((var, start_expr, end_expr, inclusive)) = node.forma_for.take() {
        let sv = resolver.eval_const_i64(&start_expr, node.span, "forma 'for' start")?;
        let ev = resolver.eval_const_i64(&end_expr, node.span, "forma 'for' end")?;
        let hi = if inclusive { ev } else { ev.saturating_sub(1) };
        let count = if hi >= sv { hi - sv + 1 } else { 0 };
        if count > 256 {
            return Err(InfimumDiagnostic::new(
                "E094_FORMA_FOR_TOO_LARGE",
                "forma-expand",
                format!("Forma 'for' loop unrolls to {count} iterations (max 256)"),
                node.span,
                "Use a smaller static range (<= 256) or a custom Slot(render: ...) for large dynamic lists",
            ));
        }
        let mut out = Vec::new();
        for k in sv..=hi {
            let prev_sub = resolver.forma_subst.insert(var.clone(), Expr::IntLit(k));
            for ch in &node.children {
                out.extend(expand_and_lower_forma_node(
                    ch.clone(),
                    defs,
                    resolver,
                    visiting,
                    param_locals,
                )?);
            }
            if let Some(old) = prev_sub {
                resolver.forma_subst.insert(var.clone(), old);
            } else {
                resolver.forma_subst.remove(&var);
            }
        }
        return Ok(out);
    }

    // 3. Nested custom `forma` component call: `ScoreCard("You", score)` or `m::ScoreCard(...)`
    //    Lexical hygiene: lower arguments in CALLER's unit scope, then switch to TARGET's unit
    //    scope to expand & lower the component body with pre-lowered argument substitutions.
    if let Some((comp_name, args)) = node.component_call.take() {
        let resolved_sym = if let Some((m, fname)) = comp_name.split_once("::") {
            resolver.lookup_forma_sym(Some(m), fname, node.span)?
        } else {
            resolver.lookup_forma_sym(None, &comp_name, node.span)?
        };
        let target_entry = resolved_sym
            .and_then(|s| defs.get(&s.canonical_name).map(|e| (s.canonical_name.clone(), e)));
        let Some((target_canon, (target_uid, target_def))) = target_entry else {
            return Err(InfimumDiagnostic::new(
                "E091_FORMA_SYNTAX",
                "forma-expand",
                format!("Unknown Forma node or component '{comp_name}'"),
                node.span,
                "Use a built-in node (Box, Col, Row, Stack, Scroll, Overlay, Button, Dropdown, Spacer, Divider, Rect, Slot, Text) or declare 'forma Name(...)'",
            ));
        };
        if visiting.iter().any(|v| v == &target_canon) {
            return Err(InfimumDiagnostic::new(
                "E095_FORMA_COMPONENT_CYCLE",
                "forma-expand",
                format!("Recursive Forma component cycle detected involving '{comp_name}'"),
                node.span,
                "Forma component trees must be statically acyclic",
            ));
        }
        if args.len() != target_def.params.len() {
            return Err(InfimumDiagnostic::new(
                "E096_FORMA_COMPONENT_ARITY",
                "forma-expand",
                format!(
                    "Forma component '{comp_name}' expects {} argument(s), got {}",
                    target_def.params.len(),
                    args.len()
                ),
                node.span,
                "Match the arguments passed to the nested Forma component",
            ));
        }
        let mut new_subst = BTreeMap::new();
        for (param, arg_raw) in target_def.params.iter().zip(&args) {
            let lowered_arg = resolver.lower_expr(arg_raw, param_locals)?;
            new_subst.insert(param.name.clone(), lowered_arg);
        }
        let prev_uid = resolver.cur_uid;
        let prev_subst = std::mem::replace(&mut resolver.forma_subst, new_subst);
        let mut target_locals: Vec<BTreeSet<String>> = vec![BTreeSet::new()];
        resolver.cur_uid = *target_uid;
        visiting.push(target_canon);
        let expanded = expand_and_lower_forma_node(
            target_def.root.clone(),
            defs,
            resolver,
            visiting,
            &mut target_locals,
        );
        visiting.pop();
        resolver.cur_uid = prev_uid;
        resolver.forma_subst = prev_subst;
        return expanded;
    }

    // 4. Regular built-in Forma node: lower props in current unit scope & recursively lower children
    let lowered_props = node
        .props
        .try_map(&mut |e| resolver.lower_expr(&e, param_locals))?;
    let mut new_children = Vec::with_capacity(node.children.len());
    for ch in node.children {
        new_children.extend(expand_and_lower_forma_node(
            ch,
            defs,
            resolver,
            visiting,
            param_locals,
        )?);
    }
    Ok(vec![crate::forma::FormaNode {
        kind: node.kind,
        props: lowered_props,
        children: new_children,
        span: node.span,
        component_call: None,
        forma_for: None,
        forma_if: None,
    }])
}
