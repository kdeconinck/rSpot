// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Showcase example detecting cross-file duplicate routes across C# controllers and minimal APIs. */

/** Returns a workspace detecting duplicate routes across C# Web API controllers and minimal API endpoints. */
export function csharpDuplicateRoutesExampleWorkspace() {
  const definition = `// Showcase: Cross-file duplicate ASP.NET Core route detection
// Detects duplicate (verb, path) routes across attribute-routed controllers
// AND minimal API endpoints (MapGet/MapPost/MapPut/MapDelete/MapPatch),
// including [controller] tokens, bare [HttpGet]/[HttpPost] actions, different
// [Route] splits, leading/trailing slashes, and absolute /... route overrides.
// Note: Cross-fact fields run in Findings/Tests; single-file Facts shows local fields.

define clean_seg(p) =
  p.unquote().trim().lower()

source Api from "**/*.cs" {
  preset csharp

  pattern http_attr =
    "HttpGet" | "HttpPost" | "HttpPut" | "HttpDelete" | "HttpPatch"
  pattern map_verb =
    "MapGet" | "MapPost" | "MapPut" | "MapDelete" | "MapPatch"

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

derive Api.Route from Api.TemplateRoute
  union Api.BareRoute
  union Api.MinimalRoute

error DUPLICATE_ROUTE
  group Api.Route by (verb, path)
  where count() > 1
  message "Duplicate route '{verb} {path}' ({count} handlers)."
  why "Each HTTP verb and route template must map to a single handler."

test "allows same route path with different HTTP verbs" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/[controller]")]
    public class OrdersController : ControllerBase
    {
        [HttpGet("{id}")]
        public IActionResult GetById(int id) => Ok();

        [HttpPut("{id}")]
        public IActionResult Replace(int id) => Ok();

        [HttpPatch("{id}")]
        public IActionResult Update(int id) => Ok();

        [HttpDelete("{id}")]
        public IActionResult Cancel(int id) => NoContent();
    }
  """;
  expect none
}

test "flags duplicate route across files with different [Route] splits" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/[controller]")]
    public class OrdersController : ControllerBase
    {
        [HttpGet("{id}")]
        public IActionResult GetById(int id) => Ok();
    }
  """;
  file "Controllers/LegacyOrdersController.cs" = """
    [ApiController]
    [Route("api/v1/")]
    public class LegacyOrdersController : ControllerBase
    {
        [HttpGet("orders/{id}")]
        public IActionResult FetchOrder(int id) => Ok();
    }
  """;
  expect DUPLICATE_ROUTE at 5
}

test "flags bare [HttpPost] colliding with explicit sub-route" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/[controller]")]
    public class OrdersController : ControllerBase
    {
        [HttpPost]
        public IActionResult Create() => Created();
    }
  """;
  file "Controllers/LegacyOrdersController.cs" = """
    [ApiController]
    [Route("api/v1/")]
    public class LegacyOrdersController : ControllerBase
    {
        [HttpPost("orders")]
        public IActionResult CreateLegacy() => Created();
    }
  """;
  expect DUPLICATE_ROUTE at 5
}

test "flags controller route colliding with minimal API MapPut" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/[controller]")]
    public class OrdersController : ControllerBase
    {
        [HttpPut("{id}")]
        public IActionResult Replace(int id) => Ok();
    }
  """;
  file "Program.cs" = """
    app.MapPut("/api/v1/orders/{id}", (int id) => Results.Ok());
  """;
  expect DUPLICATE_ROUTE at 5
}

test "flags duplicate minimal API routes with slash differences" {
  file "Program.cs" = """
    app.MapPost("api/v1/orders/", () => Results.Created());
    app.MapPost("/api/v1/orders", () => Results.Created());
  """;
  expect DUPLICATE_ROUTE at 1
}

test "flags leading slash difference on controller [Route]" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("/api/v1/orders")]
    public class OrdersController : ControllerBase
    {
        [HttpGet]
        public IActionResult List() => Ok();
    }
  """;
  file "Controllers/LegacyOrdersController.cs" = """
    [ApiController]
    [Route("api/v1/orders")]
    public class LegacyOrdersController : ControllerBase
    {
        [HttpGet]
        public IActionResult ListAll() => Ok();
    }
  """;
  expect DUPLICATE_ROUTE at 5
}

test "flags absolute route override colliding across controllers" {
  file "Controllers/HealthController.cs" = """
    [ApiController]
    [Route("api/v1/[controller]")]
    public class HealthController : ControllerBase
    {
        [HttpGet("/health")]
        public IActionResult Check() => Ok();
    }
  """;
  file "Controllers/OpsController.cs" = """
    [ApiController]
    [Route("ops")]
    public class OpsController : ControllerBase
    {
        [HttpGet("/health")]
        public IActionResult Ping() => Ok();
    }
  """;
  expect DUPLICATE_ROUTE at 5
}

test "ignores commented-out route attributes and minimal API calls" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/orders")]
    public class OrdersController : ControllerBase
    {
        [HttpGet]
        public IActionResult List() => Ok();

        // [HttpGet]
        public IActionResult OldList() => Ok();
    }
  """;
  file "Program.cs" = """
    // app.MapGet("/api/v1/orders", () => Results.Ok());
  """;
  expect none
}

test "normalizes trailing slashes on controller and action routes" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/orders/")]
    public class OrdersController : ControllerBase
    {
        [HttpPatch("items/")]
        public IActionResult PatchItem() => Ok();
    }
  """;
  file "Controllers/LegacyOrdersController.cs" = """
    [ApiController]
    [Route("api/v1")]
    public class LegacyOrdersController : ControllerBase
    {
        [HttpPatch("orders/items")]
        public IActionResult LegacyPatchItem() => Ok();
    }
  """;
  expect DUPLICATE_ROUTE at 5
}

test "normalizes trailing slash on bare [HttpGet]" {
  file "Controllers/OrdersController.cs" = """
    [ApiController]
    [Route("api/v1/orders/")]
    public class OrdersController : ControllerBase
    {
        [HttpGet]
        public IActionResult List() => Ok();
    }
  """;
  file "Controllers/LegacyOrdersController.cs" = """
    [ApiController]
    [Route("api/v1/orders")]
    public class LegacyOrdersController : ControllerBase
    {
        [HttpGet]
        public IActionResult ListAll() => Ok();
    }
  """;
  expect DUPLICATE_ROUTE at 5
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

    [HttpGet("{id}")]
    public IActionResult GetById(int id) => Ok();

    [HttpPost]
    public IActionResult Create() => Created();

    [HttpPut("{id}")]
    public IActionResult Replace(int id) => Ok();

    [HttpPatch("{id}")]
    public IActionResult Update(int id) => Ok();

    [HttpDelete("{id}")]
    public IActionResult Cancel(int id) => NoContent();

    // [HttpGet("archived")] - ignored comment
}
`,
      },
      {
        path: "Controllers/LegacyOrdersController.cs",
        text: `namespace Shop.Api.Controllers;

[ApiController]
[Route("api/v1/")]
public class LegacyOrdersController : ControllerBase
{
    // Collides with OrdersController.GetById (GET /api/v1/orders/{id}).
    [HttpGet("orders/{id}")]
    public IActionResult FetchLegacyOrder(int id) => Ok();

    // Collides with OrdersController.List (bare [HttpGet] on api/v1/[controller]).
    [HttpGet("orders")]
    public IActionResult ListLegacyOrders() => Ok();

    // Collides with OrdersController.Create (bare [HttpPost] on api/v1/[controller]).
    [HttpPost("orders")]
    public IActionResult CreateLegacyOrder() => Created();

    // Collides with OrdersController.Update (PATCH /api/v1/orders/{id}).
    [HttpPatch("orders/{id}")]
    public IActionResult PatchLegacyOrder(int id) => Ok();

    [HttpGet("/health")]
    public IActionResult CheckHealth() => Ok();
}
`,
      },
      {
        path: "Controllers/HealthController.cs",
        text: `namespace Shop.Api.Controllers;

[ApiController]
[Route("/ops")]
public class HealthController : ControllerBase
{
    // Collides with LegacyOrdersController.CheckHealth (absolute /health override).
    [HttpGet("/health")]
    public IActionResult Ping() => Ok();

    [HttpDelete("/cache")]
    public IActionResult FlushCache() => NoContent();
}
`,
      },
      {
        path: "Program.cs",
        text: `var builder = WebApplication.CreateBuilder(args);
var app = builder.Build();

// Collides with HealthController.Ping and LegacyOrdersController.CheckHealth.
app.MapGet("/health", () => Results.Ok("ok"));

// Collides with OrdersController.Create and LegacyOrdersController.CreateLegacyOrder.
app.MapPost("api/v1/orders/", () => Results.Created());

// Collides with OrdersController.Replace (PUT /api/v1/orders/{id}).
app.MapPut("/api/v1/orders/{id}", (int id) => Results.Ok());

// Unique minimal API routes.
app.MapPatch("/api/v1/users/{id}", (int id) => Results.Ok());
app.MapDelete("/api/v1/sessions/{id}", (int id) => Results.NoContent());

// app.MapGet("/debug", () => Results.Ok()); - ignored comment

app.Run();
`,
      },
    ],
  };
}
