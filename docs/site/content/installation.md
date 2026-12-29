# Install and verify rSpot

Download a prebuilt binary, run the CLI with Docker, or build it from source and verify it against a known policy.

## Download a prebuilt binary

Tagged releases attach standalone binaries and a `SHA256SUMS` file on the
[GitHub Releases](https://github.com/kdeconinck/rSpot/releases) page:

| Platform | Archive | Notes |
| --- | --- | --- |
| Linux x86_64 | `rspot-<tag>-x86_64-unknown-linux-musl.tar.gz` | Static musl binary |
| Linux arm64 | `rspot-<tag>-aarch64-unknown-linux-musl.tar.gz` | Static musl binary |
| macOS Intel | `rspot-<tag>-x86_64-apple-darwin.tar.gz` | Unsigned |
| macOS Apple Silicon | `rspot-<tag>-aarch64-apple-darwin.tar.gz` | Unsigned |
| Windows x64 | `rspot-<tag>-x86_64-pc-windows-msvc.zip` | Static CRT, unsigned |

Verify the download against `SHA256SUMS`, extract the archive, and place `rspot` (or `rspot.exe`) on your `PATH`:

```sh
sha256sum --ignore-missing -c SHA256SUMS
tar -xzf rspot-v1.0.0-beta1-x86_64-unknown-linux-musl.tar.gz
./rspot-v1.0.0-beta1-x86_64-unknown-linux-musl/rspot --help
```

Each archive includes `LICENSE` alongside the executable. Because prerelease binaries are currently unsigned,
macOS Gatekeeper and Windows SmartScreen may show a warning on first run.

## Start with Docker

The current testing release is `v1.0.0-beta1`. With Docker installed, show the available commands:

```sh
docker run --rm ghcr.io/kdeconinck/rspot:v1.0.0-beta1 --help
```

This prerelease image runs on Linux amd64 as non-root (`65532:65532`) and includes the CLI. Use the explicit version
tag; no `latest` tag is published. Docker Desktop can run Linux containers on macOS and Windows; the mount examples
below use a POSIX shell such as Bash or Zsh.

Create the files from [your first policy](first-policy.md), then run from the `my-policy/` directory:

```sh
docker run --rm -v "$PWD:/work:ro" ghcr.io/kdeconinck/rspot:v1.0.0-beta1 test rules.rspot
docker run --rm -v "$PWD:/work:ro" ghcr.io/kdeconinck/rspot:v1.0.0-beta1 analyze rules.rspot sample --no-cache
```

The mount makes your current directory available at `/work`, the container's working directory. Paths passed to
the CLI are relative to that directory. The mount is read-only; `--no-cache` bypasses analysis cache writes.
(Add `-it` only when running interactively in a terminal; omit it in scripts and CI.)
The first policy's tests pass, and its analysis deliberately exits `1` for the unresolved `FIXME`.

Explore the [CLI reference](cli.md) for all six commands, or request command-specific help:

```sh
docker run --rm ghcr.io/kdeconinck/rspot:v1.0.0-beta1 analyze --help
```

In documentation examples, replace the leading `rspot` with
`docker run --rm -v "$PWD:/work:ro" ghcr.io/kdeconinck/rspot:v1.0.0-beta1` to use the container.
Add `--no-cache` to `analyze` commands using the read-only mount.

## Build from source

Install a current stable Rust toolchain with Cargo. The workspace uses the Rust 2024 edition. Git is needed to
clone the source. Python and Node are needed only for the documentation, playground bundling, or development tests;
they are not needed to run the compiled CLI.

```sh
git clone https://github.com/kdeconinck/rSpot.git
cd rSpot/app
cargo build --release -p rspot-cli
./target/release/rspot --help
```

The commands on this page assume you are in `rSpot/app`. On Windows, the executable is
`target/release/rspot.exe`. If `CARGO_TARGET_DIR` is set, use its output directory instead of `target`.

## Verify the installation

Run the small suite included in the repository:

```sh
./target/release/rspot test ../examples/no-todo/rules.rspot
./target/release/rspot analyze ../examples/no-todo/rules.rspot ../examples/no-todo/sample
```

The test command passes three tests. The analysis command reports one error and two warnings. Its exit code is
`1` because the fixture deliberately contains an error. This verifies that findings reach the caller correctly.

For an edit-and-run workflow, Cargo can build and invoke the CLI in one step:

```sh
cargo run -p rspot-cli -- test ../examples/no-todo/rules.rspot
```

In the rest of these docs, `rspot` means your built executable. Put it on your `PATH`, or replace `rspot` in the
examples with its full path. For Docker, use the command prefix above.

## Try the browser first

The [hosted playground](playground/) runs the WebAssembly engine locally in your browser. Open it to try policies,
inspect matches, and export a workspace without installing the CLI. The initial page load downloads the bundle;
analysis itself uses your browser and does not send source files to a service.

To build an offline copy from this repository, run from `app/`:

```sh
rustup target add wasm32-unknown-unknown
cargo build -p rspot-wasm --target wasm32-unknown-unknown --release
python3 playground/build.py
```

Open `playground/dist/index.html` directly from disk. Rebuild WASM after engine changes; rerun the Python bundler
after changes to the engine binary or playground files. The bundler embeds the engine and local worker code.

## Next step

Create a directory outside the source checkout for [your first policy](first-policy.md), or open the
[debugger lab](debugger.md) to learn the inspection and testing workflow with a complete sample.
