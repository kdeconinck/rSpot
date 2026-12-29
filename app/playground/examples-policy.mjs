// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Real-world policy DSL suite showcasing positional joins, parent.*, unless, and group counting. */

const policyRules = `// Real-world declarative access-policy suite.
// Showcases: unique, require/forbid matching, all 5 positional relations
// (within with parent.*, before, after, same line as, adjacent to),
// unless clauses (expression, matching, positional), and group ... by (...).

source Policy from "**/*.policy" {
  ignore comments "//"
  ignore strings "\\""

  fact Package match "package" name:ident
  fact Import match "import" path:str "as" alias:ident
  fact Usage match alias:ident "." member:ident

  // Balanced 'braces' lets us inspect inside each rule or allow block.
  fact Rule match "rule" name:ident body:braces
  fact Allow match "allow" name:ident body:braces
  fact SharedUse match "shared" "." name:ident
  fact AuditNote match "@audit" reason:str
  fact Permit match "permit" target:ident
  fact DebugFlag match "debug_mode"
  fact Waiver match "@waiver" name:ident

  // 1) Cross-file uniqueness scoped per package directory.
  error DUPLICATE_RULE
    unique Rule by (file.dir, name)
    message "Duplicate rule '{name}' in package '{file.dir}'."
    why "Rule names must be unique within each package directory."
    tags "correctness"
}

// 2) Top-level 'require matching': every import alias must be referenced.
warn UNUSED_IMPORT
  require Policy.Import matching Policy.Usage on (file.path, alias)
  message "Import alias '{alias}' in '{file.path}' is never used."
  why "Remove unused imports to keep policy dependencies minimal."
  tags "hygiene"

// 3) Top-level 'forbid matching': block deprecated/forbidden shared names.
// 'unless matching' skips rules that carry an explicit '@waiver <name>'.
error WAIVED_OR_FORBIDDEN_USE
  forbid Policy.SharedUse matching Policy.DebugFlag on (file.path)
  unless matching Policy.Waiver on (file.path, name)
  message "Shared helper used in '{file.path}' alongside debug_mode."
  why "Remove debug_mode or add an explicit @waiver for the helper."
  tags "security"

// 4) Positional 'within' + 'parent.<field>' + 'unless' expression:
// discourage calling shared helpers directly inside allow blocks.
info SHARED_IN_ALLOW
  forbid Policy.SharedUse within Policy.Allow
  unless name == "tenant_id"
  message "Helper 'shared.{name}' used inside allow '{parent.name}' (line {line})."
  why "Prefer explicit role checks inside allow blocks (tenant_id is exempt)."
  tags "audit"

// 5) Positional 'before': package header must appear before any rule.
error RULE_AFTER_PACKAGE
  require Policy.Package before Policy.Rule
  message "Package '{name}' should precede at least one rule."
  why "Declare 'package <name>' at the top of each policy file."
  tags "structure"

// 6) Positional 'after': every allow block must follow the package header.
error ALLOW_WITHOUT_PACKAGE
  require Policy.Allow after Policy.Package
  message "Allow block '{name}' must appear after a package declaration."
  why "Every allow rule must belong to an explicit package."
  tags "structure"

// 7) Positional 'same line as': forbid 'debug_mode' on the same line as 'permit'.
error DEBUG_ON_PERMIT_LINE
  forbid Policy.Permit same line as Policy.DebugFlag
  message "Do not put 'debug_mode' on the same line as 'permit {target}'."
  why "Keep debug switches separate from authorization decisions."
  tags "security"

// 8) Positional 'adjacent to': sensitive allow rules need an '@audit' line
// immediately above or below them (unless waived or not admin-scoped).
warn ADMIN_ALLOW_NEEDS_AUDIT
  require Policy.Allow adjacent to Policy.AuditNote
  unless !name.startsWith("admin_")
  unless matching Policy.Waiver on (file.path, name)
  message "Allow rule '{name}' must have an adjacent '@audit' annotation."
  why "Document compliance intent right next to admin allow rules."
  tags "compliance"

// 9) Top-level 'group ... by (...)': count facts from another fact set.
// Every package directory must contain at least one 'allow' rule.
warn PACKAGE_NO_ALLOW
  group Policy.Package by (file.dir)
  where count(Policy.Allow) == 0
  message "Package '{file.dir}' has {count(Policy.Allow)} allow rules."
  why "Each package must explicitly define at least one allow decision."
  tags "completeness"

// 10) Top-level 'group ... by (...)': self-count using 'count()'.
warn TOO_MANY_ALLOWS
  group Policy.Allow by (file.dir)
  where count() > 2
  message "Directory '{file.dir}' defines {count} allow rules (max 2)."
  why "Split overly broad packages into smaller policy directories."
  tags "maintainability"

test "flags unused import alias" {
  file "policies/auth/access.policy" = """
    package auth
    import "core/roles" as roles
    import "core/audit" as audit
    rule check_user {
      permit roles
    }
    allow member_read {
      permit roles.Member
    }
  """;
  expect UNUSED_IMPORT at 3
}

test "flags shared helper inside allow with parent name" {
  file "policies/billing/pay.policy" = """
    package billing
    rule base {
      permit user
    }
    allow charge {
      shared.legacy_check
    }
  """;
  expect SHARED_IN_ALLOW at 6
}

test "exempts shared.tenant_id inside allow" {
  file "policies/billing/pay.policy" = """
    package billing
    rule base {
      permit user
    }
    allow charge {
      shared.tenant_id
    }
  """;
  expect none
}

test "flags package directory with no allow rules" {
  file "policies/empty/base.policy" = """
    package empty
    rule only_rule {
      permit user
    }
  """;
  expect PACKAGE_NO_ALLOW at 1
}`;

const authPolicy = `// Auth package: clean except for one unused import and a missing @audit.
package auth
import "core/roles" as roles
import "core/metrics" as metrics

rule validate_token {
  permit roles.User
}

// Missing @audit right above this admin_ allow rule.
allow admin_impersonate {
  permit roles.Admin
}

@audit "Standard authenticated read access"
allow member_read {
  // shared.tenant_id is explicitly exempted via 'unless name == "tenant_id"'.
  shared.tenant_id
}
`;

const billingPolicy = `// Billing package: shows SHARED_IN_ALLOW, DEBUG_ON_PERMIT_LINE, and TOO_MANY_ALLOWS.
package billing
import "core/roles" as roles

rule invoice_owner {
  permit roles.Owner
  permit bypass debug_mode
}

@audit "Refund approval workflow"
allow admin_refund {
  shared.legacy_approval
}

allow view_invoice {
  permit roles.Customer
}

allow export_invoice {
  permit roles.Accountant
}
`;

const reportingPolicy = `// Reporting package: has a rule but zero allow blocks (triggers PACKAGE_NO_ALLOW).
package reporting

rule export_guard {
  permit analyst
}
`;

/** Returns a policy DSL workspace covering positional joins, parent.*, unless, and group rules. */
export function policyExampleWorkspace() {
  return {
    definition: policyRules,
    files: [
      { path: "policies/auth/access.policy", text: authPolicy },
      { path: "policies/billing/invoices.policy", text: billingPolicy },
      { path: "policies/reporting/exports.policy", text: reportingPolicy },
    ],
  };
}
