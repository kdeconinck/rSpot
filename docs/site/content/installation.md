# Install and verify rSpot

Build the CLI from source, then verify it against a known policy before pointing it at your own repository.

## Requirements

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
examples with its full path. The current workflow is a source build; these docs do not assume a package-manager
installation or a prebuilt release.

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
[debugger lab](debugger.md) to learn the five inspection commands with a complete sample.
