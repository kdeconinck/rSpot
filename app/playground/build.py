# =====================================================================================================================
# == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
# == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
# =====================================================================================================================
"""Bundle the static playground and wasm without a package manager or runtime server."""
import base64
import json
from pathlib import Path
import re
import shutil
import sys


def module_source(path):
    """Remove static module declarations from our ordered, dependency-free bundle inputs."""
    source = re.sub(r"^import .+;\n", "", path.read_text(), flags=re.MULTILINE)
    return re.sub(r"^export ", "", source, flags=re.MULTILINE)


def embedded_string(name, value):
    """Encode a string in chunks that keep generated source within 120 columns."""
    # Split the original string so an escape sequence is never cut between JavaScript literals.
    chunks = []
    chunk = ""
    for char in value:
        if len(json.dumps(chunk + char)) > 115:
            chunks.append(json.dumps(chunk))
            chunk = ""
        chunk += char
    if chunk:
        chunks.append(json.dumps(chunk))
    return f"globalThis.{name} = [\n" + ",\n".join(chunks) + '\n].join("");\n'


def build(wasm_path):
    """Emit file://-compatible assets into the ignored playground/dist directory."""
    root = Path(__file__).resolve().parent
    wasm = Path(wasm_path).read_bytes()
    if not wasm.startswith(b"\0asm\x01\0\0\0"):
        raise ValueError("Expected a WebAssembly 1.0 binary")
    modules = [root.parent / "crates/rspot-wasm/browser.mjs"]
    modules.extend(root / name for name in [
        "workspace.mjs", "archive.mjs",
        "examples/presets.mjs", "examples/ignore-strings.mjs", "examples/hex-secrets.mjs",
        "examples/timeout-limits.mjs", "examples/exclude-generated.mjs", "examples/file-sets.mjs",
        "examples/named-expressions.mjs", "examples/nested-calls.mjs",
        "examples/unclosed-files.mjs", "examples/highlight-offender.mjs", "examples/empty-justifications.mjs",
        "examples/shell-true.mjs", "examples/method-parameters.mjs", "examples/async-without-await.mjs",
        "examples/endpoint-naming.mjs", "examples/route-labels.mjs", "examples/block-length.mjs",
        "examples/comparison-operators.mjs", "examples/boolean-operators.mjs", "examples/allowed-regions.mjs",
        "examples/duplicate-rules.mjs", "examples/unused-imports.mjs", "examples/env-var-reads.mjs",
        "examples/deprecated-helpers.mjs",
        "examples/helpers-in-allow.mjs", "examples/declaration-order.mjs", "examples/audit-annotations.mjs",
        "examples/same-line-order.mjs", "examples/rule-exemptions.mjs", "examples/package-quotas.mjs",
        "examples/pool-weights.mjs", "examples/per-file-facts.mjs", "examples/require-any.mjs",
        "examples/route-to-service.mjs", "examples/missing-handlers.mjs", "examples/circular-deps.mjs",
        "examples/union-permissions.mjs", "examples/enrich-endpoints.mjs", "examples/expand-placeholders.mjs",
        "examples/resolve-path.mjs", "examples/inline-suppressions.mjs", "examples/rule-tags.mjs",
        "examples/csharp-duplicate-routes.mjs", "examples/csharp-opa-routes.mjs",
        "examples/shipguard/repo.mjs", "examples/shipguard/modules.mjs", "examples/shipguard/index.mjs",
        "examples/debugger-lab.mjs", "examples/scenarios.mjs",
        "examples.mjs", "editor.mjs", "transport.mjs", "fix.mjs", "render.mjs", "diagnostics.mjs", "results.mjs",
        "facts.mjs", "plan-expand.mjs", "plan.mjs", "layout.mjs", "rule-import.mjs", "project.mjs",
        "tabs.mjs", "overview.mjs", "main.mjs",
    ])
    scripts = [module_source(module) for module in modules]
    # Keep generated lines within the repository's 120-column limit.
    encoded = base64.b64encode(wasm).decode("ascii")
    chunks = [encoded[index:index + 100] for index in range(0, len(encoded), 100)]
    data = "globalThis.RSPOT_WASM = [\n" + "\n".join(f'"{chunk}",' for chunk in chunks) + '\n].join("");\n'
    worker = scripts[0] + "\n" + module_source(root / "worker.mjs")
    data += embedded_string("RSPOT_WORKER", worker)
    output = root / "dist"
    output.mkdir(exist_ok=True)
    for name in ["index.html", "style.css", "favicon.svg"]:
        shutil.copyfile(root / name, output / name)
    license_header = "\n".join(scripts[0].splitlines()[:4]) + "\n"
    (output / "playground.js").write_text(license_header + data + "(async () => {\n" + "\n".join(scripts) + "\n})();\n")
    print(f"Open {output / 'index.html'} in a browser.")


if __name__ == "__main__":
    build(sys.argv[1] if len(sys.argv) > 1 else "target/wasm32-unknown-unknown/release/rspot_wasm.wasm")
