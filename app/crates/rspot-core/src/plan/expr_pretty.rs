// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Multi-line, indented pretty-printer for [`ExprAst`] nodes displayed in execution plans.
use super::expr_fmt::{cmp_symbol, format_expr_ast, format_pattern_list, quantifier_kw, quote_string};
use crate::{ExprAst, FactRefAst, LiteralAst, QuantifierKind, StringMethod};

/// Soft line width beyond which compound expressions break across indented lines.
const PRETTY_WIDTH: usize = 60;

/// Minimum chained method calls on a receiver before breaking the chain across lines.
const CHAIN_BREAK_THRESHOLD: usize = 3;

/// Indentation unit per nesting level.
const INDENT: &str = "  ";

/// Formats an [`ExprAst`] into readable, properly indented rSpot syntax across lines when helpful.
pub fn format_expr_ast_pretty(expr: &ExprAst) -> String {
    fmt_pretty(expr, 0, 0)
}

fn fmt_pretty(expr: &ExprAst, indent: usize, parent_prec: u8) -> String {
    let flat = format_expr_ast_prec(expr, parent_prec);

    if !should_break(expr, &flat) {
        return flat;
    }

    match expr {
        ExprAst::Or(_, _) => fmt_logical_chain(expr, "||", 1, indent, parent_prec),
        ExprAst::And(_, _) => fmt_logical_chain(expr, "&&", 2, indent, parent_prec),
        ExprAst::Not(inner) => fmt_not(inner, indent),
        ExprAst::Compare { op, left, right } => fmt_binary(
            left,
            right,
            indent,
            BinaryPrettyFmt {
                op: cmp_symbol(*op),
                self_prec: 3,
                child_prec: 4,
                parent_prec,
            },
        ),
        ExprAst::Concat(left, right) => fmt_binary(
            left,
            right,
            indent,
            BinaryPrettyFmt {
                op: "+",
                self_prec: 4,
                child_prec: 4,
                parent_prec,
            },
        ),
        ExprAst::Sub(left, right) => fmt_binary(
            left,
            right,
            indent,
            BinaryPrettyFmt {
                op: "-",
                self_prec: 4,
                child_prec: 4,
                parent_prec,
            },
        ),
        ExprAst::In { value, items, negated } => fmt_in(value, items, *negated, indent, parent_prec),
        ExprAst::Call { .. } => fmt_call_or_chain(expr, indent),
        ExprAst::CallDefine { name, args, .. } => fmt_call_args(name, args, indent),
        ExprAst::Quantify {
            kind,
            var,
            target,
            separator,
            predicate,
            ..
        } => fmt_quantify(
            *kind,
            format!("{var} in {target} by {}", quote_string(separator)),
            predicate,
            indent,
        ),
        ExprAst::QuantifyPattern {
            kind,
            var,
            target,
            pattern,
            predicate,
            ..
        } => fmt_quantify(
            *kind,
            format!("{var} in {target} matching ({})", format_pattern_list(pattern)),
            predicate,
            indent,
        ),
        ExprAst::Item {
            target,
            separator,
            index,
            ..
        } => fmt_item(target, separator, index, indent),
        ExprAst::Resolve {
            text,
            target,
            key,
            value,
            open,
            close,
        } => fmt_resolve(
            ResolvePrettyFmt {
                text,
                target,
                key: &key.value,
                value: &value.value,
                open: open.as_ref(),
                close: close.as_ref(),
            },
            indent,
        ),
        _ => flat,
    }
}

fn format_expr_ast_prec(expr: &ExprAst, parent_prec: u8) -> String {
    let flat = format_expr_ast(expr);

    if expr_prec(expr) < parent_prec {
        format!("({flat})")
    } else {
        flat
    }
}

fn expr_prec(expr: &ExprAst) -> u8 {
    match expr {
        ExprAst::Or(_, _) => 1,
        ExprAst::And(_, _) => 2,
        ExprAst::Compare { .. } | ExprAst::In { .. } => 3,
        ExprAst::Concat(_, _) | ExprAst::Sub(_, _) => 4,
        ExprAst::Not(_) => 5,
        ExprAst::Call { .. } => 6,
        _ => 7,
    }
}

