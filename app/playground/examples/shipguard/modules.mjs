// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Cumulative ShipGuard .rspot modules aligned with Parts 1-11 of the documentation tutorial. */

export const SHIPGUARD_START_ENTRY = `// ShipGuard · Starting Point
// Follow along with Parts 1-8 of the documentation tutorial!
// The full OrderFlow polyglot repository is already loaded on the left.
//
// Tip: Start by adding a source block, or load "ShipGuard · Part 1" from
// the example picker to inspect each chapter's completed checkpoint.

source StarterNotes from "**/*.md" {
  info FOUND_README
    forbid "#"
    message "Documentation file found — ready to build ShipGuard!"
    tags "starter"
}
`;

export const SHARED_MODULE = `// policies/shared.rspot — Reusable file sets, define helpers, and shared patterns.

files ProductionCode = "**/*.cs"
  excluding "**/*Tests/**", "**/*.Tests.*/**", "**/obj/**", "**/bin/**"

define component_key(dir) = dir.last("/").lower().replace(".", "_")
define is_prod_env(env) = env in ("prod", "production")

pattern http_verb = "MapGet" | "MapPost" | "MapPut" | "MapDelete"
`;

export const PART1_SOURCE = `// policies/foundation.rspot — Part 1: Sources, file sets, excluding, and define.

source ApiCode from ProductionCode excluding "**/Generated/**" {
  warn NO_TODO
    forbid "TODO"
    message "Resolve TODO in production API code."
    why "Tracked work should reference an issue instead of leaving TODO markers."
    tags "hygiene"
}

source Services from "**/*.flow" {
  fact ServiceMarker per file {
    component = component_key(file.dir)
  }

  warn PROD_DEBUG
    forbid "debug" "=" env:str
    where is_prod_env(env.unquote())
    message "Debug mode must not be enabled in '{env.unquote()}'."
    tags "security", "ci"
}
`;

export const LEXICAL_MODULE = `// policies/lexical.rspot — Part 2: Presets, doc_comment, interpolations, tokens.

source OrdersCSharp from ProductionCode excluding "**/Generated/**" {
  ignore comments "//", "/*".."*/" except "///", "/**".."*/"
  ignore strings "\\"", "@\\"".."\\"" except "$\\"".."{"

  warn NO_LOCAL_NOW
    forbid "DateTime" "." prop:ident
    where prop == "Now"
    report prop
    message "Use DateTime.UtcNow instead of '{prop}'."
    why "Keep stored timestamps independent of server timezone."
    fix "UtcNow"
    tags "reliability", "ci"

  warn DOC_HAS_TODO
    forbid doc:doc_comment
    where doc.includes("TODO")
    message "Remove TODO from documentation comment."
    tags "docs"
}

source ConfigCheck from "**/*.flow" {
  ignore comments "#"

  warn ZERO_TIMEOUT
    forbid "timeout" "=" n:int
    where n < 1
    message "Timeout must be positive, got '{n}'."
    tags "reliability"
}

source Secrets from "**/*.py" {
  preset python
  token hex_key = '0' 'x' ('0'..'9' | 'a'..'f' | 'A'..'F')+

  error HARDCODED_HEX_KEY
    forbid k:hex_key
    where k.length() >= 10
    message "Hardcoded hexadecimal key '{k}'."
    why "Load credentials from a secret manager instead."
    tags "security", "ci"
}
`;

export const PATTERNS_MODULE = `// policies/patterns.rspot — Part 3: Shared patterns, lookarounds, report, fixes.

source PatternChecks from ProductionCode excluding "**/Generated/**" {
  preset csharp

  info LEGACY_MAP
    forbid "app" "." verb:http_verb
    where verb == "MapGet"
    report verb
    message "Inspect GET route registration '{verb}'."
    tags "api"

  info EMPTY_JUSTIFICATION
    forbid "SuppressMessage" parens match ("Justification" "=" reason:str)
    where reason.unquote().trim() == ""
    message "SuppressMessage has an empty justification ({reason})."
    tags "hygiene"

  warn UNSAFE_HTTP_CALL
    forbid not preceded by "safe" call:"http" "." ident
    report call
    message "Wrap '{call}' call with safety guard."
    tags "security"

  warn DROP_REDUNDANT_SEMICOLON
    forbid ";" extra:";"
    report extra
    message "Remove redundant semicolon."
    fix delete extra
    tags "style"

  warn REPLACE_STUB_EXCEPTION
    forbid stmt:("throw" "new" "NotImplementedException" parens ";")
    message "Replace stub exception with an explicit guard."
    fix stmt with """
      // TODO: implement
      {line_indent(stmt)}throw new InvalidOperationException("Not yet implemented");
    """
    tags "hygiene"
}
`;

