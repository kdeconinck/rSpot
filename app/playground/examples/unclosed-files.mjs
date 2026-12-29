// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating zero-width lookahead and lookbehind assertions. */

/** Returns a workspace catching open() without with and bare except followed by pass. */
export function unclosedFilesExampleWorkspace() {
  const definition = `// Feature: Zero-width lookbehind ('not preceded by') & lookahead ('followed by')
// Real case: Catch resource leaks where open() is called without 'with',
// and bare 'except:' blocks that silently swallow errors with 'pass'.
// Neither assertion consumes tokens from the match span.

source Python from "**/*.py" {
  preset python

  // Lookbehind goes immediately BEFORE the token it checks.
  // Matches 'open(...)' only when the preceding token is NOT 'with'.
  warn OPEN_WITHOUT_WITH
    forbid not preceded by "with" call:"open" parens
    report call
    message "Wrap '{call}(...)' in a 'with' context manager."
    why "Unclosed file handles leak OS descriptors when exceptions occur."

  // Lookahead checks what comes next without including 'pass' in the span.
  error SWALLOWED_EXCEPTION
    forbid "except" ":" newline
    followed by "pass"
    message "Bare 'except:' silently swallows errors with 'pass'."
    why "Log or re-raise exceptions so failures stay diagnosable."
}

test "allows open() managed by with" on Python """
  with open("config.yml") as f:
      data = f.read()
""" expect none

test "flags open() without with" on Python """
  f = open("config.yml")
""" expect OPEN_WITHOUT_WITH at 1

test "flags bare except followed by pass" on Python """
  except:
      pass
""" expect SWALLOWED_EXCEPTION at 1

test "allows except that re-raises" on Python """
  except:
      raise
""" expect none`;

  return {
    definition,
    files: [
      {
        path: "src/loader.py",
        text: `# Safe: context manager closes the handle automatically.
def read_safe(path):
    with open(path) as handle:
        return handle.read()

# Unsafe: handle leaks if read() fails.
def read_leaky(path):
    handle = open(path)
    return handle.read()

# Unsafe: swallows every exception without logging.
def ignore_errors(fn):
    try:
        return fn()
    except:
        pass
`,
      },
    ],
  };
}
