// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating balanced-group list helpers (all, any, none, item, item_count). */

/** Returns a workspace validating C# method parameter lists using balanced-group operators. */
export function methodParametersExampleWorkspace() {
  const definition = `// Feature: Balanced-group iteration & indexing
// (all, any, none, item, item_count)
// Real case: Enforce clean C# method signatures without writing fragile
// comma-splitting regexes — nested generic types like Func<int, string>
// are handled automatically!

source CSharp from "**/*.cs" {
  // Skip C# comments and string literals before inspecting signatures.
  preset csharp

  // Captures each public method's return type, name, balanced (...) args, and body.
  // Computed fields below split 'args' on top-level commas only.
  fact Method
    match "public" ret:ident name:ident args:parens body:braces {
      // Counts top-level comma-separated parameters (ignores commas inside <> or ()).
      param_count = item_count(args, ",")
      // 0-based indexing; negative indices count from the end (-1 = last parameter).
      first_param = item(args, ",", 0)
      last_param = item(args, ",", -1)
      // Quantifiers test a predicate against every top-level parameter 'p':
      // - 'any'  is true if at least one parameter matches.
      has_object = any p in args by "," (p.trim().startsWith("object "))
      // - 'all'  is true only when every parameter matches.
      all_typed = all p in args by "," (p.trim().includes(" "))
      // - 'none' is true when zero parameters match.
      no_raw_sql = none p in args by "," (p.lower().includes("rawsql"))
    }

  // Uses the computed count and last parameter name to explain the violation.
  warn TOO_MANY_PARAMS
    for each m in Method
    where m.param_count > 4
    message "'{m.name}' takes {m.param_count} parameters (last: '{m.last_param}')."
    why "Group related parameters into a request object (max 4)."

  // Uses the 'any' quantifier result to ban untyped 'object' parameters.
  error UNTYPED_OBJECT_PARAM
    for each m in Method
    where m.has_object
    message "'{m.name}' accepts an untyped 'object' parameter."
    why "Use a specific type or generic parameter instead."

  // Negates the 'none' quantifier result ('!m.no_raw_sql') to flag any rawSql param.
  error RAW_SQL_PARAM
    for each m in Method
    where !m.no_raw_sql
    message "'{m.name}' exposes a raw SQL parameter."
    why "Use parameterized queries instead of passing raw SQL strings."
}

// Negative test: exactly 4 parameters is within the allowed maximum.
test "allows method with 4 parameters or fewer" on CSharp """
  public void Create(string id, string name, int qty, bool active) {}
""" expect none

// Positive test: 5 parameters exceeds the limit of 4.
test "flags method exceeding 4 parameters" on CSharp """
  public void Charge(string a, string b, decimal c, string d, string e) {}
""" expect TOO_MANY_PARAMS at 1

// Positive test: 'any' detects the parameter starting with "object ".
test "flags untyped object parameter" on CSharp """
  public void Save(object payload) {}
""" expect UNTYPED_OBJECT_PARAM at 1

// Positive test: 'none' returns false when lowercased param includes "rawsql".
test "flags rawSql parameter" on CSharp """
  public void Query(string rawSql) {}
""" expect RAW_SQL_PARAM at 1`;

  return {
    definition,
    files: [
      {
        path: "src/PaymentService.cs",
        text: `public class PaymentService {
  // Clean: 2 parameters (even though Func<int, string> contains a comma!).
  public void Register(string id, Func<int, string> formatter) {}

  // Too many parameters (5 > 4).
  public void Charge(
    string tenantId,
    string orderId,
    decimal amount,
    string currency,
    string idempotencyKey
  ) {}

  // Untyped object parameter.
  public void Audit(object payload) {}

  // Dangerous raw SQL parameter.
  public void Search(string rawSql) {}
}
`,
      },
    ],
  };
}
