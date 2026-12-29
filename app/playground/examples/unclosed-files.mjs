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
  // Skip # comments and Python string literals before checking call context.
  preset python

  // Lookbehind ('not preceded by "with"') goes immediately BEFORE the token it checks.
  // - Matches 'open(...)' only when the previous token is NOT 'with'.
  // - 'report call' underlines just 'open' rather than the entire argument list.
  warn OPEN_WITHOUT_WITH
    forbid not preceded by "with" call:"open" parens
    report call
    message "Wrap '{call}(...)' in a 'with' context manager."
    why "Unclosed file handles leak OS descriptors when exceptions occur."

  // Lookahead ('followed by "pass"') checks what comes after the colon and newline
  // without including 'pass' in the diagnostic span.
  error SWALLOWED_EXCEPTION
    forbid "except" ":" newline
    followed by "pass"
    message "Bare 'except:' silently swallows errors with 'pass'."
    why "Log or re-raise exceptions so failures stay diagnosable."
}

// Negative test: 'open' is immediately preceded by 'with', so lookbehind fails.
test "allows open() managed by with" on Python """
  with open("config.yml") as f:
      data = f.read()
""" expect none

// Positive test: 'open' is preceded by '=', not 'with', so rule fires.
test "flags open() without with" on Python """
  f = open("config.yml")
""" expect OPEN_WITHOUT_WITH at 1

// Positive test: bare 'except:' followed by 'pass' on the next line triggers.
test "flags bare except followed by pass" on Python """
  except:
      pass
""" expect SWALLOWED_EXCEPTION at 1

// Negative test: re-raising with 'raise' does not match 'followed by "pass"'.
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
