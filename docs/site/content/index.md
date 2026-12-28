# Your codebase. Your conventions.

Build policies for the patterns your team cares about. See what the engine sees, test your assumptions, and check
an entire repository with the same rules.

![rSpot. One engine. Any language. Declarative static analysis.](../assets/banner.webp)

**[Build your first policy →](first-policy.md)** · **[Open the playground ↗](playground/)**

## Start with the problem you have

| You want to… | Start here |
| --- | --- |
| Try rSpot without installing a CLI | [The browser playground](playground-guide.md) |
| Write and run a small check | [Your first policy](first-policy.md) |
| Understand why a rule does or does not match | [The debugger lab](debugger.md) |
| Check application code | [Policies for C#](application-code.md) |
| Enforce rules for an internal language | [Custom DSL walkthrough](custom-dsl.md) |
| Keep configuration consistent across services | [Configuration contracts](configuration.md) |

## One engine, a small policy language

rSpot is a Rust static analysis engine that reads text through policies you write in `.rspot` files. A policy can
recognize a forbidden call, extract structured records, check naming conventions, or compare records across files.
You decide which syntax matters; you do not need to describe an entire language before writing a useful check.

```rspot
source Code from "**/*.cs" {
  preset csharp

  warn USE_UTC
    forbid "DateTime" "." "Now"
    message "Use DateTime.UtcNow."
    why "Keep stored timestamps independent of local time."
}
```

This policy selects C# files, skips comments and ordinary strings using a bundled lexical preset, and reports
`DateTime.Now` in executable text. It also examines expressions inside supported interpolated strings.

## A workflow you can inspect

You can observe each stage before enforcing a policy:

| Stage | Question | CLI command | Playground view |
| --- | --- | --- | --- |
| Recognize | Which pieces of text are visible? | `tokenize` | Tokens |
| Match | Which forbidden patterns matched? | `parse` | Parse tree |
| Extract | Which records and fields exist? | `inspect` | Facts |
| Verify | Does the policy behave on examples? | `test` | Tests |
| Enforce | What breaks the repository contract? | `analyze` | Findings |

The [debugger lab](debugger.md) follows this sequence with downloadable inputs and expected observations. The CLI
and playground use the same core engine, so a policy developed in the browser can run in your build pipeline.

## What you can express

- **Local conventions:** forbidden calls, missing attributes, naming rules, and scoped content checks.
- **Structured records:** captures, computed fields, and file metadata for the parts of a language you need.
- **Repository contracts:** duplicates across files, missing companion records, and forbidden cross-source matches.
- **Executable examples:** passing and failing cases stored next to your rules, including multi-file fixtures.

Use a JSON, C#, or Python preset as a lexical starting point, or describe the relevant tokens and patterns yourself.
See the [language reference](language.md) for precise syntax and boundaries.

## Choose a learning path

For a quick result, follow [installation](installation.md) and [your first policy](first-policy.md).
For deeper understanding, work through the [debugger lab](debugger.md), then adapt the
[custom DSL guide](custom-dsl.md) to a real language in your repository.

These docs describe the current implementation. rSpot is in active development; it does not provide compiler type
resolution or whole-program semantics. Patterns recognize text and structure, and facts let you reason about the
records you explicitly extract. The [troubleshooting guide](troubleshooting.md) explains common matching surprises.

## Commercial use and support

rSpot is free for non-commercial use under its license. Commercial teams can evaluate it **free for 30 days** with
no sign-up required; continued commercial use is **€10/developer/month** (billed annually at €120/dev/year) based
on 30-day active human committers. Volume, Enterprise, and OEM licensing are available.

See [commercial use and support](commercial.md) for pricing, what counts as a developer, and contact details, or
[email Kevin De Coninck](mailto:kevin.dconinck@gmail.com?subject=rSpot%20commercial%20license).

## Project and license

rSpot is maintained by Kevin De Coninck. Source, issues, and contribution discussions live on
[GitHub](https://github.com/kdeconinck/rSpot).
It is licensed under `LicenseRef-PolyForm-Noncommercial-1.0.0`; see the
[license terms](https://github.com/kdeconinck/rSpot/blob/main/LICENSE) for non-commercial use and
[commercial use and support](commercial.md) for the 30-day evaluation and commercial licensing.
