// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Workspace builders matching the C#, Custom DSL, and Configuration scenario guides. */

const CSHARP_RULES = `// Policies for C# — preset csharp, interpolation holes, and rule-level excluding.
source Code from "**/*.cs" excluding "**/obj/**", "**/bin/**" {
  preset csharp

  warn USE_UTC
    forbid "DateTime" "." "Now"
    excluding "**/Tests/**"
    message "Use DateTime.UtcNow."
    why "Store timestamps with an explicit UTC convention."
}

test "Reports application code." on Code """
  var created = DateTime.Now;
""" expect USE_UTC at 1

test "Skips comments and strings." on Code """
  // DateTime.Now
  var note = "DateTime.Now";
""" expect none

test "Checks interpolation expressions." on Code """
  var note = $"Created at {DateTime.Now}";
""" expect USE_UTC at 1

test "Excludes test helpers." {
  file "src/Tests/ClockTests.cs" = """
    var created = DateTime.Now;
  """;
  expect none
}
`;

const DSL_RULES = `// Custom DSL checks — uniqueness, unused imports, and filename conventions.
source Policy from "**/*.policy" {
  ignore comments "//"
  ignore strings "\\""

  fact Package match "package" name:ident
  fact Import match "import" path:str "as" alias:ident
  fact Usage match alias:ident "." member:ident
  fact Rule match "rule" name:ident "{"

  error DUPLICATE_RULE
    unique Rule by (file.dir, name)
    message "Duplicate rule '{name}' in package '{file.dir}'."
    why "Rule names must be unique within each package directory."

  warn INVALID_POLICY_FILENAME
    for each p in Package
    where p.file.name != p.file.name.lower() || !p.file.name.endsWith("_policy.policy")
    message "Policy file '{p.file.name}' must be lowercase and end with '_policy.policy'."
    why "Consistent filenames keep policy packages predictable and easy to discover."
}

warn UNUSED_IMPORT
  require Policy.Import matching Policy.Usage on (file.path, alias)
  message "Import alias '{alias}' in '{file.path}' is never used."
  why "Remove unused imports to keep policy dependencies minimal."

test "Flags duplicate rule names in the same file." {
  file "policies/billing/invoices_policy.policy" = """
    package billing
    rule allow_admin {
      permit true
    }
    rule allow_admin {
      permit false
    }
  """;
  expect DUPLICATE_RULE at 5
}

test "Flags duplicate rule names across files in the same package." {
  file "policies/billing/invoices_policy.policy" = """
    package billing
    rule allow_admin {
      permit true
    }
  """;
  file "policies/billing/refunds_policy.policy" = """
    package billing
    rule allow_admin {
      permit true
    }
  """;
  expect DUPLICATE_RULE at 2
}

test "Allows the same rule name in different package directories." {
  file "policies/auth/access_policy.policy" = """
    package auth
    rule allow_admin {
      permit true
    }
  """;
  file "policies/billing/invoices_policy.policy" = """
    package billing
    rule allow_admin {
      permit true
    }
  """;
  expect none
}

test "Flags an unused import alias." {
  file "policies/billing/invoices_policy.policy" = """
    package billing
    import "core/roles" as roles
    import "core/audit" as audit
    rule allow_admin {
      permit roles.Admin
    }
  """;
  expect UNUSED_IMPORT at 3
}

test "Ignores import alias mentions inside comments and strings." {
  file "policies/billing/invoices_policy.policy" = """
    package billing
    import "core/audit" as audit
    // audit.Record is commented out.
    rule allow_admin {
      note "audit.Record"
    }
  """;
  expect UNUSED_IMPORT at 2
}

test "Allows an import alias used inside a rule body." {
  file "policies/billing/invoices_policy.policy" = """
    package billing
    import "core/roles" as roles
    rule allow_admin {
      permit roles.Admin
    }
  """;
  expect none
}

test "Flags a policy filename containing uppercase letters." {
  file "policies/billing/Credits_policy.policy" = """
    package billing
    rule apply_credit {
      permit true
    }
  """;
  expect INVALID_POLICY_FILENAME at 1
}

test "Flags a policy filename missing the _policy.policy suffix." {
  file "policies/reporting/exports.policy" = """
    package reporting
    rule export_csv {
      permit true
    }
  """;
  expect INVALID_POLICY_FILENAME at 1
}

test "Allows a lowercase policy filename ending with _policy.policy." {
  file "policies/audit/events_policy.policy" = """
    package audit
    rule record_event {
      permit true
    }
  """;
  expect none
}
`;

const CONFIG_RULES = `// Configuration contracts — nested balanced match and companion-file join.
source AppSettings from "**/appsettings.json" {
  preset json

  error BANNED_NESTED_KEY
    forbid "\\\"Security\\\"" ":" braces match (key:str ":")
    where key.unquote() == "AllowPlainText"
    message "Banned key '{key.unquote()}' under Security."
    why "Keep plaintext authentication disabled in service configuration."

  fact Settings match "{"
}

test "Reports a deeply nested security key." on AppSettings """
  { "Security": { "Tls": { "AllowPlainText": true } } }
""" expect BANNED_NESTED_KEY at 1

test "Allows the same key outside Security." on AppSettings """
  { "Examples": { "AllowPlainText": false } }
""" expect none

source DevAppSettings from "**/appsettings.Development.json" {
  fact DevSettings match "{"
}

warn MISSING_DEV_SETTINGS
  require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir)
  message "Directory '{file.dir}' needs appsettings.Development.json."
  why "Each service must document its development configuration."

test "Reports a service without development settings." {
  file "services/auth/appsettings.json" = """
    {}
  """;
  file "services/auth/appsettings.Development.json" = """
    {}
  """;
  file "services/billing/appsettings.json" = """
    {}
  """;
  expect MISSING_DEV_SETTINGS at 1
}
`;

/** Scenario workspace: Policies for C# (USE_UTC + preset csharp + excluding). */
export function scenarioCSharpWorkspace() {
  return {
    definition: CSHARP_RULES,
    files: [
      {
        path: "src/Clock.cs",
        text: [
          "var created = DateTime.Now;",
          "// DateTime.Now is mentioned in a comment.",
          'var description = "DateTime.Now";',
          'var label = $"Created at {DateTime.Now}";',
          "",
        ].join("\n"),
      },
      {
        path: "src/Tests/ClockTests.cs",
        text: "var created = DateTime.Now;\n",
      },
    ],
  };
}

/** Scenario workspace: Custom DSL checks (unique, unused import, filename rule). */
export function scenarioCustomDslWorkspace() {
  return {
    definition: DSL_RULES,
    files: [
      {
        path: "policies/access/access_policy.policy",
        text: [
          "package access",
          'import "core/roles" as roles',
          'import "core/audit" as audit',
          "rule allow_admin {",
          "  permit roles.Admin",
          "}",
          "",
        ].join("\n"),
      },
    ],
  };
}

/** Scenario workspace: Configuration contracts (nested key + companion file). */
export function scenarioConfigWorkspace() {
  return {
    definition: CONFIG_RULES,
    files: [
      {
        path: "services/auth/appsettings.json",
        text: [
          "{",
          '  "Security": {',
          '    "Tls": {',
          '      "AllowPlainText": true',
          "    }",
          "  },",
          '  "Examples": {',
          '    "AllowPlainText": false',
          "  }",
          "}",
          "",
        ].join("\n"),
      },
      {
        path: "services/auth/appsettings.Development.json",
        text: "{}\n",
      },
      {
        path: "services/billing/appsettings.json",
        text: '{ "Service": "Billing" }\n',
      },
    ],
  };
}
