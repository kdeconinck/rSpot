// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! AST and IR reference traversal helpers for collecting referenced sources and defines.
use std::collections::BTreeSet;

use rspot_core::{DefinitionAst, ExprAst, JoinExemptionAst, WhereExpr};

pub(super) fn collect_expr_sources(expr: &WhereExpr, out: &mut BTreeSet<String>) {
    match expr {
        WhereExpr::String(_) | WhereExpr::Int(_) | WhereExpr::Bool(_) | WhereExpr::Capture(_) => {}
        WhereExpr::Not(inner) => collect_expr_sources(inner, out),
        WhereExpr::Compare { left, right, .. }
        | WhereExpr::And(left, right)
        | WhereExpr::Or(left, right)
        | WhereExpr::Concat(left, right)
        | WhereExpr::Sub(left, right) => {
            collect_expr_sources(left, out);
            collect_expr_sources(right, out);
        }
        WhereExpr::In { value, items, .. } => {
            collect_expr_sources(value, out);
            for item in items {
                collect_expr_sources(item, out);
            }
        }
        WhereExpr::Call { receiver, args, .. } => {
            collect_expr_sources(receiver, out);
            for arg in args {
                collect_expr_sources(arg, out);
            }
        }
        WhereExpr::Contains { .. } | WhereExpr::Count { .. } | WhereExpr::ItemCount { .. } | WhereExpr::Format(_) => {}
        WhereExpr::Quantify { predicate, .. } => collect_expr_sources(predicate, out),
        WhereExpr::Item { index, .. } => collect_expr_sources(index, out),
        WhereExpr::ExistsFact { query }
        | WhereExpr::CountFact { query }
        | WhereExpr::SumFact { query, .. }
        | WhereExpr::LookupFact { query, .. } => {
            out.insert(query.source.clone());
        }
        WhereExpr::Resolve { text, query } => {
            collect_expr_sources(text, out);
            out.insert(query.source.clone());
        }
    }
}

pub(super) fn collect_file_defines(ast: &DefinitionAst, out: &mut BTreeSet<String>) {
    for decl in &ast.defines {
        collect_ast_defines(&decl.body, out);
    }
    for src in ast.all_sources() {
        for fact in &src.fact_decls {
            for field in &fact.computed {
                collect_ast_defines(&field.expr, out);
            }
        }
        for rule in &src.rules {
            if let Some(expr) = &rule.filter {
                collect_ast_defines(expr, out);
            }
        }
        for rule in &src.fact_rules {
            if let Some(expr) = &rule.filter {
                collect_ast_defines(expr, out);
            }
        }
    }
    for rule in &ast.derive_rules {
        if let Some(expr) = &rule.filter {
            collect_ast_defines(expr, out);
        }
        for field in &rule.computed {
            collect_ast_defines(&field.expr, out);
        }
    }
    for rule in &ast.join_rules {
        for exemption in &rule.exemptions {
            if let JoinExemptionAst::Condition(expr) = exemption {
                collect_ast_defines(expr, out);
            }
        }
    }
    for rule in &ast.group_rules {
        collect_ast_defines(&rule.filter, out);
    }
    for rule in &ast.query_rules {
        if let Some(expr) = &rule.filter {
            collect_ast_defines(expr, out);
        }
    }
}

fn collect_ast_defines(expr: &ExprAst, out: &mut BTreeSet<String>) {
    match expr {
        ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Capture { .. }
        | ExprAst::Contains { .. }
        | ExprAst::Count { .. }
        | ExprAst::GroupCount { .. }
        | ExprAst::GroupSum { .. }
        | ExprAst::ItemCount { .. }
        | ExprAst::ExistsFact { .. }
        | ExprAst::CountFact { .. }
        | ExprAst::SumFact { .. }
        | ExprAst::LookupFact { .. }
        | ExprAst::Format { .. } => {}
        ExprAst::Not(inner) => collect_ast_defines(inner, out),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            collect_ast_defines(left, out);
            collect_ast_defines(right, out);
        }
        ExprAst::In { value, items, .. } => {
            collect_ast_defines(value, out);
            for item in items {
                collect_ast_defines(item, out);
            }
        }
        ExprAst::Call { receiver, args, .. } => {
            collect_ast_defines(receiver, out);
            for arg in args {
                collect_ast_defines(arg, out);
            }
        }
        ExprAst::Quantify { predicate, .. } => collect_ast_defines(predicate, out),
        ExprAst::Item { index, .. } => collect_ast_defines(index, out),
        ExprAst::Resolve { text, .. } => collect_ast_defines(text, out),
        ExprAst::CallDefine { name, args, .. } => {
            out.insert(name.clone());
            for arg in args {
                collect_ast_defines(arg, out);
            }
        }
    }
}

