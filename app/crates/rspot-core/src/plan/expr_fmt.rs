// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Formats parsed expression AST nodes and `define` declarations into readable source syntax.
use super::CompiledDefine;
use crate::{CmpOp, ExprAst, PatternItemAst, QuantifierKind};

/// Formats a compiled `define` declaration as `name(params...) = body`.
pub fn format_define(def: &CompiledDefine) -> String {
    format!(
        "{}({}) = {}",
        def.name,
        def.params.join(", "),
        format_expr_ast(&def.body)
    )
}

/// Formats an [`ExprAst`] expression back into readable rSpot syntax.
pub fn format_expr_ast(expr: &ExprAst) -> String {
    format_expr_prec(expr, 0)
}

fn format_expr_prec(expr: &ExprAst, parent_prec: u8) -> String {
    match expr {
        ExprAst::String(text) => quote_string(text),
        ExprAst::Int(num) => num.to_string(),
        ExprAst::Bool(flag) => flag.to_string(),
        ExprAst::Capture { name, .. } => name.clone(),
        ExprAst::Not(inner) => format!("!{}", format_expr_prec(inner, 5)),
        ExprAst::Or(left, right) => wrap_prec(
            parent_prec,
            1,
            format!("{} || {}", format_expr_prec(left, 1), format_expr_prec(right, 2)),
        ),
        ExprAst::And(left, right) => wrap_prec(
            parent_prec,
            2,
            format!("{} && {}", format_expr_prec(left, 2), format_expr_prec(right, 3)),
        ),
        ExprAst::Compare { op, left, right } => wrap_prec(
            parent_prec,
            3,
            format!(
                "{} {} {}",
                format_expr_prec(left, 4),
                cmp_symbol(*op),
                format_expr_prec(right, 4)
            ),
        ),
        ExprAst::In { value, items, negated } => {
            let kw = if *negated { "not in" } else { "in" };
            let list: Vec<String> = items.iter().map(|item| format_expr_prec(item, 4)).collect();
            wrap_prec(
                parent_prec,
                3,
                format!("{} {kw} ({})", format_expr_prec(value, 4), list.join(", ")),
            )
        }
        ExprAst::Concat(left, right) => wrap_prec(
            parent_prec,
            4,
            format!("{} + {}", format_expr_prec(left, 4), format_expr_prec(right, 5)),
        ),
        ExprAst::Sub(left, right) => wrap_prec(
            parent_prec,
            4,
            format!("{} - {}", format_expr_prec(left, 4), format_expr_prec(right, 5)),
        ),
        ExprAst::Call {
            receiver, method, args, ..
        } => {
            let rendered_args: Vec<String> = args.iter().map(format_expr_ast).collect();
            format!(
                "{}.{}({})",
                format_expr_prec(receiver, 6),
                method.name(),
                rendered_args.join(", ")
            )
        }
        ExprAst::CallDefine { name, args, .. } => {
            let rendered_args: Vec<String> = args.iter().map(format_expr_ast).collect();
            format!("{name}({})", rendered_args.join(", "))
        }
        ExprAst::Contains {
            target,
            pattern,
            negated,
            ..
        } => {
            let kw = if *negated { "does not contain" } else { "contains" };
            let pat: Vec<String> = pattern.iter().map(format_pattern_item).collect();
            format!("{target} {kw} ({})", pat.join(" "))
        }
        ExprAst::Count { target, pattern, .. } => {
            let pat: Vec<String> = pattern.iter().map(format_pattern_item).collect();
            format!("count({target}, {})", pat.join(" "))
        }
        ExprAst::GroupCount { fact: None, .. } => "count()".to_string(),
        ExprAst::GroupCount { fact: Some(fact), .. } => format!("count({}.{})", fact.source_name, fact.fact_name),
        ExprAst::GroupSum { field, .. } => format!("sum({})", field.value),
        ExprAst::Quantify {
            kind,
            var,
            target,
            separator,
            predicate,
            ..
        } => {
            let kw = match kind {
                QuantifierKind::All => "all",
                QuantifierKind::Any => "any",
                QuantifierKind::None => "none",
            };
            format!(
                "{kw} {var} in {target} by {} ({})",
                quote_string(separator),
                format_expr_ast(predicate)
            )
        }
        ExprAst::Item {
            target,
            separator,
            index,
            ..
        } => format!(
            "item({target}, {}, {})",
            quote_string(separator),
            format_expr_ast(index)
        ),
        ExprAst::ItemCount { target, separator, .. } => format!("item_count({target}, {})", quote_string(separator)),
        ExprAst::ExistsFact { query } => format!("exists {}", format_query(query)),
        ExprAst::CountFact { query } => format!("count({})", format_query(query)),
        ExprAst::SumFact { query, field } => format!("sum({}, {})", format_query(query), field.value),
        ExprAst::LookupFact { query, field } => format!("lookup({}, {})", format_query(query), field.value),
        ExprAst::Format { template } => format!("format({})", quote_string(&template.value)),
        ExprAst::Resolve {
            text,
            target,
            key,
            value,
            open,
            close,
        } => {
            let base = format!(
                "resolve({}, matching {}.{} on ({}), {}",
                format_expr_ast(text),
                target.source_name,
                target.fact_name,
                key.value,
                value.value
            );
            match (open, close) {
                (Some(open), Some(close)) => {
                    format!("{base}, {}, {})", quote_string(&open.value), quote_string(&close.value))
                }
                _ => format!("{base})"),
            }
        }
    }
}

