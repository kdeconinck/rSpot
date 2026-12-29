// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating top-level define named expressions. */

/** Returns a workspace reusing define helpers in computed fields, where clauses, and unless conditions. */
export function namedExpressionsExampleWorkspace() {
  const definition = `// Feature: Top-level named expressions ('define')
// Real case: Share string normalization and naming predicates across computed
// fields, 'where' clauses, and join 'unless' exemptions without duplication.
// Open the Plan tab to see each definition and what every call expands to.

define component_name(text) = normalize_dots(text.lower())
define normalize_dots(text) = text.replace(".", "_")
define is_internal(name) = name.startsWith("internal_")
define is_health(name) = name.startsWith("health_")

source Code from "**/*.txt" {
  fact Component per file {
    component = component_name(file.dir.last("/"))
  }

  fact Service match "service" name:ident

  warn INTERNAL_SERVICE
    for each s in Service
    where is_internal(s.name)
    message "Service '{s.name}' uses the reserved internal prefix."
    why "Internal services should not be declared in public manifests."
}

source Docs from "**/*.md" {
  fact Doc per file
}

warn MISSING_COMPONENT_DOC
  require Code.Service matching Docs.Doc on (file.dir)
  unless is_health(name)
  message "Service '{name}' in '{file.dir}' is missing a matching doc file."
  why "Public services need a companion README in the same folder."

test "Flags internal service names" on Code """
  service internal_billing
""" expect INTERNAL_SERVICE at 1

test "Allows public service names" on Code """
  service billing
""" expect none

test "Skips health services in join unless" {
  file "services/Health.Api/app.txt" = """
    service health_check
  """;
  expect none
}

test "Flags undocumented public services" {
  file "services/Orders.Api/app.txt" = """
    service orders
  """;
  expect MISSING_COMPONENT_DOC at 1
}`;

  return {
    definition,
    files: [
      {
        path: "services/Billing.Api/app.txt",
        text: "service internal_billing\n",
      },
      {
        path: "services/Billing.Api/README.md",
        text: "# Billing\n",
      },
      {
        path: "services/Health.Api/app.txt",
        text: "service health_check\n",
      },
    ],
  };
}
