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
        ExprAst::Or(left, right) => format_binary(left, right, "||", 1, parent_prec),
        ExprAst::And(left, right) => format_binary(left, right, "&&", 2, parent_prec),
        ExprAst::Compare { op, left, right } => format_cmp(*op, left, right, parent_prec),
        ExprAst::In { value, items, negated } => format_in(value, items, *negated, parent_prec),
        ExprAst::Concat(left, right) => format_binary(left, right, "+", 4, parent_prec),
        ExprAst::Sub(left, right) => format_binary(left, right, "-", 4, parent_prec),
        ExprAst::Call {
            receiver, method, args, ..
        } => format_method_call(receiver, *method, args),
        ExprAst::CallDefine { name, args, .. } => format!("{name}({})", format_expr_args(args)),
        ExprAst::Contains {
            target,
            pattern,
            negated,
            ..
        } => format_contains(target, pattern, *negated),
        ExprAst::Count { target, pattern, .. } => format!("count({target}, {})", format_pattern_list(pattern)),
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
        } => format_quantify(*kind, var, target, separator, predicate),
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
        } => format_resolve(text, target, &key.value, &value.value, open.as_ref(), close.as_ref()),
    }
}

fn format_binary(left: &ExprAst, right: &ExprAst, op: &str, prec: u8, parent_prec: u8) -> String {
    let text = format!(
        "{} {op} {}",
        format_expr_prec(left, prec),
        format_expr_prec(right, prec + 1)
    );
    wrap_prec(parent_prec, prec, text)
}

fn format_cmp(op: CmpOp, left: &ExprAst, right: &ExprAst, parent_prec: u8) -> String {
    let text = format!(
        "{} {} {}",
        format_expr_prec(left, 4),
        cmp_symbol(op),
        format_expr_prec(right, 4)
    );
    wrap_prec(parent_prec, 3, text)
}

fn format_in(value: &ExprAst, items: &[ExprAst], negated: bool, parent_prec: u8) -> String {
    let kw = if negated { "not in" } else { "in" };
    let list: Vec<String> = items.iter().map(|item| format_expr_prec(item, 4)).collect();
    let text = format!("{} {kw} ({})", format_expr_prec(value, 4), list.join(", "));
    wrap_prec(parent_prec, 3, text)
}

fn format_expr_args(args: &[ExprAst]) -> String {
    args.iter().map(format_expr_ast).collect::<Vec<_>>().join(", ")
}

fn format_method_call(receiver: &ExprAst, method: crate::StringMethod, args: &[ExprAst]) -> String {
    format!(
        "{}.{}({})",
        format_expr_prec(receiver, 6),
        method.name(),
        format_expr_args(args)
    )
}

fn format_contains(target: &str, pattern: &[PatternItemAst], negated: bool) -> String {
    let kw = if negated { "does not contain" } else { "contains" };
    format!("{target} {kw} ({})", format_pattern_list(pattern))
}

fn format_pattern_list(pattern: &[PatternItemAst]) -> String {
    pattern.iter().map(format_pattern_item).collect::<Vec<_>>().join(" ")
}

fn format_quantify(kind: QuantifierKind, var: &str, target: &str, separator: &str, predicate: &ExprAst) -> String {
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

fn format_resolve(
    text: &ExprAst,
    target: &crate::FactRefAst,
    key: &str,
    value: &str,
    open: Option<&crate::LiteralAst>,
    close: Option<&crate::LiteralAst>,
) -> String {
    let base = format!(
        "resolve({}, matching {}.{} on ({key}), {value}",
        format_expr_ast(text),
        target.source_name,
        target.fact_name,
    );
    match (open, close) {
        (Some(open), Some(close)) => format!("{base}, {}, {})", quote_string(&open.value), quote_string(&close.value)),
        _ => format!("{base})"),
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
        return format!("{rel} {target}");
    }
    let pairs: Vec<String> = query.on.iter().map(format_key_pair).collect();
    format!("{rel} {target} on ({})", pairs.join(", "))
}

fn format_key_pair(pair: &crate::DerivedKeyPairAst) -> String {
    if pair.left.value == pair.right.value {
        pair.left.value.clone()
    } else {
        format!("{} == {}", pair.left.value, pair.right.value)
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
