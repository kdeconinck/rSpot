![rSpot — One engine. Any language.](assets/banner.webp)

# rSpot

Declarative static analysis for the conventions that matter to your team. Write `.rspot` policies for source code,
configuration files, or a custom DSL; inspect what the engine sees, test your rules, and enforce contracts across
an entire repository.

**[Read the documentation →](https://kdeconinck.github.io/rSpot/)** ·
**[Try the playground ↗](https://kdeconinck.github.io/rSpot/playground/)**

## Get started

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
syntax and boundaries. To preview or maintain the documentation, see [the site guide](docs/site/README.md).

## Commercial use and support

rSpot is free for non-commercial use under its [license](LICENSE). If you want to use rSpot commercially,
please contact [Kevin De Coninck](mailto:kevin.dconinck@gmail.com) to discuss commercial licensing before doing so.
You can use the same address for commercial support enquiries.

See [commercial use and support](https://kdeconinck.github.io/rSpot/commercial/) for contact details.

## License

Copyright (c) 2026 Kevin De Coninck. Licensed under `LicenseRef-PolyForm-Noncommercial-1.0.0`.
See [LICENSE](LICENSE) for the full terms, including the noncommercial restriction.