fn should_break(expr: &ExprAst, flat: &str) -> bool {
    if has_deep_chain(expr) {
        return true;
    }

    if flat.len() <= PRETTY_WIDTH {
        return false;
    }

    matches!(
        expr,
        ExprAst::Or(_, _)
            | ExprAst::And(_, _)
            | ExprAst::Not(_)
            | ExprAst::Compare { .. }
            | ExprAst::Concat(_, _)
            | ExprAst::Sub(_, _)
            | ExprAst::In { .. }
            | ExprAst::Call { .. }
            | ExprAst::CallDefine { .. }
            | ExprAst::Quantify { .. }
            | ExprAst::QuantifyPattern { .. }
            | ExprAst::Item { .. }
            | ExprAst::Resolve { .. }
    )
}

fn has_deep_chain(expr: &ExprAst) -> bool {
    if method_chain_len(expr) >= CHAIN_BREAK_THRESHOLD {
        return true;
    }

    match expr {
        ExprAst::Not(inner) => has_deep_chain(inner),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => has_deep_chain(left) || has_deep_chain(right),
        ExprAst::In { value, items, .. } => has_deep_chain(value) || items.iter().any(has_deep_chain),
        ExprAst::CallDefine { args, .. } => args.iter().any(has_deep_chain),
        ExprAst::Call { receiver, args, .. } => has_deep_chain(receiver) || args.iter().any(has_deep_chain),
        ExprAst::Quantify { predicate, .. } | ExprAst::QuantifyPattern { predicate, .. } => {
            has_deep_chain(predicate)
        }
        ExprAst::Item { index, .. } => has_deep_chain(index),
        ExprAst::Resolve { text, .. } => has_deep_chain(text),
        _ => false,
    }
}

fn method_chain_len(expr: &ExprAst) -> usize {
    match expr {
        ExprAst::Call { receiver, .. } => 1 + method_chain_len(receiver),
        _ => 0,
    }
}

fn collect_chain(expr: &ExprAst) -> (&ExprAst, Vec<(StringMethod, &[ExprAst])>) {
    let mut current = expr;
    let mut calls = Vec::new();

    while let ExprAst::Call {
        receiver, method, args, ..
    } = current
    {
        calls.push((*method, args.as_slice()));
        current = receiver;
    }

    calls.reverse();
    (current, calls)
}

fn fmt_logical_chain(expr: &ExprAst, op: &str, prec: u8, indent: usize, parent_prec: u8) -> String {
    let mut items = Vec::new();

    collect_logical(expr, op, &mut items);

    let wrapped = prec < parent_prec;
    let item_indent = if wrapped { indent + 1 } else { indent };
    let pad = INDENT.repeat(item_indent);
    let mut out = String::new();

    if wrapped {
        out.push_str("(\n");
        out.push_str(&pad);
    }

    for (idx, item) in items.iter().enumerate() {
        let rendered = fmt_pretty(item, item_indent, prec + 1);

        if idx > 0 {
            out.push('\n');
            out.push_str(&pad);
            out.push_str(op);
            out.push(' ');
        }

        out.push_str(&rendered);
    }

    if wrapped {
        out.push('\n');
        out.push_str(&INDENT.repeat(indent));
        out.push(')');
    }

    out
}

fn collect_logical<'a>(expr: &'a ExprAst, op: &str, out: &mut Vec<&'a ExprAst>) {
    match (op, expr) {
        ("||", ExprAst::Or(left, right)) | ("&&", ExprAst::And(left, right)) => {
            collect_logical(left, op, out);
            collect_logical(right, op, out);
        }
        _ => out.push(expr),
    }
}

fn fmt_not(inner: &ExprAst, indent: usize) -> String {
    let rendered = fmt_pretty(inner, indent, 5);

    if expr_prec(inner) < 5 && rendered.contains('\n') {
        format!("!{rendered}")
    } else if rendered.contains('\n') {
        let inner_indented = fmt_pretty(inner, indent + 1, 0);

        format!(
            "!(\n{}{inner_indented}\n{})",
            INDENT.repeat(indent + 1),
            INDENT.repeat(indent)
        )
    } else {
        format!("!{rendered}")
    }
}

struct BinaryPrettyFmt {
    op: &'static str,
    self_prec: u8,
    child_prec: u8,
    parent_prec: u8,
}

