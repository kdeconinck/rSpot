# Documentation site

The public documentation lives at **https://kdeconinck.github.io/rSpot/**. This folder contains its Markdown content,
shared shell, static assets, downloadable examples, and build/test tools. The design uses the playground's palette,
monospace stack, icon, and light/dark surfaces. No frontend packages, external fonts, analytics, or runtime service
are required. Python's Markdown parser is a build-time dependency only.

## Build and preview

From the repository root, create a local environment and install the pinned renderer:

```sh
python3 -m venv /tmp/rspot-docs-venv
/tmp/rspot-docs-venv/bin/pip install -r docs/site/requirements.txt
```

Build the real WASM engine and playground before assembling the site:

```sh
cd app
rustup target add wasm32-unknown-unknown
cargo build -p rspot-wasm --target wasm32-unknown-unknown --release
python3 playground/build.py
cd ..
/tmp/rspot-docs-venv/bin/python docs/site/build.py
python3 -m http.server 8000 --directory docs/dist
```

Open http://localhost:8000. `docs/dist/` is generated and ignored. Its contents can be served at the project URL or
any static host; navigation and assets use relative paths. For a different canonical site address, pass
`--origin https://example.com/path` to the build.
Use `--wasm /path/to/rspot_wasm.wasm` with a custom Cargo target directory.
Search data is bundled as a local script, so no search service or
fetch endpoint is required. The playground is copied into `/playground/` with its real embedded engine.

## Author and verify

Add a page to `pages.json` and create `content/<slug>.md`; the introduction uses `content/index.md`. Page ordering
controls sidebar groups and previous/next links. Use Markdown links such as `debugger.md#what-you-will-build` for
internal pages. `playground/` opens the live application, while `playground-guide.md` opens its guide.

The `{{example:path/to/file}}` directive inserts a downloadable file from `examples/` as a fenced block. Source
license headers are omitted in the displayed snippet. Link downloads with `downloads/path/to/file`. Prefer the
same file for the displayed code, download, and executable test to avoid drift.

From the repository root:

```sh
cargo build --release -p rspot-cli --manifest-path app/Cargo.toml
python3 docs/site/build.py
python3 -m unittest discover -s docs/site/tests -p 'test_*.py'
node docs/site/tests/search.mjs
node app/crates/rspot-cli/tests/html-model.mjs
```

The checks validate every generated internal link and anchor, page metadata, safe rendering, heading collisions,
search behavior, runnable downloads, and complete embedded policy examples through the actual CLI. Browser checks
use optional external Playwright tooling:

```sh
node docs/site/tests/browser.mjs /path/to/playwright/index.mjs
node app/crates/rspot-cli/tests/html-browser.mjs /path/to/playwright/index.mjs
```

They open the generated site, check navigation/search/keyboard flow, code copying, theme persistence, responsive
layout, and a real analysis in the bundled playground. No browser dependency ships with the documentation.

## Publish to GitHub Pages

The **Publish documentation and playground** workflow at `.github/workflows/docs.yml` installs stable Rust,
builds the CLI and WASM, and verifies the engine, playground, and documentation. It packages `docs/dist` as one
Pages artifact containing both applications. Pushes to `main` affecting site inputs publish automatically.
Pull requests and manual runs on other branches build and verify without deploying. Nothing is published by a
local build. Pages configuration runs in the deployment job with the required Pages permissions.

In repository **Settings → Pages**, select **GitHub Actions** as the publishing source. The workflow uses the
`github-pages` deployment environment and the Pages/OIDC permissions required by
[GitHub Pages documentation](https://docs.github.com/pages).
The project path is `/rSpot/`; the account-root site would require the `kdeconinck.github.io` repository instead.

For the first deployment, push the workflow to `main`, open **Actions → Publish documentation and playground**,
choose **Run workflow**, and select `main`. The deployment job links to the published site when it finishes:

- Documentation: https://kdeconinck.github.io/rSpot/
- Playground: https://kdeconinck.github.io/rSpot/playground/

The workflow uses the built-in `GITHUB_TOKEN` and does not require a personal access token. Repository and
`github-pages` environment rules still apply to deployment approvals.

The banner is copied from `assets/banner.webp`; its Windows `Zone.Identifier` companion is not used. Existing
Markdown files under `docs/` remain available in the checkout, while `docs/site/content/` is the published learning
path and reference.
