# Configuration contracts

Use balanced scopes for nested settings and file metadata for relationships between configuration files.
This guide separates a local security check from a repository-wide companion-file contract.

::: playground Try these configuration contracts live in the Playground
Open **[Configuration contracts ↗](playground/?example=scenario_config)** with `services/auth` and
`services/billing` `appsettings.json` files and all 3 inline tests preloaded!
:::

## Check a nested section

A key can be valid in one section and forbidden in another. Match the section first, then inspect its balanced body:

```rspot
source AppSettings from "**/appsettings.json" {
  preset json

  error BANNED_NESTED_KEY
    forbid "\"Security\"" ":" braces match (key:str ":")
    where key.unquote() == "AllowPlainText"
    message "Banned key '{key.unquote()}' under Security."
    why "Keep plaintext authentication disabled in service configuration."

  fact Settings match "{"
}
```

The outer `braces` bounds the Security object. The nested `match` inspects members within it, including deeper
objects, while keeping the diagnostic span on the matching key. This avoids flagging the same key under a separate
Examples section. The JSON preset supplies the reusable `json_member` pattern and keeps strings visible.

```rspot
test "Reports a deeply nested security key." on AppSettings """
  { "Security": { "Tls": { "AllowPlainText": true } } }
""" expect BANNED_NESTED_KEY at 1

test "Allows the same key outside Security." on AppSettings """
  { "Examples": { "AllowPlainText": false } }
""" expect none
```

Use `tokenize` to check the section literal and string tokens, then `parse` to confirm that the finding points to
the inner key. Add escaped strings and adjacent objects to your test set before expanding the policy.

## Require a companion configuration

Add a source for development settings and a top-level join:

```rspot
// Add to the previous definition.
source DevAppSettings from "**/appsettings.Development.json" {
  fact DevSettings match "{"
}

warn MISSING_DEV_SETTINGS
  require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir)
  message "Directory '{file.dir}' needs appsettings.Development.json."
  why "Each service must document its development configuration."
```

The facts are structural witnesses that a selected JSON object exists in a file. The join compares directory values
across the two sources. The file names themselves are selected by each source glob.

Because `fact Settings match "{"` is a lightweight witness rather than a full JSON root model, nested objects can
produce additional facts. The supplied complete suite uses the engine's behavior on its fixtures; for a different
format or a stricter one-record-per-file contract, inspect record multiplicity explicitly before choosing this key.

## Test the repository shape

A multi-file test is the right place to express the missing companion:

```rspot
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
```

Use `inspect` on each file to confirm its fact metadata. Use `analyze` on the full folder for the join: inspecting
one file cannot demonstrate that its companion exists elsewhere.

[Download the complete definition from this guide](downloads/configuration/rules.rspot).

## Run a realistic fixture

The repository includes a complete, tested suite and sample service folders:

```sh
# From the rSpot/app directory.
cargo run -p rspot-cli -- test ../examples/json-config-suite/rules.rspot
cargo run -p rspot-cli -- analyze ../examples/json-config-suite/rules.rspot ../examples/json-config-suite/repo
```

The suite has seven passing inline tests. Analysis reports two nested-key errors and two missing-companion
warnings. The samples include an allowed key under Examples and nested forbidden keys under Security. Read the
[full fixture](https://github.com/kdeconinck/rSpot/tree/main/examples/json-config-suite) when adapting it.