pub(super) fn collect_file_source_refs(ast: &DefinitionAst, out: &mut BTreeSet<String>) {
    for src in ast.all_sources() {
        for fact in &src.fact_decls {
            for field in &fact.computed {
                collect_ast_sources(&field.expr, out);
            }
        }
        for rule in &src.rules {
            if let Some(expr) = &rule.filter {
                collect_ast_sources(expr, out);
            }
        }
        for rule in &src.fact_rules {
            if let Some(expr) = &rule.filter {
                collect_ast_sources(expr, out);
            }
        }
    }
    for rule in &ast.derive_rules {
        out.insert(rule.left.source_name.clone());
        out.insert(rule.right.source_name.clone());
        for union in &rule.unions {
            out.insert(union.source_name.clone());
        }
        if let Some(expr) = &rule.filter {
            collect_ast_sources(expr, out);
        }
        for field in &rule.computed {
            collect_ast_sources(&field.expr, out);
        }
    }
    for rule in &ast.join_rules {
        out.insert(rule.left.source_name.clone());
        out.insert(rule.right.source_name.clone());
        for exemption in &rule.exemptions {
            match exemption {
                JoinExemptionAst::Related { fact, .. } => {
                    out.insert(fact.source_name.clone());
                }
                JoinExemptionAst::Condition(expr) => collect_ast_sources(expr, out),
            }
        }
    }
    for rule in &ast.group_rules {
        out.insert(rule.target.source_name.clone());
        collect_ast_sources(&rule.filter, out);
    }
    for rule in &ast.query_rules {
        out.insert(rule.target.source_name.clone());
        if let Some(expr) = &rule.filter {
            collect_ast_sources(expr, out);
        }
    }
    for rule in &ast.require_any_rules {
        out.insert(rule.target.source_name.clone());
    }
}

fn collect_ast_sources(expr: &ExprAst, out: &mut BTreeSet<String>) {
    match expr {
        ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Capture { .. }
        | ExprAst::Contains { .. }
        | ExprAst::Count { .. }
        | ExprAst::GroupSum { .. }
        | ExprAst::ItemCount { .. }
        | ExprAst::Format { .. } => {}
        ExprAst::GroupCount { fact: Some(fact), .. } => {
            out.insert(fact.source_name.clone());
        }
        ExprAst::GroupCount { fact: None, .. } => {}
        ExprAst::Not(inner) => collect_ast_sources(inner, out),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            collect_ast_sources(left, out);
            collect_ast_sources(right, out);
        }
        ExprAst::In { value, items, .. } => {
            collect_ast_sources(value, out);
            for item in items {
                collect_ast_sources(item, out);
            }
        }
        ExprAst::Call { receiver, args, .. } => {
            collect_ast_sources(receiver, out);
            for arg in args {
                collect_ast_sources(arg, out);
            }
        }
        ExprAst::CallDefine { args, .. } => {
            for arg in args {
                collect_ast_sources(arg, out);
            }
        }
        ExprAst::Quantify { predicate, .. } => collect_ast_sources(predicate, out),
        ExprAst::Item { index, .. } => collect_ast_sources(index, out),
        ExprAst::ExistsFact { query }
        | ExprAst::CountFact { query }
        | ExprAst::SumFact { query, .. }
        | ExprAst::LookupFact { query, .. } => {
            out.insert(query.target.source_name.clone());
        }
        ExprAst::Resolve { text, target, .. } => {
            collect_ast_sources(text, out);
            out.insert(target.source_name.clone());
        }
    }
}
