// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating non-key left fact fields in require ... matching messages. */

/** Returns a workspace reporting unread environment variables using non-key fields in message and why. */
export function envVarReadsExampleWorkspace() {
  const definition = `// Feature: All left-fact fields in 'require'/'forbid ... matching' messages
// Real case: Match environment variables to component settings on
// '(component, setting)', while printing the non-key variable '{name}' in
// 'message' and 'why'.

// Source 1: declared environment variables (component, setting, env var name).
source Env from "**/*.env" {
  ignore comments "//"
  fact Variable match "env" component:ident setting:ident name:ident
}

// Source 2: settings actually read by each component.
source Settings from "**/*.cfg" {
  ignore comments "//"
  fact Setting match component:ident "." setting:ident
}

// 'name' is NOT in 'on (component, setting)', yet both 'message' and 'why'
// can use every field of the left fact (Env.Variable).
error ENV_VAR_NOT_READ
  require Env.Variable matching Settings.Setting on (component, setting)
  message "'{component}' doesn't read '{name}'."
  why "Read '{name}' for '{component}.{setting}' or remove the unused variable."

// Positive test: 'DB_HOST' is read, while 'CACHE_URL' (line 2) is unread.
test "reports unread environment variable name" {
  file "deploy/prod.env" = """
    env billing db_host DB_HOST
    env billing cache_url CACHE_URL
  """;
  file "services/billing.cfg" = """
    billing.db_host
  """;
  expect ENV_VAR_NOT_READ at 2
}

// Negative test: matching (component, setting) satisfies the requirement.
test "accepts environment variables read by the component" {
  file "deploy/prod.env" = """
    env billing db_host DB_HOST
  """;
  file "services/billing.cfg" = """
    billing.db_host
  """;
  expect none
}`;

  return {
    definition,
    files: [
      {
        path: "deploy/prod.env",
        text: `// Declared environment variables
env billing db_host DB_HOST
env billing cache_url CACHE_URL
`,
      },
      {
        path: "services/billing.cfg",
        text: `// Settings read by billing
billing.db_host
`,
      },
    ],
  };
}