fn fmt_binary(left: &ExprAst, right: &ExprAst, indent: usize, fmt: BinaryPrettyFmt) -> String {
    let wrapped = fmt.self_prec < fmt.parent_prec;
    let item_indent = if wrapped { indent + 1 } else { indent };
    let pad = INDENT.repeat(item_indent);
    let lhs = fmt_pretty(left, item_indent, fmt.child_prec);
    let rhs = fmt_pretty(right, item_indent, fmt.child_prec);

    if wrapped {
        format!("(\n{pad}{lhs}\n{pad}{} {rhs}\n{})", fmt.op, INDENT.repeat(indent))
    } else {
        format!("{lhs}\n{pad}{} {rhs}", fmt.op)
    }
}

fn fmt_in(value: &ExprAst, items: &[ExprAst], negated: bool, indent: usize, parent_prec: u8) -> String {
    let kw = if negated { "not in" } else { "in" };
    let wrapped = 3 < parent_prec;
    let base_indent = if wrapped { indent + 1 } else { indent };
    let head = fmt_pretty(value, base_indent, 4);
    let inner_pad = INDENT.repeat(base_indent + 1);
    let base_pad = INDENT.repeat(base_indent);
    let rendered: Vec<String> = items
        .iter()
        .map(|item| format!("{inner_pad}{}", fmt_pretty(item, base_indent + 1, 4)))
        .collect();
    let text = format!("{head} {kw} (\n{}\n{base_pad})", rendered.join(",\n"));

    if wrapped {
        format!("(\n{base_pad}{text}\n{})", INDENT.repeat(indent))
    } else {
        text
    }
}

fn fmt_call_or_chain(expr: &ExprAst, indent: usize) -> String {
    let (root, calls) = collect_chain(expr);

    if calls.len() >= CHAIN_BREAK_THRESHOLD {
        let mut out = fmt_pretty(root, indent, 6);
        let pad = INDENT.repeat(indent + 1);

        for (method, args) in calls {
            let arg_text = fmt_args(args, indent + 1);

            out.push('\n');
            out.push_str(&pad);
            out.push('.');
            out.push_str(method.name());
            out.push('(');
            out.push_str(&arg_text);
            out.push(')');
        }

        return out;
    }

    let ExprAst::Call {
        receiver, method, args, ..
    } = expr
    else {
        return format_expr_ast(expr);
    };
    let recv = fmt_pretty(receiver, indent, 6);
    let name = format!("{recv}.{}", method.name());

    fmt_call_args(&name, args, indent)
}

fn fmt_call_args(head: &str, args: &[ExprAst], indent: usize) -> String {
    if args.is_empty() {
        return format!("{head}()");
    }

    let flat_args: Vec<String> = args.iter().map(format_expr_ast).collect();
    let single = format!("{head}({})", flat_args.join(", "));

    if single.len() <= PRETTY_WIDTH {
        return single;
    }

    let inner_pad = INDENT.repeat(indent + 1);
    let close_pad = INDENT.repeat(indent);
    let rendered: Vec<String> = args
        .iter()
        .map(|arg| format!("{inner_pad}{}", fmt_pretty(arg, indent + 1, 0)))
        .collect();

    format!("{head}(\n{}\n{close_pad})", rendered.join(",\n"))
}

fn fmt_args(args: &[ExprAst], indent: usize) -> String {
    if args.is_empty() {
        return String::new();
    }

    let flat: Vec<String> = args.iter().map(format_expr_ast).collect();

    if flat.join(", ").len() <= PRETTY_WIDTH {
        return flat.join(", ");
    }

    let inner_pad = INDENT.repeat(indent + 1);
    let close_pad = INDENT.repeat(indent);
    let rendered: Vec<String> = args
        .iter()
        .map(|arg| format!("{inner_pad}{}", fmt_pretty(arg, indent + 1, 0)))
        .collect();

    format!("\n{}\n{close_pad}", rendered.join(",\n"))
}

fn fmt_quantify(kind: QuantifierKind, header: String, predicate: &ExprAst, indent: usize) -> String {
    let kw = quantifier_kw(kind);
    let body = fmt_pretty(predicate, indent + 1, 0);

    format!(
        "{kw} {header} (\n{}{body}\n{})",
        INDENT.repeat(indent + 1),
        INDENT.repeat(indent)
    )
}

