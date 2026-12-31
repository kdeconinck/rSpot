// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Registry of focused, real-world playground examples — one dedicated workspace per rSpot feature. */
import { starterWorkspace } from "./workspace.mjs";
import { presetsExampleWorkspace } from "./examples/presets.mjs";
import { ignoreStringsExampleWorkspace } from "./examples/ignore-strings.mjs";
import { hexSecretsExampleWorkspace } from "./examples/hex-secrets.mjs";
import { timeoutLimitsExampleWorkspace } from "./examples/timeout-limits.mjs";
import { excludeGeneratedExampleWorkspace } from "./examples/exclude-generated.mjs";
import { fileSetsExampleWorkspace } from "./examples/file-sets.mjs";
import { namedExpressionsExampleWorkspace } from "./examples/named-expressions.mjs";
import { nestedCallsExampleWorkspace } from "./examples/nested-calls.mjs";
import { unclosedFilesExampleWorkspace } from "./examples/unclosed-files.mjs";
import { highlightOffenderExampleWorkspace } from "./examples/highlight-offender.mjs";
import { emptyJustificationsExampleWorkspace } from "./examples/empty-justifications.mjs";
import { shellTrueExampleWorkspace } from "./examples/shell-true.mjs";
import { methodParametersExampleWorkspace } from "./examples/method-parameters.mjs";
import { asyncWithoutAwaitExampleWorkspace } from "./examples/async-without-await.mjs";
import { endpointNamingExampleWorkspace } from "./examples/endpoint-naming.mjs";
import { routeLabelsExampleWorkspace } from "./examples/route-labels.mjs";
import { blockLengthExampleWorkspace } from "./examples/block-length.mjs";
import { comparisonOperatorsExampleWorkspace } from "./examples/comparison-operators.mjs";
import { booleanOperatorsExampleWorkspace } from "./examples/boolean-operators.mjs";
import { allowedRegionsExampleWorkspace } from "./examples/allowed-regions.mjs";
import { duplicateRulesExampleWorkspace } from "./examples/duplicate-rules.mjs";
import { unusedImportsExampleWorkspace } from "./examples/unused-imports.mjs";
import { envVarReadsExampleWorkspace } from "./examples/env-var-reads.mjs";
import { deprecatedHelpersExampleWorkspace } from "./examples/deprecated-helpers.mjs";
import { helpersInAllowExampleWorkspace } from "./examples/helpers-in-allow.mjs";
import { declarationOrderExampleWorkspace } from "./examples/declaration-order.mjs";
import { auditAnnotationsExampleWorkspace } from "./examples/audit-annotations.mjs";
import { sameLineOrderExampleWorkspace } from "./examples/same-line-order.mjs";
import { ruleExemptionsExampleWorkspace } from "./examples/rule-exemptions.mjs";
import { packageQuotasExampleWorkspace } from "./examples/package-quotas.mjs";
import { routeToServiceExampleWorkspace } from "./examples/route-to-service.mjs";
import { missingHandlersExampleWorkspace } from "./examples/missing-handlers.mjs";
import { circularDepsExampleWorkspace } from "./examples/circular-deps.mjs";
import { unionPermissionsExampleWorkspace } from "./examples/union-permissions.mjs";
import { enrichEndpointsExampleWorkspace } from "./examples/enrich-endpoints.mjs";
import { expandPlaceholdersExampleWorkspace } from "./examples/expand-placeholders.mjs";
import { resolvePathExampleWorkspace } from "./examples/resolve-path.mjs";
import { perFileFactsExampleWorkspace } from "./examples/per-file-facts.mjs";
import { poolWeightsExampleWorkspace } from "./examples/pool-weights.mjs";
import { requireAnyExampleWorkspace } from "./examples/require-any.mjs";
import { inlineSuppressionsExampleWorkspace } from "./examples/inline-suppressions.mjs";
import { ruleTagsExampleWorkspace } from "./examples/rule-tags.mjs";
import { csharpDuplicateRoutesExampleWorkspace } from "./examples/csharp-duplicate-routes.mjs";
import { csharpOpaRoutesExampleWorkspace } from "./examples/csharp-opa-routes.mjs";
import { shipguardStartWorkspace, shipguardPart1Workspace } from "./examples/shipguard/index.mjs";
import { shipguardPart2Workspace, shipguardPart3Workspace } from "./examples/shipguard/index.mjs";
import { shipguardPart4Workspace, shipguardPart5Workspace } from "./examples/shipguard/index.mjs";
import { shipguardPart6Workspace, shipguardPart7Workspace } from "./examples/shipguard/index.mjs";
import { shipguardPart8Workspace, shipguardPart9Workspace } from "./examples/shipguard/index.mjs";
import { shipguardPart10Workspace, shipguardPart11Workspace } from "./examples/shipguard/index.mjs";
import { debuggerStartWorkspace, debuggerStep1Workspace } from "./examples/debugger-lab.mjs";
import { debuggerStep2Workspace, debuggerStep3Workspace } from "./examples/debugger-lab.mjs";
import { debuggerStep4Workspace } from "./examples/debugger-lab.mjs";
import { scenarioCSharpWorkspace, scenarioCustomDslWorkspace } from "./examples/scenarios.mjs";
import { scenarioConfigWorkspace } from "./examples/scenarios.mjs";

