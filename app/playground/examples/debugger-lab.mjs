// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Workspace builders for the Debugger Lab starting point and steps 1-4. */

const ROUTES_CONF = `# Public orders endpoint
route GET "/orders" {
  retries = 3;
  public = true;
}
route GET "/health" {
  public = false;
}
`;

const DEBUGGER_START = `// Debugger Lab · Starting point
// Follow the 4 stages of the Debugger Lab on routes.conf:
//   Step 1: Observe the lexical surface (Tokens tab)
//   Step 2: Make a forbidden pattern visible (Parse tree tab)
//   Step 3: Turn structure into Route facts (Facts tab)
//   Step 4: Enforce PUBLIC_ROUTE & DUPLICATE_ROUTE with tests (Tests tab)

source Routes from "**/*.conf" {
  ignore comments "#"
  ignore strings "\\""
}
`;

const DEBUGGER_STEP_1 = `// Stage 1 (Lexing): open the Tokens tab on routes.conf to inspect
// recognized tokens, skipped comments/strings, and byte spans.
source Routes from "**/*.conf" {
  ignore comments "#"
  ignore strings "\\""

  fact Route match "route" verb:ident path:str body:braces
}
`;

const DEBUGGER_STEP_2 = `// Stage 2 (Parsing): open the Parse tree tab on routes.conf to inspect
// the matched pattern tree, captures, and how 'where' filters matches.
source Routes from "**/*.conf" {
  ignore comments "#"
  ignore strings "\\""

  warn PUBLIC_ROUTE
    forbid "route" verb:ident path:str body:braces
    where body contains ("public" "=" "true")
    message "Route '{verb} {path.unquote()}' is public."
}
`;

const DEBUGGER_STEP_3 = `// Stage 3 (Facts): open the Facts tab on routes.conf to inspect extracted
// Route records and their computed 'is_public' boolean field.
source Routes from "**/*.conf" {
  ignore comments "#"
  ignore strings "\\""

  fact Route match "route" verb:ident path:str body:braces {
    is_public = body contains ("public" "=" "true")
  }
}
`;

const DEBUGGER_STEP_4 = `// Stage 4 (Rules & Tests): enforce PUBLIC_ROUTE and DUPLICATE_ROUTE,
// verified by positive, negative, nested-body, and multi-file tests.
source Routes from "**/*.conf" {
  ignore comments "#"
  ignore strings "\\""

  fact Route match "route" verb:ident path:str body:braces {
    is_public = body contains ("public" "=" "true")
  }

  warn PUBLIC_ROUTE
    for each r in Route
    where r.is_public
    message "Route '{r.verb} {r.path.unquote()}' is public."
    why "Review whether anonymous access is intentional."

  error DUPLICATE_ROUTE
    unique Route by (verb, path)
    message "Duplicate route '{verb} {path.unquote()}'."
}

test "Reports a public route." on Routes """
  route GET "/orders" { public = true; }
""" expect PUBLIC_ROUTE at 1

test "Allows a private route with a misleading comment." on Routes """
  route GET "/orders" {
    # public = true;
    public = false;
  }
""" expect none

test "Allows nested private routes without crossing into the next body." on Routes """
  route GET "/a" { retry { count = 3; } public = false; }
  route GET "/b" { public = false; }
""" expect none

test "Reports a duplicate route across files." {
  file "a.conf" = """
    route GET "/orders" { public = false; }
  """;
  file "b.conf" = """
    route GET "/orders" { public = false; }
  """;
  expect DUPLICATE_ROUTE at 1
}
`;

function debuggerWorkspace(definition) {
  return {
    definition,
    files: [{ path: "routes.conf", text: ROUTES_CONF }],
  };
}

/** Debugger Lab starting point with routes.conf ready. */
export function debuggerStartWorkspace() {
  return debuggerWorkspace(DEBUGGER_START);
}

/** Debugger Lab step 1: lexical surface (Tokens view). */
export function debuggerStep1Workspace() {
  return debuggerWorkspace(DEBUGGER_STEP_1);
}

/** Debugger Lab step 2: forbidden pattern (Parse tree view). */
export function debuggerStep2Workspace() {
  return debuggerWorkspace(DEBUGGER_STEP_2);
}

/** Debugger Lab step 3: extracted facts (Facts view). */
export function debuggerStep3Workspace() {
  return debuggerWorkspace(DEBUGGER_STEP_3);
}

/** Debugger Lab step 4: rules and inline tests (Tests & Findings views). */
export function debuggerStep4Workspace() {
  return debuggerWorkspace(DEBUGGER_STEP_4);
}
