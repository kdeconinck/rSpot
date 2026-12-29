// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Real-world Python security & style rules showcasing custom tokens, lookaround, and recursion. */

const pythonRules = `// Real-world Python security & style checks.
// Showcases: preset python, multiple 'from' globs, custom 'token',
// lookahead/lookbehind, recursive 'pattern', 'newline', flat skip '...',
// string concatenation (+), format(), escaped {{braces}}, and tags.

source Python from "**/*.py", "**/*.pyi" excluding "**/migrations/**" {
  // Built-in Python preset: ignores # comments and single/triple-quoted strings.
  preset python

  // Custom token with character literals, ranges, alternation, and '+' quantifier.
  // Catches hardcoded hex API keys or signing secrets like 0xdeadbeef1234.
  token hex_literal = '0' 'x' ('0'..'9' | 'a'..'f' | 'A'..'F')+

  // Recursive pattern matching arbitrarily nested dotted names (e.g. a.b.c).
  pattern dotted_name = ident ("." dotted_name)?

  // 1) Lookbehind: flag 'open(...)' when NOT preceded by 'with'.
  // Zero-width 'not preceded by' checks the token immediately before 'open'.
  warn OPEN_WITHOUT_WITH
    forbid not preceded by "with" call:"open" parens
    report call
    message "Wrap '{call}(...)' in a 'with' statement."
    why "Unclosed file handles leak OS descriptors on exceptions."
    tags "reliability", "resources"

  // 2) Lookahead + 'newline': flag bare 'except:' immediately followed by 'pass'.
  // Zero-width 'followed by' checks without consuming the next token.
  error SWALLOWED_EXCEPTION
    forbid "except" ":" newline
    followed by "pass"
    message "Bare 'except:' swallows errors with 'pass'."
    why "Log or re-raise exceptions so failures stay visible."
    tags "reliability", "security"

  // 3) Forbid dynamic code execution; demonstrates escaped {{braces}} in templates.
  error NO_DYNAMIC_EXEC
    forbid fn:("eval" | "exec") parens
    report fn
    message "Avoid {fn}() — use ast.literal_eval or a {{safe}} parser."
    why "Executing untrusted strings enables arbitrary code execution."
    tags "security"

  // 4) Custom token detection: flag long hardcoded hex secrets.
  warn HARDCODED_HEX_KEY
    forbid "key" "=" secret:hex_literal
    where secret.length() >= 10
    report secret
    message "Hardcoded hex literal '{secret}' ({secret.length()} chars) looks like a key."
    why "Load signing keys from environment variables or a secret store."
    tags "security"

  // 5) Recursive pattern matching dotted calls like 'subprocess.run(...)'.
  // Uses flat skip '...' within the same line to catch shell=True flags.
  // Tip: prefer balanced 'parens' when calls span multiple lines.
  error SHELL_TRUE_EXEC
    forbid target:dotted_name "(" ... "shell" "=" "True"
    where target.endsWith(".run") || target.endsWith(".Popen")
    message "Unsafe call to '{target}(..., shell=True)'."
    why "Pass an argument list instead of invoking a shell."
    tags "security"

  // 6) Track imports and flag wildcard imports (from pkg import *).
  fact Import
    match "from" mod:dotted_name "import" "*"

  warn NO_WILDCARD_IMPORT
    for each imp in Import
    message "Wildcard import from '{imp.mod}' hides where names come from."
    why "Import explicit symbols to keep dependencies readable."
    tags "style"

  // 7) Combine string concatenation '+' and format() in computed fields.
  fact Route
    match "@app" "." verb:("get" | "post" | "delete") "(" path:str ")" {
      label = verb.lower() + " " + path.unquote()
      summary = format("{verb.lower()} -> {path.unquote()}")
    }

  info DEBUG_ROUTE_EXPOSED
    for each r in Route
    where r.path.unquote().startsWith("/debug")
    message "Debug route '{r.label}' should not ship to production."
    why "Disable diagnostic endpoints outside local development."
    tags "security"
}

test "allows open() inside a with statement" on Python """
  with open("data.txt") as handle:
      content = handle.read()
""" expect none

test "flags open() without a with statement" on Python """
  handle = open("data.txt")
""" expect OPEN_WITHOUT_WITH at 1

test "flags bare except followed by pass" on Python """
  except:
      pass
""" expect SWALLOWED_EXCEPTION at 1

test "flags hardcoded long hex key" on Python """
  key = 0xdeadbeef1234
""" expect HARDCODED_HEX_KEY at 1

test "ignores short hex constants" on Python """
  key = 0xff00
""" expect none

test "flags subprocess.run with shell=True" on Python """
  subprocess.run("ls -la", shell=True)
""" expect SHELL_TRUE_EXEC at 1

test "ignores eval inside comments and triple-quoted docstrings" on Python """
  # eval("ignored")
  doc = '''
  exec("also ignored")
  '''
""" expect none

test "flags wildcard import" on Python """
  from os.path import *
""" expect NO_WILDCARD_IMPORT at 1`;

const appPy = `# Web API module — mix of safe patterns and real findings.
from os.path import *
import subprocess

# Safe: context manager closes the file handle automatically.
def read_banner():
    with open("banner.txt") as f:
        return f.read()

# Unsafe: handle leaks if read() raises an error.
def read_raw_config(path):
    handle = open(path)
    return handle.read()

# Unsafe: hardcoded signing key (14 chars including 0x).
signing_key = 0xdeadbeef
key = 0xabcdef123456

def run_export(target):
    try:
        subprocess.run(target, shell=True)
    except:
        pass

def evaluate_formula(expr):
    # Python '#' comments also support inline spot:ignore suppressions.
    # spot:ignore NO_DYNAMIC_EXEC -- sandboxed formula demo
    return eval(expr)

@app.get("/debug/env")
def debug_env():
    return {"ok": True}
`;

const stubsPyi = `# Type stub file matched by the second glob "**/*.pyi".
def compute_total(items):
    return eval("0")
`;

/** Returns a Python showcase workspace covering custom tokens, lookaround, and recursive patterns. */
export function pythonExampleWorkspace() {
  return {
    definition: pythonRules,
    files: [
      { path: "src/app.py", text: appPy },
      { path: "stubs/math_utils.pyi", text: stubsPyi },
    ],
  };
}
