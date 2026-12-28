// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Small executable demos illustrating pattern rules, facts, uniqueness, and cross-source joins. */
import { starterWorkspace } from "./workspace.mjs";

/** Descriptions shown before replacing a workspace with a demo. */
export const exampleDescriptions = {
  routes: "Find undocumented endpoints and duplicate routes across modules. No compiler required.",
  config: "Enforce a companion configuration file in every service directory with a cross-source join.",
  todo: "Start small: match a literal, capture its value, and test the rule alongside your code.",
  modular: "Compose a suite from imported definition files, sharing sources between rules and inline tests.",
};

const routeRules = `// One source. One pass. Rules that speak your language.
source api from "**/*.api" {
  ignore comments "//"

  fact Route match verb:ident path:str
    chain:("." ident "(" str ")")* {
    has_tag = chain contains ".WithTags("
  }

  warn ROUTE_MISSING_TAG
    forbid verb:ident path:str
      chain:("." ident "(" str ")")*
    where chain does not contain ("." "WithTags" "(")
    message "Route '{verb} {path.unquote()}' needs a tag."
    why "Every endpoint belongs to a documentation group."

  error DUPLICATE_ROUTE
    unique Route by (verb, path)
    message "Route '{verb} {path.unquote()}' is registered twice."
    why "A route must resolve to exactly one handler."
}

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

const configRules = `// Each service needs a development configuration.
source Settings from "**/appsettings.json" {
  preset json
  fact Config match braces
}

source Development from "**/appsettings.Development.json" {
  preset json
  fact Config match braces
}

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

/** Returns a fresh editable demo, without sharing mutable file models between workspaces. */
export function exampleWorkspace(name) {
  if (name === "modular") {
    const split = routeRules.indexOf("\ntest ");
    return {
      definition: 'import "rules/routes.rspot"\nimport "rules/tests.rspot"\n',
      definitions: [
        { path: "rules/routes.rspot", text: routeRules.slice(0, split) },
        { path: "rules/tests.rspot", text: `import "routes.rspot"\n${routeRules.slice(split)}` },
      ],
      files: exampleWorkspace("routes").files,
    };
  }
  if (name === "todo") return starterWorkspace();
  if (name === "config") return {
    definition: configRules,
    files: [
      { path: "services/billing/appsettings.json", text: '{\n  "Service": "Billing",\n  "RequireHttps": true\n}\n' },
      { path: "services/auth/appsettings.json", text: '{\n  "Service": "Auth"\n}\n' },
      { path: "services/auth/appsettings.Development.json", text: '{\n  "Environment": "Development"\n}\n' },
    ],
  };
  if (name !== "routes") throw new Error("Unknown example.");
  return {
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
  };
}