/** Descriptions shown before replacing a workspace with a demo. */
export const exampleDescriptions = {
  routes: "Find undocumented endpoints and duplicate routes across modules. No compiler required.",
  modular: "Compose a suite from imported definition files, sharing sources between rules and inline tests.",
  config: "Enforce a companion configuration file in every service directory with a cross-source join.",
  todo: "Start small: match a literal, capture its value, and test the rule alongside your code.",
  presets: "Reuse built-in csharp, json, and python comment and string presets.",
  ignore_strings: "Skip comments and strings while still scanning inside interpolated expression holes.",
  hex_secrets: "Define a custom token with character ranges and quantifiers to catch hardcoded hex keys.",
  timeout_limits: "Use all seven built-in token classes: ident, int, str, newline, parens, braces, brackets.",
  exclude_generated: "Skip generated directories globally and test folders for a single rule with excluding.",
  file_sets: "Share reusable include and excluding glob lists across sources with top-level files.",
  named_expressions: "Reuse top-level define helpers in computed fields, where clauses, and unless conditions.",
  nested_calls: "Match deeply nested dotted imports and calls with reusable and recursive patterns.",
  unclosed_files: "Check context before and after a match using zero-width lookbehind and lookahead.",
  highlight_offender: "Match surrounding context while underlining only the offending capture via report.",
  empty_justifications: "Use nested match inside balanced parens and braces without crossing delimiters.",
  shell_true: "Use flat skip '...' on single-line calls and compare it with balanced parens + contains.",
  method_parameters: "Inspect top-level parameter lists with all, any, none, item, and item_count.",
  async_without_await: "Check scoped blocks with contains and count(target, pattern).",
  endpoint_naming: "Validate dotted config keys and URLs with rSpot's built-in string helper methods.",
  route_labels: "Build formatted route labels with '+', format(), and escaped {{braces}}.",
  block_length: "Flag oversized functions using checked integer '+' and '-' on line spans.",
  comparisons: "Validate config thresholds with ==, !=, <, <=, >, and >= (numeric int vs text).",
  booleans: "Combine route auth guards using short-circuiting !, &&, and || with precedence.",
  allowed_regions: "Enforce allowlists and denylists with in (...) and not in (...).",
  duplicate_rules: "Catch duplicate rule names scoped per package directory with unique ... by.",
  unused_imports: "Detect unused policy imports in the same file using require matching.",
  env_var_reads: "Use non-key left-fact fields in require matching message and why templates.",
  deprecated_helpers: "Block calls listed in a central deprecation file using forbid matching.",
  helpers_in_allow: "Flag helpers inside allow blocks using within and parent.<field>.",
  declaration_order: "Enforce file declaration order using positional before and after relations.",
  audit_annotations: "Check line placement using same line as and adjacent to relations.",
  same_line_order: "Compare same-line fact order with integer start and end byte offsets.",
  rule_exemptions: "Exempt specific facts with expression, matching, and positional unless clauses.",
  package_quotas: "Aggregate and count facts per directory using group ... by and count().",
  route_to_service: "Chain three sources together using derive ... join and top-level for each.",
  missing_handlers: "Keep unmatched rows and detect missing references with derive ... left join.",
  circular_deps: "Find circular dependencies and indirect layer leaks with transitive and max depth.",
  union_permissions: "Combine matching facts from C#, Rego, and Terraform sources with derive ... union.",
  enrich_endpoints: "Enrich facts from other sources using cross-fact exists, count, and lookup.",
  expand_placeholders: "Recursively expand nested config placeholders with resolve().",
  resolve_path: "Resolve relative '../' module references against file.dir with .resolvePath().",
  per_file_facts: "Emit one fact per file (even empty or comment-only files) for existence checks.",
  pool_weights: "Total integer fields across groups and matching facts with sum().",
  require_any: "Report once under Repository when a fact has zero instances anywhere.",
  inline_suppressions: "Silence approved exceptions in source comments using spot:ignore.",
  rule_tags: "Categorize rules by error, warn, info, and tags for selective CLI/CI filtering.",
  csharp_duplicate_routes: "Detect duplicate routes across C# controllers and minimal API endpoints.",
  csharp_opa_routes: "Detect missing and stale OPA Rego authorization rules for C# Web API routes.",
  shipguard_start: "Start the ShipGuard tutorial from scratch on the full OrderFlow polyglot repo.",
  shipguard_part_1: "ShipGuard Part 1: Modular imports, file sets, excluding, and define helpers.",
  shipguard_part_2: "ShipGuard Part 2: Presets, doc_comment, interpolations, built-ins, and custom tokens.",
  shipguard_part_3: "ShipGuard Part 3: Shared patterns, lookarounds, nested match, report, and fixes.",
  shipguard_part_4: "ShipGuard Part 4: Operators, quantifiers, has_comment, and string helpers.",
  shipguard_part_5: "ShipGuard Part 5: Facts, nested match, per file, unique, joins, unless, require any.",
  shipguard_part_6: "ShipGuard Part 6: group, sum, resolve, derive join/left join, transitive, and union.",
  shipguard_part_7: "ShipGuard Part 7: Single-file, multi-file, repo-level, and auto-fix inline tests.",
  shipguard_part_8: "ShipGuard Part 8: Complete polyglot suite with spot:ignore, tags, and all rules.",
  shipguard_part_9: "ShipGuard Part 9: Detect using order, grouping, and spacing violations.",
  shipguard_part_10: "ShipGuard Part 10: Multi-pass swaps, line_indent, fix before, and fix after.",
  shipguard_part_11: "ShipGuard Part 11: next_indent, .indent(), and 8 multi-pass ordering tests.",
  debugger_start: "Debugger Lab starting point with routes.conf ready to inspect stage by stage.",
  debugger_step_1: "Debugger Lab step 1: Observe tokens, comments, and strings in routes.conf.",
  debugger_step_2: "Debugger Lab step 2: Match PUBLIC_ROUTE and inspect its balanced parse tree.",
  debugger_step_3: "Debugger Lab step 3: Extract Route facts and inspect the is_public field.",
  debugger_step_4: "Debugger Lab step 4: Enforce PUBLIC_ROUTE, DUPLICATE_ROUTE, and inline tests.",
  scenario_csharp: "Policies for C#: DateTime.UtcNow with preset csharp, interpolation holes, and Tests exclusion.",
  scenario_custom_dsl: "Custom DSL checks: unique rules, unused imports, and filename rules with 9 inline tests.",
  scenario_config: "Configuration contracts: nested JSON Security key check and companion-file join.",
};