fn wrap_prec(parent_prec: u8, self_prec: u8, text: String) -> String {
    if self_prec < parent_prec {
        format!("({text})")
    } else {
        text
    }
}

fn cmp_symbol(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "==",
        CmpOp::NotEq => "!=",
        CmpOp::Lt => "<",
        CmpOp::LtEq => "<=",
        CmpOp::Gt => ">",
        CmpOp::GtEq => ">=",
    }
}

fn format_query(query: &crate::CrossFactQueryAst) -> String {
    let rel = match query.relation {
        crate::JoinRelation::Matching => "matching",
        crate::JoinRelation::Within => "within",
        crate::JoinRelation::Before => "before",
        crate::JoinRelation::After => "after",
        crate::JoinRelation::SameLine => "same line as",
        crate::JoinRelation::Adjacent => "adjacent to",
    };
    let target = format!("{}.{}", query.target.source_name, query.target.fact_name);
    if query.on.is_empty() {
        format!("{rel} {target}")
    } else {
        let pairs: Vec<String> = query
            .on
            .iter()
            .map(|pair| {
                if pair.left.value == pair.right.value {
                    pair.left.value.clone()
                } else {
                    format!("{} == {}", pair.left.value, pair.right.value)
                }
            })
            .collect();
        format!("{rel} {target} on ({})", pairs.join(", "))
    }
}

fn format_pattern_item(item: &PatternItemAst) -> String {
    match item {
        PatternItemAst::Literal(lit) => quote_string(&lit.value),
        PatternItemAst::Builtin { kind, .. } => format!("{kind:?}").to_lowercase(),
        PatternItemAst::Named { name, .. } => name.clone(),
        PatternItemAst::Ellipsis { .. } => "...".to_string(),
        PatternItemAst::Seq(items) => items.iter().map(format_pattern_item).collect::<Vec<_>>().join(" "),
        PatternItemAst::Alt(branches) => {
            let parts: Vec<String> = branches.iter().map(format_pattern_item).collect();
            format!("({})", parts.join(" | "))
        }
        PatternItemAst::Optional(inner) => format!("{}?", format_pattern_item(inner)),
        PatternItemAst::ZeroOrMore(inner) => format!("{}*", format_pattern_item(inner)),
        PatternItemAst::OneOrMore(inner) => format!("{}+", format_pattern_item(inner)),
        PatternItemAst::Capture { name, inner, .. } => format!("{name}:{}", format_pattern_item(inner)),
        PatternItemAst::Lookahead { negated, inner, .. } => {
            let prefix = if *negated { "not followed by" } else { "followed by" };
            format!("{prefix} {}", format_pattern_item(inner))
        }
        PatternItemAst::Lookbehind { negated, inner, .. } => {
            let prefix = if *negated { "not preceded by" } else { "preceded by" };
            format!("{prefix} {}", format_pattern_item(inner))
        }
    }
}

fn quote_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::{format_define, format_expr_ast};
    use crate::{DefineEnv, parse_definition_file};

    #[test]
    fn format_define_renders_signature_and_chained_methods() {
        // Arrange.
        let source = r#"define component_name(text) = text.lower().replace(".", "_")"#;
        let parsed = parse_definition_file(source).unwrap();
        let env = DefineEnv::compile(&parsed.defines).unwrap();

        // Act.
        let rendered = format_define(&env.defs()[0]);

        // Assert.
        assert_eq!(rendered, r#"component_name(text) = text.lower().replace(".", "_")"#);
    }

    #[test]
    fn format_expr_ast_preserves_precedence_parentheses() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R forbid a:int where (a == 1 || a == 2) && a != 3 message "m"
}
"#;
        let parsed = parse_definition_file(source).unwrap();
        let expr = parsed.source.unwrap().rules[0].filter.clone().unwrap();

        // Act.
        let rendered = format_expr_ast(&expr);

        // Assert.
        assert_eq!(rendered, "(a == 1 || a == 2) && a != 3");
    }
}