fn fmt_item(target: &str, separator: &str, index: &ExprAst, indent: usize) -> String {
    let idx = fmt_pretty(index, indent + 1, 0);
    let inner_pad = INDENT.repeat(indent + 1);
    let close_pad = INDENT.repeat(indent);

    format!(
        "item(\n{inner_pad}{target},\n{inner_pad}{},\n{inner_pad}{idx}\n{close_pad})",
        quote_string(separator)
    )
}

struct ResolvePrettyFmt<'a> {
    text: &'a ExprAst,
    target: &'a FactRefAst,
    key: &'a str,
    value: &'a str,
    open: Option<&'a LiteralAst>,
    close: Option<&'a LiteralAst>,
}

fn fmt_resolve(fmt: ResolvePrettyFmt<'_>, indent: usize) -> String {
    let inner_pad = INDENT.repeat(indent + 1);
    let close_pad = INDENT.repeat(indent);
    let mut parts = vec![
        fmt_pretty(fmt.text, indent + 1, 0),
        format!(
            "matching {}.{} on ({})",
            fmt.target.source_name, fmt.target.fact_name, fmt.key
        ),
        fmt.value.to_string(),
    ];

    if let (Some(open), Some(close)) = (fmt.open, fmt.close) {
        parts.push(quote_string(&open.value));
        parts.push(quote_string(&close.value));
    }

    let body = parts
        .into_iter()
        .map(|part| format!("{inner_pad}{part}"))
        .collect::<Vec<_>>()
        .join(",\n");

    format!("resolve(\n{body}\n{close_pad})")
}

#[cfg(test)]
mod tests {
    use super::format_expr_ast_pretty;
    use crate::parse_definition_file;

    fn parse_filter(source: &str) -> crate::ExprAst {
        parse_definition_file(source)
            .unwrap()
            .source
            .unwrap()
            .rules[0]
            .filter
            .clone()
            .unwrap()
    }

    #[test]
    fn format_expr_ast_pretty_keeps_short_expression_single_line() {
        // Arrange.
        let expr = parse_filter(
            r#"
source s from "*.s" {
  warn R forbid id:ident where id.startsWith("tmp_") message "m"
}
"#,
        );

        // Act.
        let rendered = format_expr_ast_pretty(&expr);

        // Assert.
        assert_eq!(rendered, r#"id.startsWith("tmp_")"#);
    }

    #[test]
    fn format_expr_ast_pretty_breaks_deep_method_chain_with_indentation() {
        // Arrange.
        let expr = parse_filter(
            r#"
source s from "*.s" {
  warn R forbid p:ident where p.unquote().trim().lower().replace(".", "_") == "a" message "m"
}
"#,
        );

        // Act.
        let rendered = format_expr_ast_pretty(&expr);

        // Assert.
        assert_eq!(
            rendered,
            concat!(
                "p\n",
                "  .unquote()\n",
                "  .trim()\n",
                "  .lower()\n",
                "  .replace(\".\", \"_\")\n",
                "== \"a\""
            )
        );
    }

    #[test]
    fn format_expr_ast_pretty_indents_nested_logical_groups() {
        // Arrange.
        let expr = parse_filter(concat!(
            "source s from \"*.s\" {\n",
            "  warn R forbid a:ident b:ident\n",
            "    where !(a.compact() == \"System\" || a.compact().startsWith(\"System.\"))",
            " && (b.compact() == \"System\" || b.compact().startsWith(\"System.\"))\n",
            "    message \"m\"\n",
            "}\n",
        ));

        // Act.
        let rendered = format_expr_ast_pretty(&expr);

        // Assert.
        assert_eq!(
            rendered,
            concat!(
                "!(\n",
                "  a.compact() == \"System\"\n",
                "  || a.compact().startsWith(\"System.\")\n",
                ")\n",
                "&& (\n",
                "  b.compact() == \"System\"\n",
                "  || b.compact().startsWith(\"System.\")\n",
                ")"
            )
        );
    }

    #[test]
    fn format_expr_ast_pretty_keeps_operators_inside_string_literals_intact() {
        // Arrange.
        let expr = parse_filter(
            r#"
source s from "*.s" {
  warn R forbid s:ident where s == "alpha && beta || gamma" message "m"
}
"#,
        );

        // Act.
        let rendered = format_expr_ast_pretty(&expr);

        // Assert.
        assert_eq!(rendered, r#"s == "alpha && beta || gamma""#);
    }
}
