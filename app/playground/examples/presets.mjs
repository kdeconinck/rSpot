// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating the built-in csharp, json, and python lexical presets. */

/** Returns a workspace showing how built-in presets handle comments, strings, and patterns. */
export function presetsExampleWorkspace() {
  const definition = `// Feature: Lexical presets (preset csharp, preset json, preset python)
// Real case: Apply standard comment and string boundaries in three
// languages without rewriting the same ignore directives in every file.

source CSharpCode from "**/*.cs" {
  // 'preset csharp' skips // and /*..*/ comments, char literals, and
  // regular/verbatim strings — while still scanning inside $"" holes.
  preset csharp

  warn NO_LOCAL_TIME
    forbid "DateTime" "." "Now"
    message "Use 'DateTime.UtcNow' instead of 'DateTime.Now'."
    why "Local server time causes timezone and DST bugs."
}

source JsonConfig from "**/*.json" {
  // 'preset json' keeps string literals visible and provides the
  // reusable 'json_member = str ":"' pattern.
  preset json

  warn DEBUG_ENABLED
    forbid key:json_member "true"
    where key.first(":").unquote() == "debug"
    message "Disable debug mode in configuration."
    why "Debug mode exposes internal diagnostics in production."
}

source PythonScripts from "**/*.py" {
  // 'preset python' skips # comments and single/triple-quoted strings.
  preset python

  error NO_EVAL
    forbid "eval" parens
    message "Avoid eval() on dynamic input."
    why "Executing untrusted strings enables arbitrary code execution."
}

test "csharp preset ignores comments and plain strings" on CSharpCode """
  // DateTime.Now
  var label = "DateTime.Now";
""" expect none

test "json preset exposes member keys and values" on JsonConfig """
  { "debug": true }
""" expect DEBUG_ENABLED at 1

test "python preset ignores eval inside docstrings" on PythonScripts """
  # eval("ignored")
  doc = '''eval("ignored")'''
""" expect none`;

  return {
    definition,
    files: [
      {
        path: "src/Clock.cs",
        text: `// DateTime.Now inside a comment is skipped by preset csharp.
public class Clock {
  public string Label = "DateTime.Now"; // ignored string literal
  public string Stamp => $"now-{DateTime.Now}"; // checked inside hole!
}
`,
      },
      {
        path: "config/app.json",
        text: `{
  "service": "billing",
  "debug": true
}
`,
      },
      {
        path: "scripts/calc.py",
        text: `# eval("ignored in comment")
def compute(expr):
    return eval(expr)
`,
      },
    ],
  };
}