export const EXPRESSIONS_MODULE = `// policies/expressions.rspot — Part 4: Operators, quantifiers, has_comment.

source FlowExprs from "**/*.flow" {
  ignore comments "#"

  warn BAD_REGION
    forbid "region" "=" region:str
    where region.unquote() not in ("eu-west-1", "eu-central-1", "us-east-1")
    message "Region '{region.unquote()}' is not approved."
    tags "compliance"

  error RETRY_LIMIT
    forbid "retries" "=" n:int
    where n + 1 > 6
    message "Retry count {n} exceeds maximum of 5."
    tags "reliability"

  warn EMPTY_RULE_TAG
    forbid "rule" name:ident body:braces
    where any hit in body matching ("tag" "=" val:str) (hit.val.unquote() == "")
    message "Rule '{name}' contains an empty tag value."
    tags "hygiene"
}

source CSharpExprs from ProductionCode excluding "**/Generated/**" {
  preset csharp

  warn UNSAFE_PARAM
    forbid "public" ident ident params:parens
    where any p in params by "," (p.startsWith("object "))
    message "Avoid untyped 'object' parameter."
    tags "safety"

  warn ASYNC_WITHOUT_AWAIT
    forbid "async" ident ident parens body:braces
    where count(body, "await") == 0
    message "Async method has no 'await' inside its body."
    tags "reliability"

  warn EMPTY_CATCH
    forbid "catch" body:braces
    where body.compact() == "{}" && !has_comment(body)
    message "Empty catch block must explain why the error is ignored."
    tags "reliability"
}
`;

export const FACTS_MODULE = `// policies/facts.rspot — Part 5: Facts, nested match, per file, unique, joins.

source JsonConfig from "**/appsettings.json" {
  preset json

  fact FlagOverride match "\\\"feature_flags\\\"" ":" braces match (key:str ":") {
    clean_key = key.unquote()
  }

  fact Settings per file

  warn BANNED_FLAG
    for each f in FlagOverride
    where f.clean_key == "allowPlainText"
    message "Banned feature flag '{f.clean_key}' in '{f.file.name}'."
    tags "security", "ci"
}

source DevConfig from "**/appsettings.Development.json" {
  fact Settings per file
}

source RegoPolicy from "**/*.rego" {
  ignore comments "#"
  fact Rule match "rule" name:ident "{"
  fact AllowRule match "allow" name:ident body:braces
  fact SharedCall match "shared" "." fn:ident

  error DUPLICATE_RULE
    unique Rule by (file.dir, name)
    message "Duplicate rule '{name}' in package '{file.dir}'."
    tags "policy"
}

source FlowDocs from "**/*.flow" {
  ignore comments "#"
  fact Endpoint match "route" verb:ident path:str handler:ident
  fact DocEntry match "doc" verb:ident path:str
}

source RepoLicense from "LICENSE" {
  fact File per file
}
`;

export const FACTS_JOINS = `// Top-level joins & repository presence (Part 5).

warn MISSING_DEV_CONFIG
  require JsonConfig.Settings matching DevConfig.Settings on (file.dir)
  message "Directory '{file.dir}' is missing 'appsettings.Development.json'."
  tags "config"

info SHARED_IN_ALLOW
  forbid RegoPolicy.SharedCall within RegoPolicy.AllowRule
  message "shared.{fn} called inside '{parent.name}' (line {line})."
  tags "policy"

error UNDOCUMENTED_ENDPOINT
  require FlowDocs.Endpoint matching FlowDocs.DocEntry on (verb, path)
  unless verb == "OPTIONS"
  message "Endpoint '{verb} {path.unquote()}' is undocumented."
  tags "api"

error MISSING_LICENSE
  require any RepoLicense.File
  message "The repository has no LICENSE file."
  why "Every repository must declare a license."
  tags "compliance"
`;

export const GRAPHS_MODULE = `// policies/graphs.rspot — Part 6: group, sum, lookup, resolve, derive, union.

source Pools from "**/*.flow" {
  ignore comments "#"
  fact Backend match "backend" pool:ident "weight" "=" weight:int
  fact Edge match "dep" from:ident "->" to:ident
  fact RouteLink match "route" path:str handler:ident
}

source Vars from "**/*.env" {
  ignore comments "#"
  fact Setting match key:ident "=" val:str {
    raw_value = val.unquote()
    expanded = resolve(raw_value, matching Vars.Setting on (key), raw_value, "\${", "}")
  }
}

source Owners from "**/*.owners" {
  fact Service match "service" name:ident "tier" tier:ident
}

source HandlerSource from ProductionCode excluding "**/Generated/**" {
  preset csharp
  fact Handler match "handler" name:ident "service" svc:ident
  fact Permission match "perm" name:str
}

source RegoPerm from "**/*.rego" {
  ignore comments "#"
  fact Permission match "perm" name:str
}

source TfPerm from "**/*.tf" {
  ignore comments "#"
  fact Permission match "perm" name:str
}
`;

