// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Executable playground demos illustrating every major rSpot language and debugging feature. */
import { starterWorkspace } from "./workspace.mjs";
import { csharpExampleWorkspace } from "./examples-csharp.mjs";
import { pythonExampleWorkspace } from "./examples-python.mjs";
import { configResolveExampleWorkspace } from "./examples-config.mjs";
import { policyExampleWorkspace } from "./examples-policy.mjs";
import { architectureExampleWorkspace } from "./examples-architecture.mjs";

/** Descriptions shown before replacing a workspace with a demo. */
export const exampleDescriptions = {
  routes: "Find undocumented endpoints and duplicate routes across modules. No compiler required.",
  modular: "Compose a suite from imported definition files, sharing sources between rules and inline tests.",
  config: "Enforce a companion configuration file in every service directory with a cross-source join.",
  todo: "Start small: match a literal, capture its value, and test the rule alongside your code.",
  csharp: "Audit C# services with presets, balanced-group helpers, scoped counts, tags, and spot:ignore.",
  python: "Check Python security with custom tokens, lookaround, recursive patterns, and format().",
  config_resolve: "Validate JSON configs with nested match, lookup/exists, and recursive resolve().",
  policy_guards: "Enforce policy structure with positional joins, parent.*, unless, and group counting.",
  architecture: "Trace multi-hop dependencies with derive joins, left joins, transitive, and max depth.",
};

const routeRules = `// API route guardrails — one source, one pass, no compiler required.
// Showcases: source glob, ignore comments, fact with computed field,
// forbid with 'where ... does not contain', unique, and inline tests.

source api from "**/*.api" {
  // Skip // line comments so documentation notes never trigger rules.
  ignore comments "//"

  // Extract a structured Route record for each endpoint registration.
  // 'chain' captures zero or more chained calls such as .WithTags("Users").
  fact Route match verb:ident path:str
    chain:("." ident "(" str ")")* {
    // Computed boolean visible in the Facts view and reusable in rules.
    has_tag = chain contains ".WithTags("
  }

  // Flag endpoints that omit .WithTags("...") from their chained calls.
  warn ROUTE_MISSING_TAG
    forbid verb:ident path:str
      chain:("." ident "(" str ")")*
    where chain does not contain ("." "WithTags" "(")
    message "Route '{verb} {path.unquote()}' needs a tag."
    why "Every endpoint belongs to a documentation group."

  // Cross-file uniqueness: keep the first registration and flag duplicates.
  error DUPLICATE_ROUTE
    unique Route by (verb, path)
    message "Route '{verb} {path.unquote()}' is registered twice."
    why "A route must resolve to exactly one handler."
}

// Inline tests run right beside your rules (see the Tests tab).
test "untagged endpoint is reported" on api
  """POST "/users".WithGroupName("v1")"""
  expect ROUTE_MISSING_TAG at 1

test "tagged endpoint is accepted" on api
  """GET "/users".WithTags("Users")""" expect none

test "duplicate routes across modules" {
  file "a.api" = """GET "/items".WithTags("A")""";
  file "b.api" = """GET "/items".WithTags("B")""";
  expect DUPLICATE_ROUTE at 1
}`;

const configRules = `// Cross-file configuration — enforce a companion file per service directory.
// Showcases: preset json, multiple sources, and top-level 'require matching'.

// Primary production settings found under any service folder.
source Settings from "**/appsettings.json" {
  preset json
  fact Config match braces
}

// Companion local development settings in the same directory.
source Development from "**/appsettings.Development.json" {
  preset json
  fact Config match braces
}

// Top-level join runs after BOTH sources finish parsing.
// Matches facts that share the same 'file.dir' directory path.
warn MISSING_DEVELOPMENT_CONFIG
  require Settings.Config matching Development.Config
    on (file.dir)
  message "'{file.dir}' needs appsettings.Development.json."
  why "Keep local development settings alongside production."

test "missing companion is reported" {
  file "billing/appsettings.json" = """{}""";
  expect MISSING_DEVELOPMENT_CONFIG at 1
}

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
  csharp: csharpExampleWorkspace,
  python: pythonExampleWorkspace,
  config_resolve: configResolveExampleWorkspace,
  policy_guards: policyExampleWorkspace,
  architecture: architectureExampleWorkspace,
};

/** Returns a fresh editable demo, without sharing mutable file models between workspaces. */
export function exampleWorkspace(name) {
  const build = exampleBuilders[name];
  if (!build) throw new Error("Unknown example.");
  return build();
}
