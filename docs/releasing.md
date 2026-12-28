# Release rSpot

Publishing uses GitHub Container Registry and the built-in `GITHUB_TOKEN` with `contents: write` and
`packages: write` permissions.
No additional secrets or variables are needed. Images are published under the lowercase GitHub repository name.

To release, change `[workspace.package].version` in `app/Cargo.toml`, using a Cargo version without a `v` prefix:

```toml
[workspace.package]
version = "0.5.0-beta1"
```

Run `cargo check --workspace --manifest-path app/Cargo.toml` to update `app/Cargo.lock`, then commit both files
and merge or push to `main`. The workflow compares the version with the previous push, builds the image, runs
the Rust workspace tests and container smoke tests, creates Git tag `v0.5.0-beta1`, and publishes
`ghcr.io/kdeconinck/rspot:v0.5.0-beta1`. You do not need to create or push the tag yourself.

Other manifest changes skip publishing. Existing tags are never moved; use a new version for a different commit.
For a failed release, rerun the workflow, or use **Actions → Publish Docker image → Run workflow** on `main`
to publish the current version. A tag already pointing at that commit is reused, allowing publishing to retry.
Tagging and publishing happen in the same workflow because tags created with `GITHUB_TOKEN` do not trigger
another workflow.

The generated tag must be valid for Docker: at most 128 ASCII letters, digits, underscores, dots or dashes.
Cargo versions with `+` build metadata are rejected. Only the version tag is published; no `latest` tag is added.

New GitHub container packages are private by default. To allow unauthenticated pulls, change the package visibility
to public in its GitHub package settings after the first publish.

To build and test the container locally:

```sh
docker build -t rspot:local .
docker run -it --rm rspot:local --help
docker run -it --rm -v "$PWD/examples:/work:ro" rspot:local test no-todo/rules.rspot
```