export const GRAPHS_RULES = `// Top-level aggregation, resolve, derive, transitive & union rules (Part 6).

error POOL_WEIGHT_INVALID
  group Pools.Backend by (pool)
  where sum(weight) != 100
  message "Pool '{pool}' weights sum to {sum(weight)}, expected 100."
  tags "reliability"

error INSECURE_EXPANDED_URL
  for each s in Vars.Setting
  where s.key == "endpoint" && s.expanded.startsWith("http://")
  message "Resolved endpoint '{s.expanded}' must use https://."
  tags "security", "ci"

derive Graph.RouteHandler from Pools.RouteLink
  join HandlerSource.Handler as h on (handler == name) {
    service = h.svc
  }

derive Graph.RouteService from Graph.RouteHandler
  left join Owners.Service as s on (service == name)

error LEGACY_OR_MISSING_SERVICE
  for each r in Graph.RouteService
  where !r.s.matched || r.s.tier == "legacy"
  message "Route '{r.path.unquote()}' targets missing or legacy service '{r.service}'."
  tags "architecture"

derive Pools.Cycles from Pools.Edge
  transitive on (to == from) as end
  max depth 8
  where from == end.to

error CIRCULAR_DEP
  for each c in Pools.Cycles
  message "Circular dependency involving '{c.from}' ({c.depth} hop(s))."
  tags "architecture"

derive All.Permission from HandlerSource.Permission
  union RegoPerm.Permission
  union TfPerm.Permission

error DUPLICATE_PERMISSION
  group All.Permission by (name)
  where count() > 1
  message "Permission '{name}' is declared more than once ({count} times)."
  tags "security"
`;

export const TESTS_MODULE = `// policies/tests.rspot — Part 7: Single-file, clean, multi-file, repo & fix tests.
import "lexical.rspot"
import "facts.rspot"

test "Replaces DateTime.Now with UtcNow." on OrdersCSharp """
  var d = DateTime.Now;
""" expect NO_LOCAL_NOW at 1 fix """
  var d = DateTime.UtcNow;
"""

test "Ignores DateTime.Now inside comment." on OrdersCSharp """
  // DateTime.Now
""" expect none

test "Flags hardcoded hex key in Python." on Secrets """
  api_key = 0xdeadbeef12
""" expect HARDCODED_HEX_KEY at 1

test "Flags duplicate Rego rule in same directory." {
  file "LICENSE" = """ok""";
  file "rego/authz/a.rego" = """rule dup { }""";
  file "rego/authz/b.rego" = """rule dup { }""";
  expect DUPLICATE_RULE at 1
}

test "Reports missing LICENSE file." {
  file "README.md" = """# OrderFlow""";
  expect MISSING_LICENSE
}
`;

export const ORDERING_DETECT_MODULE = `// policies/ordering.rspot — Part 9: Detecting using order, grouping & spacing.

define is_system_ns(ns) = ns == "System" || ns.startsWith("System.")

pattern ns_name = ident ("." ident)*
pattern using_stmt = "using" ns_name ";"

source Ordering from ProductionCode excluding "**/Generated/**" {
  preset csharp

  warn MOVE_USINGS_INSIDE_NAMESPACE
    forbid
      region:(
        usings:(using_stmt (newline+ using_stmt)*)
        newline+
        header:("namespace" ns_name "{")
      )
    message "Move using directives inside the namespace declaration."
    tags "style"

  warn GROUP_SYSTEM_USINGS
    forbid
      pair:(
        first:("using" first_ns:ns_name ";")
        nl:newline+
        second:("using" second_ns:ns_name ";")
      )
    where !is_system_ns(first_ns.compact()) && is_system_ns(second_ns.compact())
    message "Move System using '{second_ns.compact()}' before '{first_ns.compact()}'."
    tags "style"

  warn SORT_USINGS
    forbid
      pair:(
        first:("using" first_ns:ns_name ";")
        nl:newline+
        second:("using" second_ns:ns_name ";")
      )
    where is_system_ns(first_ns.compact()) == is_system_ns(second_ns.compact())
      && first_ns.compact().lower() > second_ns.compact().lower()
    message "Sort '{second_ns.compact()}' before '{first_ns.compact()}'."
    tags "style"

  warn COMPACT_SAME_USING_GROUP
    forbid
      first:("using" first_ns:ns_name ";")
      gap:(newline newline+)
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) == is_system_ns(second_ns.compact())
    report gap
    message "Remove blank line inside the same using group."
    tags "style"

  warn SEPARATE_USING_GROUPS
    forbid
      first:("using" first_ns:ns_name ";")
      nl:newline
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) && !is_system_ns(second_ns.compact())
    report second
    message "Insert a blank line before non-System using '{second_ns.compact()}'."
    tags "style"

  warn BLANK_LINE_AFTER_USINGS
    forbid
      last_using:using_stmt
      nl:newline
      not followed by ("using" | newline | "}")
    report last_using
    message "Add a blank line after the using block."
    tags "style"
}
`;

