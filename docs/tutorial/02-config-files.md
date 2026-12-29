# Complete Tutorial — Part 2: Checking Config Files (JSON)

In this part you will inspect a real JSON rule suite (`examples/json-config-suite/rules.rspot`) that solves two
everyday operations problems:

1. **Ban a dangerous setting** (`"AllowPlainText"`) anywhere inside the `"Security"` section — even nested deeper
   inside `"Tls"` — without flagging the same key inside `"Examples"` or inside a quoted string note.
2. **Require a companion file**: every folder that contains `appsettings.json` must also contain
   `appsettings.Development.json`.

## Step 1 — Pick the Right Files With `source`

Open [rules.rspot](../../examples/json-config-suite/rules.rspot). It defines **two** `source` blocks:

```rspot
source AppSettings from "**/appsettings.json" {
  // ...
}

source DevAppSettings from "**/appsettings.Development.json" {
  // ...
}
```

Each `source` walks only the files matching its glob. `**/` means "at the root or inside any nested folder."

## Step 2 — Catch a Banned Nested Key

Inside `AppSettings`, add a `forbid` rule:

```rspot
  error BANNED_NESTED_KEY
    forbid braces match (section:str ":" body:braces)
    where section.unquote() == "Security" && body contains ("\"AllowPlainText\"" ":")
    message "Banned key 'AllowPlainText' under '{section.unquote()}'."
    why "Production settings must not enable plain-text transport."
```

Read it from top to bottom like an English sentence:

- **`forbid braces match (section:str ":" body:braces)`** — Look inside any balanced `{ ... }` object for a key
  string (`section`), a colon (`:`), and a nested `{ ... }` object (`body`). Because `braces` is balanced, rSpot
  never confuses outer and inner objects.
- **`where section.unquote() == "Security"`** — Strip the surrounding quotes off `"Security"` before comparing.
- **`&& body contains ("\"AllowPlainText\"" ":")`** — Check anywhere inside `body`, no matter how deeply nested.
  Because it checks for the key token followed by `:`, text like `"Note": "Never set \"AllowPlainText\": true"` stays
  clean!
- **`message` / `why`** — Explain what went wrong and why it matters. `{section.unquote()}` inserts `Security`
  without extra quotes.
- **`error`** — Makes `rspot analyze` exit with code `1` whenever this rule triggers.

## Step 3 — Require a Companion File Per Directory

Now look at how two `source` blocks talk to each other. First, each `source` records one tiny `fact` per file:

```rspot
source AppSettings from "**/appsettings.json" {
  fact Settings match braces
  // ...
}

source DevAppSettings from "**/appsettings.Development.json" {
  fact DevSettings match braces
}
```

Notice we did not have to extract a directory field manually — every `fact` automatically carries `file.path`,
`file.dir`, `file.name`, `file.ext`, `line`, `start`, `end`, and `span` (plus `end_line` in top-level joins, `group`,
`derive`, top-level `for each`, and deferred cross-fact computed fields).

Now add a **top-level join rule** outside both `source` blocks:

```rspot
warn MISSING_DEV_SETTINGS
  require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir)
  message "Directory '{file.dir}' is missing 'appsettings.Development.json'."
  why "Each service needs a development configuration companion file."
```

Because `MISSING_DEV_SETTINGS` sits outside any `source` block, rSpot waits until **both** `AppSettings` and
`DevAppSettings` finish scanning, then checks that every `file.dir` in `AppSettings.Settings` also exists in
`DevAppSettings.DevSettings`.

## Step 4 — Verify With Inline Tests

Single-file tests check the nested-key rule (including a nested `"Tls"` object, a non-Security `"Examples"` section,
and an escaped string note):

```rspot
test "Flags AllowPlainText nested deeper inside Security." on AppSettings """
  {
    "Security": {
      "Tls": {
        "AllowPlainText": true
      }
    }
  }
""" expect BANNED_NESTED_KEY at 2

test "Allows AllowPlainText under a non-Security section." on AppSettings """
  {
    "Examples": {
      "AllowPlainText": false
    }
  }
""" expect none
```

Multi-file tests verify the cross-file companion rule directly inside `.rspot`:

```rspot
test "Flags directory missing appsettings.Development.json." {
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

## Step 5 — Run Both Commands

From `app/`:

```sh
cargo run -- test ../examples/json-config-suite/rules.rspot
cargo run -- analyze --no-color ../examples/json-config-suite/rules.rspot ../examples/json-config-suite/repo
```

You will see all 7 inline tests pass, followed by (long lines wrapped here for readability):

```text
[Warn]:  services/billing/appsettings.json@1:1
         - Directory 'services/billing' is missing 'appsettings.Development.json'.
[Error]: services/billing/appsettings.json@7:3
         - Banned key 'AllowPlainText' under 'Security'.
[Warn]:  services/notifications/appsettings.json@1:1
         - Directory 'services/notifications' is missing 'appsettings.Development.json'.
[Error]: services/orders/appsettings.json@2:3
         - Banned key 'AllowPlainText' under 'Security'.

Analyzed 8 file(s): 2 error(s), 2 warning(s), 0 info - Analysis took 0.001 seconds.
```

Look closely at what was *not* flagged:

- `services/auth` and `services/catalog` both have their companion file, so neither gets `MISSING_DEV_SETTINGS`.
- `services/catalog/appsettings.json` has `"AllowPlainText"` under `"Examples"`, so it stays completely clean.
- The command exits with code `1` because of the 2 `error` findings.

## What You Learned

- Multiple `source` blocks let one rule file inspect different sets of files in a single pass.
- `braces match (...)` + `contains` keeps nested checks accurate without writing a full JSON grammar.
- Every `fact` includes `file.dir` automatically, making companion-file checks a 3-line top-level `require` rule.
- Multi-file `test` blocks verify cross-file behavior without touching the filesystem.

Next: **[Part 3: Policies, Naming & Uniqueness](03-policies-and-conventions.md)**.
