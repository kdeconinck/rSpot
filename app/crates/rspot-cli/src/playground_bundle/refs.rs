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
            collect_expr_slice_sources(items, out);
        }
        WhereExpr::Call { receiver, args, .. } => {
            collect_expr_sources(receiver, out);
            collect_expr_slice_sources(args, out);
        }
        WhereExpr::Contains { .. }
        | WhereExpr::Count { .. }
        | WhereExpr::ItemCount { .. }
        | WhereExpr::HasComment { .. }
        | WhereExpr::Format(_) => {}
        WhereExpr::Quantify { predicate, .. } | WhereExpr::QuantifyPattern { predicate, .. } => {
            collect_expr_sources(predicate, out)
        }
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

fn collect_expr_slice_sources(exprs: &[WhereExpr], out: &mut BTreeSet<String>) {
    for expr in exprs {
        collect_expr_sources(expr, out);
    }
}

pub(super) fn collect_file_defines(ast: &DefinitionAst, out: &mut BTreeSet<String>) {
    for decl in &ast.defines {
        collect_ast_defines(&decl.body, out);
    }

    for src in ast.all_sources() {
        collect_source_defines(src, out);
    }

    for rule in &ast.derive_rules {
        collect_opt_ast_defines(rule.filter.as_ref(), out);

        for field in &rule.computed {
            collect_ast_defines(&field.expr, out);
        }
    }

    for rule in &ast.join_rules {
        collect_join_exemption_defines(&rule.exemptions, out);
    }

    for rule in &ast.group_rules {
        collect_ast_defines(&rule.filter, out);
    }

    for rule in &ast.query_rules {
        collect_opt_ast_defines(rule.filter.as_ref(), out);
    }
}

fn collect_source_defines(src: &rspot_core::SourceAst, out: &mut BTreeSet<String>) {
    for fact in &src.fact_decls {
        for field in &fact.computed {
            collect_ast_defines(&field.expr, out);
        }
    }

    for rule in &src.rules {
        collect_opt_ast_defines(rule.filter.as_ref(), out);
    }

    for rule in &src.fact_rules {
        collect_opt_ast_defines(rule.filter.as_ref(), out);
    }
}

fn collect_join_exemption_defines(exemptions: &[JoinExemptionAst], out: &mut BTreeSet<String>) {
    for exemption in exemptions {
        if let JoinExemptionAst::Condition(expr) = exemption {
            collect_ast_defines(expr, out);
        }
    }
}

fn collect_opt_ast_defines(expr: Option<&ExprAst>, out: &mut BTreeSet<String>) {
    if let Some(expr) = expr {
        collect_ast_defines(expr, out);
    }
}

fn collect_ast_defines_slice(exprs: &[ExprAst], out: &mut BTreeSet<String>) {
    for expr in exprs {
        collect_ast_defines(expr, out);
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
        | ExprAst::HasComment { .. }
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
            collect_ast_defines_slice(items, out);
        }
        ExprAst::Call { receiver, args, .. } => {
            collect_ast_defines(receiver, out);
            collect_ast_defines_slice(args, out);
        }
        ExprAst::Quantify { predicate, .. } | ExprAst::QuantifyPattern { predicate, .. } => {
            collect_ast_defines(predicate, out)
        }
        ExprAst::Item { index, .. } => collect_ast_defines(index, out),
        ExprAst::Resolve { text, .. } => collect_ast_defines(text, out),
        ExprAst::CallDefine { name, args, .. } => {
            out.insert(name.clone());
            collect_ast_defines_slice(args, out);
        }
    }
}

pub(super) fn collect_file_source_refs(ast: &DefinitionAst, out: &mut BTreeSet<String>) {
    for src in ast.all_sources() {
        collect_source_item_refs(src, out);
    }

    for rule in &ast.derive_rules {
        out.insert(rule.left.source_name.clone());
        out.insert(rule.right.source_name.clone());
        out.extend(rule.unions.iter().map(|union| union.source_name.clone()));
        collect_opt_ast_sources(rule.filter.as_ref(), out);

        for field in &rule.computed {
            collect_ast_sources(&field.expr, out);
        }
    }

    for rule in &ast.join_rules {
        collect_join_source_refs(rule, out);
    }

    for rule in &ast.group_rules {
        out.insert(rule.target.source_name.clone());
        collect_ast_sources(&rule.filter, out);
    }

    for rule in &ast.query_rules {
        out.insert(rule.target.source_name.clone());
        collect_opt_ast_sources(rule.filter.as_ref(), out);
    }

    for rule in &ast.require_any_rules {
        out.insert(rule.target.source_name.clone());
    }
}

fn collect_source_item_refs(src: &rspot_core::SourceAst, out: &mut BTreeSet<String>) {
    for fact in &src.fact_decls {
        for field in &fact.computed {
            collect_ast_sources(&field.expr, out);
        }
    }

    for rule in &src.rules {
        collect_opt_ast_sources(rule.filter.as_ref(), out);
    }

    for rule in &src.fact_rules {
        collect_opt_ast_sources(rule.filter.as_ref(), out);
    }
}

fn collect_join_source_refs(rule: &rspot_core::JoinRuleAst, out: &mut BTreeSet<String>) {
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

fn collect_opt_ast_sources(expr: Option<&ExprAst>, out: &mut BTreeSet<String>) {
    if let Some(expr) = expr {
        collect_ast_sources(expr, out);
    }
}

fn collect_ast_sources_slice(exprs: &[ExprAst], out: &mut BTreeSet<String>) {
    for expr in exprs {
        collect_ast_sources(expr, out);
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
        | ExprAst::HasComment { .. }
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
            collect_ast_sources_slice(items, out);
        }
        ExprAst::Call { receiver, args, .. } => {
            collect_ast_sources(receiver, out);
            collect_ast_sources_slice(args, out);
        }
        ExprAst::CallDefine { args, .. } => collect_ast_sources_slice(args, out),
        ExprAst::Quantify { predicate, .. } | ExprAst::QuantifyPattern { predicate, .. } => {
            collect_ast_sources(predicate, out)
        }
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
