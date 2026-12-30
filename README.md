![rSpot — One engine. Any language.](assets/banner.webp)

# rSpot

Declarative static analysis for the conventions that matter to your team. Write `.rspot` policies for source code,
configuration files, or a custom DSL; inspect what the engine sees, test your rules, and enforce contracts across
an entire repository.

**[Read the documentation →](https://kdeconinck.github.io/rSpot/)** ·
**[Start the ShipGuard Master Tutorial →](https://kdeconinck.github.io/rSpot/tutorial-01-foundation/)** ·
**[Try the playground ↗](https://kdeconinck.github.io/rSpot/playground/)**

## Get started

Download a prebuilt binary for Linux, macOS, or Windows from
[GitHub Releases](https://github.com/kdeconinck/rSpot/releases), or try the current release with Docker
(Linux amd64):

```sh
docker run --rm ghcr.io/kdeconinck/rspot:v1.7.0 --help
```

Follow the [installation guide](https://kdeconinck.github.io/rSpot/installation/) to verify a binary or run Docker
checks on your files, or jump into the [CLI reference](https://kdeconinck.github.io/rSpot/cli/) to explore the
commands. Use the explicit version tag; no `latest` tag is published.

Build from source with a current stable Rust toolchain:

```sh
git clone https://github.com/kdeconinck/rSpot.git
cd rSpot/app
cargo build --release -p rspot-cli
./target/release/rspot test ../examples/no-todo/rules.rspot
```

The [first policy guide](https://kdeconinck.github.io/rSpot/first-policy/) takes you from a small input to a tested
check. The [debugger lab](https://kdeconinck.github.io/rSpot/debugger/) walks through tokens, parse trees, facts,
inline tests, and multi-file analysis. The browser playground runs locally after loading, with no analysis backend.

rSpot is in active development. See the [language reference](https://kdeconinck.github.io/rSpot/language/) for current
syntax and boundaries. For maintenance, see the [site guide](docs/site/README.md) and
[release guide](docs/releasing.md).

## Commercial use and support

rSpot is free for non-commercial use under its [license](LICENSE). Commercial teams get a **free 30-day evaluation**
with no sign-up required. Continued commercial use is **€10/developer/month** (billed annually at €120/dev/year),
counted by unique human committers in the last 30 days on analyzed repositories.

See [commercial use and support](https://kdeconinck.github.io/rSpot/commercial/) for full terms, pricing, the
developer definition, and contact details, or email [Kevin De Coninck](mailto:kevin.dconinck@gmail.com).

## License

Copyright (c) 2026 Kevin De Coninck. Licensed under `LicenseRef-PolyForm-Noncommercial-1.0.0`.
See [LICENSE](LICENSE) for the full terms, including the noncommercial restriction, and
[commercial use and support](https://kdeconinck.github.io/rSpot/commercial/) for commercial licensing and the
30-day evaluation.
