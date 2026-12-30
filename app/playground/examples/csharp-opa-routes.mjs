// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Showcase example detecting cross-language drift between C# Web API routes and OPA Rego policies. */

/** Returns a workspace detecting missing and stale OPA Rego policies for C# Web API routes. */
export function csharpOpaRoutesExampleWorkspace() {
  const definition = `// Showcase: Cross-language drift between C# Web API routes and OPA Rego
// Checks both ways:
// - MISSING_OPA_POLICY: C# route (controller or minimal API) with no Rego allow rule.
// - STALE_OPA_POLICY: Rego allow rule with no matching C# route.
// Note: Cross-fact fields run in Findings/Tests; single-file Facts shows local fields.

define clean_seg(p) =
  p.unquote().trim().lower()

source Api from "**/*.cs" {
  preset csharp

  pattern http_attr = "HttpGet" | "HttpPost" | "HttpPut" | "HttpDelete"
  pattern map_verb = "MapGet" | "MapPatch"

  fact Controller
    match "[" "Route" "(" base:str ")" "]"
          "public" "class" name:ident ":" ident body:braces {
      ctrl = name.replace("Controller", "").lower()
      base_path = clean_seg(base).replace("[controller]", ctrl)
    }

  fact TemplateRoute
    match "[" attr_name:http_attr "(" tpl:str ")" "]" {
      verb = attr_name.replace("Http", "").lower()
      ctrl_base = lookup(within Api.Controller, base_path)
      joined = clean_seg(tpl).resolvePath(ctrl_base)
      path = format("/{joined}").replace("//", "/")
    }

  fact BareRoute
    match "[" attr_name:http_attr "]" {
      tpl = ""
      verb = attr_name.replace("Http", "").lower()
      ctrl_base = lookup(within Api.Controller, base_path)
      joined = ctrl_base.resolvePath("")
      path = format("/{joined}").replace("//", "/")
    }

  fact MinimalRoute
    match attr_name:map_verb "(" tpl:str "," {
      verb = attr_name.replace("Map", "").lower()
      ctrl_base = ""
      joined = clean_seg(tpl).resolvePath("")
      path = format("/{joined}").replace("//", "/")
    }
}

source Opa from "**/*.rego" {
  ignore comments "#"

  fact Policy
    match "allow" "if" "{"
          "input" "." "method" "==" raw_verb:str
          "input" "." "path" "==" raw_path:str {
      verb = clean_seg(raw_verb)
      joined = clean_seg(raw_path).resolvePath("")
      path = format("/{joined}").replace("//", "/")
    }
}

derive Api.Route from Api.TemplateRoute
  union Api.BareRoute
  union Api.MinimalRoute

error MISSING_OPA_POLICY
  require Api.Route matching Opa.Policy on (verb, path)
  unless path == "/health"
  message "Route '{verb} {path}' has no matching OPA allow rule."
  why "Every non-health endpoint must be authorized in Rego."

warn STALE_OPA_POLICY
  require Opa.Policy matching Api.Route on (verb, path)
  message "OPA allow rule for '{verb} {path}' has no matching C# route."
  why "Remove authorization policies for endpoints that no longer exist."

test "accepts controller route matched by Rego policy" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/[controller]")]
    public class OrdersController : ControllerBase
    {
        [HttpDelete("{id}")]
        public IActionResult Cancel(int id) => NoContent();
    }
  """;
  file "policies/authz.rego" = """
    package authz

    allow if {
        input.method == "DELETE"
        input.path == "/api/v1/orders/{id}"
        "admin" in input.roles
    }
  """;
  expect none
}

test "exempts health check endpoint from OPA policy" {
  file "Program.cs" = """
    app.MapGet("/health", () => Results.Ok("ok"));
  """;
  expect none
}

test "flags C# controller route missing OPA policy" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/[controller]")]
    public class OrdersController : ControllerBase
    {
        [HttpPost("refunds")]
        public IActionResult Refund() => Ok();
    }
  """;
  expect MISSING_OPA_POLICY at 5
}

test "flags minimal API route missing OPA policy" {
  file "Program.cs" = """
    app.MapPatch("/api/v1/orders/{id}", (int id) => Results.Ok());
  """;
  expect MISSING_OPA_POLICY at 1
}

test "flags stale OPA rule with no matching C# route" {
  file "policies/authz.rego" = """
    package authz

    allow if {
        input.method == "PUT"
        input.path == "/api/v1/legacy-orders/{id}"
    }
  """;
  expect STALE_OPA_POLICY at 3
}

test "ignores commented-out OPA rule" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/[controller]")]
    public class OrdersController : ControllerBase
    {
        [HttpPost("refunds")]
        public IActionResult Refund() => Ok();
    }
  """;
  file "policies/authz.rego" = """
    package authz

    # allow if {
    #     input.method == "POST"
    #     input.path == "/api/v1/orders/refunds"
    # }
  """;
  expect MISSING_OPA_POLICY at 5
}`;

  return {
    definition,
    files: [
      {
        path: "Controllers/OrdersController.cs",
        text: `namespace Shop.Api.Controllers;

[ApiController]
[Route("api/v1/[controller]")]
public class OrdersController : ControllerBase
{
    [HttpGet]
    public IActionResult List() => Ok();

    [HttpPost]
    public IActionResult Create() => Created();

    [HttpPut("{id}")]
    public IActionResult Replace(int id) => Ok();

    [HttpDelete("{id}")]
    public IActionResult Cancel(int id) => NoContent();

    // Missing matching OPA allow rule in policies/authz.rego.
    [HttpPost("refunds")]
    public IActionResult Refund() => Ok();

    // [HttpGet("archived")] - ignored comment
}
`,
      },
      {
        path: "Program.cs",
        text: `var builder = WebApplication.CreateBuilder(args);
var app = builder.Build();

// Exempted via 'unless path == "/health"'.
app.MapGet("/health", () => Results.Ok("ok"));

// Missing matching OPA allow rule in policies/authz.rego.
app.MapPatch("/api/v1/orders/{id}", (int id) => Results.Ok());

app.Run();
`,
      },
      {
        path: "policies/authz.rego",
        text: `package authz

default allow := false

allow if {
    input.method == "GET"
    input.path == "/api/v1/orders"
}

allow if {
    input.method == "POST"
    input.path == "/api/v1/orders"
}

allow if {
    input.method == "PUT"
    input.path == "/api/v1/orders/{id}"
}

allow if {
    input.method == "DELETE"
    input.path == "/api/v1/orders/{id}"
    "admin" in input.roles
}

# Stale policy: endpoint was removed from C#.
allow if {
    input.method == "PUT"
    input.path == "/api/v1/legacy-orders/{id}"
}

# Commented-out rule is ignored.
# allow if {
#     input.method == "POST"
#     input.path == "/api/v1/orders/refunds"
# }
`,
      },
    ],
  };
}