const routeRules = `// API route guardrails — one source, one pass, no compiler required.
// Pipeline: select .api files -> skip comments -> extract Route facts ->
// run rules over those facts -> verify behavior with inline tests.

// 'source api from "**/*.api"' matches every .api file in any subdirectory.
source api from "**/*.api" {
  // Skip // line comments so documentation notes never trigger rules or create facts.
  ignore comments "//"

  // Extract a structured Route record for each endpoint registration.
  // - verb:ident            captures the HTTP verb (e.g. GET, POST).
  // - path:str              captures the quoted path (e.g. "/users").
  // - chain:(...)*          captures zero or more chained calls like .WithTags("Users").
  fact Route match verb:ident path:str
    chain:("." ident "(" str ")")* {
    // Computed boolean stored on each fact (visible in the Facts view and reusable in rules).
    has_tag = chain contains ".WithTags("
  }

  // Flag endpoints that omit .WithTags("...") from their chained calls.
  // 'where chain does not contain (...)' checks ONLY the captured chain tokens.
  // '{path.unquote()}' strips the surrounding quotes from the captured string token.
  warn ROUTE_MISSING_TAG
    forbid verb:ident path:str
      chain:("." ident "(" str ")")*
    where chain does not contain ("." "WithTags" "(")
    message "Route '{verb} {path.unquote()}' needs a tag."
    why "Every endpoint belongs to a documentation group."

  // Cross-file uniqueness: compares Route facts across ALL .api files.
  // Keeps the first registration for each (verb, path) pair and flags later duplicates.
  error DUPLICATE_ROUTE
    unique Route by (verb, path)
    message "Route '{verb} {path.unquote()}' is registered twice."
    why "A route must resolve to exactly one handler."
}

// Inline tests run right beside your rules (see the Tests tab).
// Positive test: route has .WithGroupName but no .WithTags -> warns on line 1.
test "untagged endpoint is reported" on api
  """POST "/users".WithGroupName("v1")"""
  expect ROUTE_MISSING_TAG at 1

// Negative test: .WithTags is present -> no diagnostics.
test "tagged endpoint is accepted" on api
  """GET "/users".WithTags("Users")""" expect none

// Multi-file test (no 'on <source>'): defines virtual files to exercise cross-file 'unique'.
test "duplicate routes across modules" {
  file "a.api" = """GET "/items".WithTags("A")""";
  file "b.api" = """GET "/items".WithTags("B")""";
  expect DUPLICATE_ROUTE at 1
}`;