export const ORDERING_FIXES_MODULE = `// policies/ordering.rspot — Part 10: Swaps, line_indent, fix before & fix after.

define is_system_ns(ns) = ns == "System" || ns.startsWith("System.")

pattern ns_name = ident ("." ident)*
pattern using_stmt = "using" ns_name ";"

source Ordering from ProductionCode excluding "**/Generated/**" {
  preset csharp

  warn MOVE_USINGS_INSIDE_NAMESPACE
    forbid
      region:(
        usings:(using_stmt (newline+ using_stmt)*)
        newline+
        header:("namespace" ns_name "{")
      )
    message "Move using directives inside the namespace declaration."
    tags "style"

  warn GROUP_SYSTEM_USINGS
    forbid
      pair:(
        first:("using" first_ns:ns_name ";")
        nl:newline+
        second:("using" second_ns:ns_name ";")
      )
    where !is_system_ns(first_ns.compact()) && is_system_ns(second_ns.compact())
    message "Move System using '{second_ns.compact()}' before '{first_ns.compact()}'."
    fix pair with "{second}{nl}{line_indent(first)}{first}"
    tags "style"

  warn SORT_USINGS
    forbid
      pair:(
        first:("using" first_ns:ns_name ";")
        nl:newline+
        second:("using" second_ns:ns_name ";")
      )
    where is_system_ns(first_ns.compact()) == is_system_ns(second_ns.compact())
      && first_ns.compact().lower() > second_ns.compact().lower()
    message "Sort '{second_ns.compact()}' before '{first_ns.compact()}'."
    fix pair with "{second}{nl}{line_indent(first)}{first}"
    tags "style"

  warn COMPACT_SAME_USING_GROUP
    forbid
      first:("using" first_ns:ns_name ";")
      gap:(newline newline+)
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) == is_system_ns(second_ns.compact())
    report gap
    message "Remove blank line inside the same using group."
    fix gap with "\\n"
    tags "style"

  warn SEPARATE_USING_GROUPS
    forbid
      first:("using" first_ns:ns_name ";")
      nl:newline
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) && !is_system_ns(second_ns.compact())
    report second
    message "Insert a blank line before non-System using '{second_ns.compact()}'."
    fix before nl "\\n"
    tags "style"

  warn BLANK_LINE_AFTER_USINGS
    forbid
      last_using:using_stmt
      nl:newline
      not followed by ("using" | newline | "}")
    report last_using
    message "Add a blank line after the using block."
    fix after nl "\\n"
    tags "style"
}
`;

