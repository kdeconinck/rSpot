# Release rSpot

Releases are published by two GitHub Actions workflows using the built-in `GITHUB_TOKEN`:

- **Docker image** (`.github/workflows/docker.yml`) — uses `contents: write` and `packages: write` to publish a Linux
  amd64 container image to GitHub Container Registry under the lowercase GitHub repository name.
- **Standalone binaries** (`.github/workflows/binaries.yml`) — uses `contents: write` to build and attach platform
  archives and `SHA256SUMS` to a GitHub Release.

No additional secrets or variables are needed.

## Trigger a release

Change `[workspace.package].version` in `app/Cargo.toml`, using a Cargo version without a `v` prefix:

```toml
[workspace.package]
version = "0.5.0-beta1"
```

Run `cargo check --workspace --manifest-path app/Cargo.toml` to update `app/Cargo.lock`, then commit both files
and merge or push to `main`. Both workflows compare the version with the previous push, run verification, create
Git tag `v0.5.0-beta1` if it does not exist yet, and publish their artifacts. You do not need to create or push
the tag yourself.

Other manifest changes skip publishing. Existing tags are never moved; use a new version for a different commit.
Both workflows run with separate concurrency groups and tolerate the other workflow creating the same tag first.
Tagging and publishing happen inside each workflow because tags created with `GITHUB_TOKEN` do not trigger another
workflow.

The generated tag must be valid for Docker: at most 128 ASCII letters, digits, underscores, dots or dashes.
Cargo versions with `+` build metadata are rejected by both workflows so tags stay consistent.

## Retrying a failed release

Rerun the failed workflow, or use **Run workflow** on `main` under **Actions → Publish Docker image** or
**Actions → Publish release binaries** to publish the current version. A tag already pointing at that commit is
reused, and existing GitHub Release assets are replaced with `--clobber`.

## Published artifacts

### Docker image

Only the version tag is published (for example, `ghcr.io/kdeconinck/rspot:v0.5.0-beta1`); no `latest` tag is added.
New GitHub container packages are private by default. To allow unauthenticated pulls, change the package visibility
to public in its GitHub package settings after the first publish.

To build and test the container locally:

```sh
docker build -t rspot:local .
docker run -it --rm rspot:local --help
docker run -it --rm -v "$PWD/examples:/work:ro" rspot:local test no-todo/rules.rspot
```

### Standalone binaries

Each GitHub Release attaches `SHA256SUMS` and one archive per target, containing `rspot` (or `rspot.exe`) and
`LICENSE` inside a `rspot-<tag>-<target>/` directory:

- `x86_64-unknown-linux-musl` (`.tar.gz`, static musl, tested natively)
- `aarch64-unknown-linux-musl` (`.tar.gz`, static musl, cross-compiled)
- `x86_64-apple-darwin` (`.tar.gz`, cross-compiled)
- `aarch64-apple-darwin` (`.tar.gz`, tested natively)
- `x86_64-pc-windows-msvc` (`.zip`, static MSVC CRT, tested natively)

Versions containing `-` (such as `0.5.0-beta1`) are marked as prereleases on GitHub. Binaries are currently unsigned.
