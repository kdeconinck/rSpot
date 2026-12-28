# =====================================================================================================================
# == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
# == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
# =====================================================================================================================
"""Bundle the static playground and wasm without a package manager or runtime server."""
import base64
from pathlib import Path
import re
import shutil
import sys


def build(wasm_path):
    """Emit file://-compatible assets into the ignored playground/dist directory."""
    root = Path(__file__).resolve().parent
    wasm = Path(wasm_path).read_bytes()
    if not wasm.startswith(b"\0asm\x01\0\0\0"):
        raise ValueError("Expected a WebAssembly 1.0 binary")
    modules = [root.parent / "crates/rspot-wasm/browser.mjs"]
    modules.extend(root / name for name in ["workspace.mjs", "archive.mjs", "render.mjs", "main.mjs"])
    scripts = []
    for module in modules:
        source = module.read_text()
        source = re.sub(r"^import .+;\n", "", source, flags=re.MULTILINE)
        scripts.append(re.sub(r"^export ", "", source, flags=re.MULTILINE))
    # Keep generated lines within the repository's 120-column limit.
    encoded = base64.b64encode(wasm).decode("ascii")
    chunks = [encoded[index:index + 100] for index in range(0, len(encoded), 100)]
    data = "globalThis.RSPOT_WASM = [\n" + "\n".join(f'"{chunk}",' for chunk in chunks) + '\n].join("");\n'
    output = root / "dist"
    output.mkdir(exist_ok=True)
    for name in ["index.html", "style.css"]:
        shutil.copyfile(root / name, output / name)
    license_header = "\n".join(scripts[0].splitlines()[:4]) + "\n"
    (output / "playground.js").write_text(license_header + data + "(async () => {\n" + "\n".join(scripts) + "\n})();\n")
    print(f"Open {output / 'index.html'} in a browser.")


if __name__ == "__main__":
    build(sys.argv[1] if len(sys.argv) > 1 else "target/wasm32-unknown-unknown/release/rspot_wasm.wasm")
