// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating relative path resolution with .resolvePath(file.dir). */

/** Returns a workspace joining relative '../' module references to analyzed files. */
export function resolvePathExampleWorkspace() {
  const definition = `// Feature: Relative path resolution (.resolvePath(base))
// Real case: Resolve 'source = "../mods/m.t"' relative to the referencing file's
// directory ('file.dir') and flag broken or root-escaping module references.

source Files from "**/*.t" {
  // Emit one File record for every module file so 'file.path' is joinable.
  fact File match "module" name:ident

  // Normalize relative paths textually (handling '\\', '.', '..', and '//').
  // Escaping references keep their leading '..' so they cannot match root files.
  fact Ref match "source" "=" path:str {
    target = path.unquote().resolvePath(file.dir)
  }
}

// Match each resolved reference path against an actual File's 'file.path'.
derive Links.Resolved from Files.Ref
  left join Files.File as target_file on (target == file.path)

// Flag any reference whose normalized target does not exist in the workspace.
error MISSING_MODULE
  for each r in Links.Resolved
  where !r.target_file.matched
  message "Missing module '{r.target}' referenced from '{r.file.path}'."
  why "Every relative source reference must resolve to an existing module file."

// Negative test: '../mods/m.t' from 'x/y/app.t' resolves to 'x/mods/m.t'.
test "resolves parent directory reference" {
  file "x/mods/m.t" = """
    module m
  """;
  file "x/y/app.t" = """
    source = "../mods/m.t"
  """;
  expect none
}

// Positive test: '../../../m.t' escapes root to '../m.t' and must not match 'm.t'.
test "keeps leading parent segments when escaping root" {
  file "m.t" = """
    module root_m
  """;
  file "x/y/app.t" = """
    source = "../../../m.t"
  """;
  expect MISSING_MODULE at 1
}`;

  return {
    definition,
    files: [
      { path: "m.t", text: "module root_m\n" },
      { path: "x/mods/m.t", text: "module m\n" },
      { path: "root.t", text: 'source = "./x/mods/m.t"\n' },
      {
        path: "x/y/app.t",
        text: `source = "../mods/m.t"\nsource = "../mods/missing.t"\nsource = "../../../m.t"\n`,
      },
    ],
  };
}
