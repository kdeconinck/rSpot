# Complete Tutorial — Part 3: Policies, Naming & Uniqueness

In this part you will inspect `examples/policy-suite`, which checks a custom declarative policy language (`.policy`
files) without any existing compiler or linter.

The suite enforces three rules:

1. **No duplicate rule names inside the same package directory** (while allowing the same name in *different*
   directories).
2. **Filename conventions**: every policy file must be lowercase and end with `_policy.policy`.
3. **No unused imports** in a file (ignoring mentions inside comments and quoted strings).

## Step 1 — Skip Noise and Extract Four Facts

Open [rules.rspot](../../examples/policy-suite/rules.rspot):

```rspot
source Policy from "**/*.policy" {
  ignore comments "//"
  ignore strings "\""

  fact Package match "package" name:ident

  fact Import match "import" path:str "as" alias:ident

  fact Usage match alias:ident "." member:ident

  fact Rule match "rule" name:ident "{"
```

Notice how tiny those four definitions are:

- `ignore comments "//"` and `ignore strings "\""` ensure words inside comments or string notes never pretend to be
  imports, usages, or rules.
- You did not have to describe `permit`, `deny`, or anything else inside a rule body — rSpot skips right over them.

Run `rspot inspect` on one file to verify what gets extracted:

```sh
cd app
cargo run -- inspect --no-color \
  ../examples/policy-suite/rules.rspot \
  ../examples/policy-suite/repo/policies/billing/refunds_policy.policy
```

Output:

```text
Package ../examples/policy-suite/repo/policies/billing/refunds_policy.policy@2:1 [33..48]
└── name: "billing"

Import ../examples/policy-suite/repo/policies/billing/refunds_policy.policy@4:1 [50..78]
├── alias: "roles"
└── path: ""core/roles""

Import ../examples/policy-suite/repo/policies/billing/refunds_policy.policy@5:1 [79..107]
├── alias: "audit"
└── path: ""core/audit""

Rule ../examples/policy-suite/repo/policies/billing/refunds_policy.policy@7:1 [109..127]
└── name: "allow_admin"

Usage ../examples/policy-suite/repo/policies/billing/refunds_policy.policy@9:10 [189..200]
├── alias: "roles"
└── member: "Admin"

Inspected ../examples/policy-suite/repo/policies/billing/refunds_policy.policy: 5 fact(s).
```

Notice that `refunds_policy.policy` contains `note "audit.Record is only mentioned in a string"`, and `audit.Record`
did **not** appear as a `Usage` fact — because `ignore strings "\""` skipped it!

## Step 2 — Enforce Package-Scoped Uniqueness

Inside the `Policy` source:

```rspot
  error DUPLICATE_RULE
    unique Rule by (file.dir, name)
    message "Duplicate rule '{name}' in package '{file.dir}'."
    why "Rule names must be unique within each package directory."
```

Why `(file.dir, name)` instead of just `(name)`?

- Two files in `policies/billing/` share `file.dir == "policies/billing"`, so defining `rule allow_admin` in both
  triggers `DUPLICATE_RULE`.
- A file in `policies/auth/` has a different `file.dir`, so it is allowed to define its own `rule allow_admin`.

Dotted metadata fields like `file.dir` work directly inside `unique ... by (...)`.

## Step 3 — Check Filename Conventions With `for each`

Still inside `Policy`:

```rspot
  warn INVALID_POLICY_FILENAME
    for each p in Package
    where p.file.name != p.file.name.lower() || !p.file.name.endsWith("_policy.policy")
    message "Policy file '{p.file.name}' must be lowercase and end with '_policy.policy'."
    why "Consistent filenames keep policy packages predictable and easy to discover."
```

Because every `Package` fact carries `file.name`, you can chain `.lower()` and `.endsWith(...)` directly in
`where` — no custom scripts or regex needed.

## Step 4 — Catch Unused Imports With a Self-Join

Outside the `source Policy` block, add a top-level `require` rule matching `Policy.Import` against `Policy.Usage`:

```rspot
warn UNUSED_IMPORT
  require Policy.Import matching Policy.Usage on (file.path, alias)
  message "Import alias '{alias}' in '{file.path}' is never used."
  why "Remove unused imports to keep policy dependencies minimal."
```

Matching on `(file.path, alias)` guarantees that using `audit.Record` in *another* file never hides an unused
`import ... as audit` in this file.

## Step 5 — Run Tests and Analysis

From `app/`:

```sh
cargo run -- test ../examples/policy-suite/rules.rspot
cargo run -- analyze --no-color ../examples/policy-suite/rules.rspot ../examples/policy-suite/repo
```

All 9 inline tests pass, and `analyze` reports (long lines wrapped here for readability):

```text
[Warn]:  policies/billing/Credits.policy@2:1
         - Policy file 'Credits.policy' must be lowercase and end with '_policy.policy'.
[Warn]:  policies/billing/invoices_policy.policy@5:1
         - Import alias 'metrics' in 'policies/billing/invoices_policy.policy' is never used.
[Warn]:  policies/billing/refunds_policy.policy@5:1
         - Import alias 'audit' in 'policies/billing/refunds_policy.policy' is never used.
[Error]: policies/billing/refunds_policy.policy@7:1
         - Duplicate rule 'allow_admin' in package 'policies/billing'.
[Warn]:  policies/reporting/exports.policy@2:1
         - Policy file 'exports.policy' must be lowercase and end with '_policy.policy'.

Analyzed 6 file(s): 1 error(s), 4 warning(s), 0 info - Analysis took 0.001 seconds.
```

## What You Learned

- Custom DSLs need only a few lines in rSpot — extract just the facts your rules care about.
- `rspot inspect` lets you confirm your extracted facts and double-check that comments and strings were skipped.
- `unique Rule by (file.dir, name)` scopes duplicate detection to each folder.
- Top-level `require` rules can join two fact types from the **same** source (such as `Import` and `Usage`) on
  `(file.path, alias)`.

Next: **[Part 4: Application Code (C#)](04-application-code.md)**.