const configRules = `// Cross-file configuration — enforce a companion file per service directory.
// Pattern: declare one 'source' per file type, emit a lightweight marker fact in each,
// then connect them with a top-level join rule outside the source blocks.

// Source 1: primary production settings found under any service folder.
source Settings from "**/appsettings.json" {
  // 'preset json' keeps JSON strings visible as tokens (keys and values).
  preset json
  // Emit one marker fact per balanced root '{ ... }' object.
  fact Config match braces
}

// Source 2: companion local development settings in the same directory.
source Development from "**/appsettings.Development.json" {
  preset json
  fact Config match braces
}

// Top-level join runs AFTER both sources finish parsing.
// 'on (file.dir)' matches facts that live in the exact same directory path.
// Flags any Settings.Config fact with NO matching Development.Config in its folder.
warn MISSING_DEVELOPMENT_CONFIG
  require Settings.Config matching Development.Config
    on (file.dir)
  message "'{file.dir}' needs appsettings.Development.json."
  why "Keep local development settings alongside production."

// Multi-file test: billing/ has only appsettings.json, so line 1 is flagged.
test "missing companion is reported" {
  file "billing/appsettings.json" = """{}""";
  expect MISSING_DEVELOPMENT_CONFIG at 1
}

// Negative test: auth/ contains both files sharing the same 'file.dir'.
test "complete service passes" {
  file "auth/appsettings.json" = """{}""";
  file "auth/appsettings.Development.json" = """{}""";
  expect none
}`;

