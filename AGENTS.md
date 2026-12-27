# Repository conventions

## File headers and formatting

- Start all source files (`.rs`, etc.) with the following license header. Do not add license headers to non-source
  files such as Markdown, TOML, or JSON.

```rust
// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
```

- Do not insert a blank line after the file header.
- Keep every line in every file at or below 120 characters.

## Dependencies

- Prefer implementing functionality within the project yourself.
- Avoid external crates whenever practical; add one only when truly required.

## Code organization

- Keep every change small enough to review in a couple of minutes; follow `ROADMAP.md` one phase at a time.
- Do not add empty placeholder structs, modules, or crates — every addition must deliver real, tested behavior.
- Follow the single-responsibility principle: a type or module should have only one reason to change.
- Keep functions and methods very small and easy to review.
- When a function takes more than a few arguments, or arguments that naturally belong together, group them into a
  `struct`.
- Split logic into focused submodules so files stay small and readable.
- Add module-level documentation (`//!`) to each module and doc comments (`///`) on all public types, functions, and
  methods.
- Document private functions and methods only when explaining non-obvious logic or a more complex algorithm.
- Keep reusable concerns in dedicated workspace crates (`rspot-ansi`, `rspot-output`, `rspot-cmd`). Keep `rspot-core`
  free of terminal and CLI dependencies.
- Keep changes transparent: syntactic sugar must lower to inspectable IR so debugging commands reflect what users
  wrote.

## Tests

- All code must be tested: write unit tests for library behavior and integration tests for CLI and end-to-end flows.
- Test behavior through the public API, including returned models and diagnostics. Exercise internal helpers through
  that API.
- Name tests using `action_scenario_expected_behavior` in `snake_case`, without a `test_` prefix or filler words
  like `given`, `when`, `then`, or `should`.
- Order tests to follow the same order as the corresponding source code.
- Use `// Arrange.`, `// Act.`, and `// Assert.` labels for the corresponding test sections.
- Prefer a single assertion per test; multiple assertions are valid only when they guard a single concept (for
  example, checking that a single diagnostic has the expected rule ID and span).
- A test must verify a single behavior and have only one reason to fail — that is the main goal.
- Use the smallest input that demonstrates the behavior.
- Use setup helpers for repeated fixture construction; keep each test's action and expected outcome visible.

## Commit messages

- Follow the 50/72 rule: a title of at most 50 characters, followed by a blank line and a bulleted body.
- Use the bullets to describe everything done in the commit.
- Keep every body line at or below 72 characters, including the bullet marker.