export const ORDERING_MODULE = `// policies/ordering.rspot — Part 11: next_indent, .indent & complete ordering.

define is_system_ns(ns) = ns == "System" || ns.startsWith("System.")

pattern ns_name = ident ("." ident)*
pattern using_stmt = "using" ns_name ";"

source Ordering from ProductionCode excluding "**/Generated/**" {
  preset csharp

  warn MOVE_USINGS_INSIDE_NAMESPACE
    forbid
      region:(
        usings:(using_stmt (newline+ using_stmt)*)
        newline+
        header:("namespace" ns_name "{")
      )
    message "Move using directives inside the namespace declaration."
    fix region with "{header}\\n{usings.indent(next_indent(header, \\"    \\"))}"
    tags "style"

  warn GROUP_SYSTEM_USINGS
    forbid
      pair:(
        first:("using" first_ns:ns_name ";")
        nl:newline+
        second:("using" second_ns:ns_name ";")
      )
    where !is_system_ns(first_ns.compact()) && is_system_ns(second_ns.compact())
    message "Move System using '{second_ns.compact()}' before '{first_ns.compact()}'."
    fix pair with "{second}{nl}{line_indent(first)}{first}"
    tags "style"

  warn SORT_USINGS
    forbid
      pair:(
        first:("using" first_ns:ns_name ";")
        nl:newline+
        second:("using" second_ns:ns_name ";")
      )
    where is_system_ns(first_ns.compact()) == is_system_ns(second_ns.compact())
      && first_ns.compact().lower() > second_ns.compact().lower()
    message "Sort '{second_ns.compact()}' before '{first_ns.compact()}'."
    fix pair with "{second}{nl}{line_indent(first)}{first}"
    tags "style"

  warn COMPACT_SAME_USING_GROUP
    forbid
      first:("using" first_ns:ns_name ";")
      gap:(newline newline+)
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) == is_system_ns(second_ns.compact())
    report gap
    message "Remove blank line inside the same using group."
    fix gap with "\\n"
    tags "style"

  warn SEPARATE_USING_GROUPS
    forbid
      first:("using" first_ns:ns_name ";")
      nl:newline
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) && !is_system_ns(second_ns.compact())
    report second
    message "Insert a blank line before non-System using '{second_ns.compact()}'."
    fix before nl "\\n"
    tags "style"

  warn BLANK_LINE_AFTER_USINGS
    forbid
      last_using:using_stmt
      nl:newline
      not followed by ("using" | newline | "}")
    report last_using
    message "Add a blank line after the using block."
    fix after nl "\\n"
    tags "style"
}
`;

export const ORDERING_TESTS_MODULE = `// policies/ordering-tests.rspot — Part 11: Multi-pass ordering & indent tests.
import "ordering.rspot"

test "Moves file-level usings inside namespace matching body indent." on Ordering """
  using OrderFlow.Core;

  namespace OrderFlow.Orders {
      public sealed class Demo {}
  }
""" expect MOVE_USINGS_INSIDE_NAMESPACE at 1 fix """
  namespace OrderFlow.Orders {
      using OrderFlow.Core;

      public sealed class Demo {}
  }
"""

test "Falls back to 4 spaces when namespace has no following line." on Ordering """
  using System.Linq;

  namespace OrderFlow.Orders {
""" expect MOVE_USINGS_INSIDE_NAMESPACE at 1 fix """
  namespace OrderFlow.Orders {
      using System.Linq;
"""

test "Swaps System using above non-System using and separates groups." on Ordering """
  namespace OrderFlow.Orders {
      using OrderFlow.Core;
      using System.Linq;

      public sealed class Demo {}
  }
""" expect GROUP_SYSTEM_USINGS at 2 fix """
  namespace OrderFlow.Orders {
      using System.Linq;

      using OrderFlow.Core;

      public sealed class Demo {}
  }
"""

test "Sorts two System usings alphabetically." on Ordering """
  namespace OrderFlow.Orders {
      using System.Linq;
      using System.Collections.Generic;

      public sealed class Demo {}
  }
""" expect SORT_USINGS at 2 fix """
  namespace OrderFlow.Orders {
      using System.Collections.Generic;
      using System.Linq;

      public sealed class Demo {}
  }
"""

test "Removes extra blank line inside the same using group." on Ordering """
  namespace OrderFlow.Orders {
      using System.Collections.Generic;

      using System.Linq;

      public sealed class Demo {}
  }
""" expect COMPACT_SAME_USING_GROUP at 2 fix """
  namespace OrderFlow.Orders {
      using System.Collections.Generic;
      using System.Linq;

      public sealed class Demo {}
  }
"""

test "Separates System and non-System groups with a blank line." on Ordering """
  namespace OrderFlow.Orders {
      using System.Linq;
      using OrderFlow.Core;

      public sealed class Demo {}
  }
""" expect SEPARATE_USING_GROUPS at 3 fix """
  namespace OrderFlow.Orders {
      using System.Linq;

      using OrderFlow.Core;

      public sealed class Demo {}
  }
"""

test "Adds a blank line after the final using before a declaration." on Ordering """
  namespace OrderFlow.Orders {
      using System.Linq;
      public sealed class Demo {}
  }
""" expect BLANK_LINE_AFTER_USINGS at 2 fix """
  namespace OrderFlow.Orders {
      using System.Linq;

      public sealed class Demo {}
  }
"""

test "Accepts grouped, sorted, indented, and spaced usings." on Ordering """
  namespace OrderFlow.Orders {
      using System.Collections.Generic;
      using System.Linq;

      using OrderFlow.Core;
      using Zeta.Tools;

      public sealed class Demo {}
  }
""" expect none
`;