const exampleBuilders = {
  todo: () => starterWorkspace(),
  config: () => ({
    definition: configRules,
    files: [
      { path: "services/billing/appsettings.json", text: '{\n  "Service": "Billing",\n  "RequireHttps": true\n}\n' },
      { path: "services/auth/appsettings.json", text: '{\n  "Service": "Auth"\n}\n' },
      { path: "services/auth/appsettings.Development.json", text: '{\n  "Environment": "Development"\n}\n' },
    ],
  }),
  routes: () => ({
    definition: routeRules,
    files: [
      { path: "routes/users.api", text: `// User endpoints · v1
// Every endpoint needs a documentation tag.

GET "/users".WithTags("Users").WithGroupName("v1")
POST "/users".WithGroupName("v1")
GET "/items".WithTags("Items").WithGroupName("v1")
` },
      { path: "routes/orders.api", text: `// Order endpoints · v1

GET "/orders".WithTags("Orders").WithGroupName("v1")
GET "/items".WithTags("Orders").WithGroupName("v1")
` },
      { path: "routes/health.api", text: `// Operational endpoints

GET "/health".WithGroupName("v1")
` },
    ],
  }),
  modular: () => {
    const split = routeRules.indexOf("\n// Inline tests run");
    return {
      // Entry point composes rules and tests via explicit relative imports.
      definition: [
        "// Entry point: compose a suite from focused .rspot files.",
        "// Each canonical file loads once even when imported by multiple files.",
        'import "rules/routes.rspot"',
        'import "rules/tests.rspot"',
        "",
      ].join("\n"),
      definitions: [
        { path: "rules/routes.rspot", text: routeRules.slice(0, split) },
        { path: "rules/tests.rspot", text: `import "routes.rspot"\n${routeRules.slice(split)}` },
      ],
      files: exampleBuilders.routes().files,
    };
  },
  presets: presetsExampleWorkspace,
  ignore_strings: ignoreStringsExampleWorkspace,
  hex_secrets: hexSecretsExampleWorkspace,
  timeout_limits: timeoutLimitsExampleWorkspace,
  exclude_generated: excludeGeneratedExampleWorkspace,
  file_sets: fileSetsExampleWorkspace,
  named_expressions: namedExpressionsExampleWorkspace,
  nested_calls: nestedCallsExampleWorkspace,
  unclosed_files: unclosedFilesExampleWorkspace,
  highlight_offender: highlightOffenderExampleWorkspace,
  empty_justifications: emptyJustificationsExampleWorkspace,
  shell_true: shellTrueExampleWorkspace,
  method_parameters: methodParametersExampleWorkspace,
  async_without_await: asyncWithoutAwaitExampleWorkspace,
  endpoint_naming: endpointNamingExampleWorkspace,
  route_labels: routeLabelsExampleWorkspace,
  block_length: blockLengthExampleWorkspace,
  comparisons: comparisonOperatorsExampleWorkspace,
  booleans: booleanOperatorsExampleWorkspace,
  allowed_regions: allowedRegionsExampleWorkspace,
  duplicate_rules: duplicateRulesExampleWorkspace,
  unused_imports: unusedImportsExampleWorkspace,
  env_var_reads: envVarReadsExampleWorkspace,
  deprecated_helpers: deprecatedHelpersExampleWorkspace,
  helpers_in_allow: helpersInAllowExampleWorkspace,
  declaration_order: declarationOrderExampleWorkspace,
  audit_annotations: auditAnnotationsExampleWorkspace,
  same_line_order: sameLineOrderExampleWorkspace,
  rule_exemptions: ruleExemptionsExampleWorkspace,
  package_quotas: packageQuotasExampleWorkspace,
  route_to_service: routeToServiceExampleWorkspace,
  missing_handlers: missingHandlersExampleWorkspace,
  circular_deps: circularDepsExampleWorkspace,
  union_permissions: unionPermissionsExampleWorkspace,
  enrich_endpoints: enrichEndpointsExampleWorkspace,
  expand_placeholders: expandPlaceholdersExampleWorkspace,
  resolve_path: resolvePathExampleWorkspace,
  per_file_facts: perFileFactsExampleWorkspace,
  pool_weights: poolWeightsExampleWorkspace,
  require_any: requireAnyExampleWorkspace,
  inline_suppressions: inlineSuppressionsExampleWorkspace,
  rule_tags: ruleTagsExampleWorkspace,
  csharp_duplicate_routes: csharpDuplicateRoutesExampleWorkspace,
  csharp_opa_routes: csharpOpaRoutesExampleWorkspace,
  shipguard_start: shipguardStartWorkspace,
  shipguard_part_1: shipguardPart1Workspace,
  shipguard_part_2: shipguardPart2Workspace,
  shipguard_part_3: shipguardPart3Workspace,
  shipguard_part_4: shipguardPart4Workspace,
  shipguard_part_5: shipguardPart5Workspace,
  shipguard_part_6: shipguardPart6Workspace,
  shipguard_part_7: shipguardPart7Workspace,
  shipguard_part_8: shipguardPart8Workspace,
  shipguard_part_9: shipguardPart9Workspace,
  shipguard_part_10: shipguardPart10Workspace,
  shipguard_part_11: shipguardPart11Workspace,
  debugger_start: debuggerStartWorkspace,
  debugger_step_1: debuggerStep1Workspace,
  debugger_step_2: debuggerStep2Workspace,
  debugger_step_3: debuggerStep3Workspace,
  debugger_step_4: debuggerStep4Workspace,
  scenario_csharp: scenarioCSharpWorkspace,
  scenario_custom_dsl: scenarioCustomDslWorkspace,
  scenario_config: scenarioConfigWorkspace,
};

/** Returns a fresh editable demo, without sharing mutable file models between workspaces. */
export function exampleWorkspace(name) {
  const build = exampleBuilders[name];
  if (!build) throw new Error("Unknown example.");
  return build();
}
