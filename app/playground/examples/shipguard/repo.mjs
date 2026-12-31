// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Shared OrderFlow polyglot repository used by ShipGuard Start and Parts 1-8. */

/** Returns fresh copies of the OrderFlow sample files so workspaces never share mutable state. */
export function orderFlowFiles() {
  return [
    {
      path: "LICENSE",
      text: "Copyright (c) 2026 Acme Cloud.\n",
    },
    {
      path: "services/orders/README.md",
      text: "# Orders Service\n\nHandles order creation and fulfillment.\n",
    },
    {
      path: "services/orders/OrdersController.cs",
      text: [
        "/// TODO: document pagination contract",
        "public sealed class OrdersController {",
        "  public void Run() {",
        "    // DateTime.Now inside a comment is ignored.",
        "    var ts = DateTime.Now;",
        "    // spot:ignore NO_LOCAL_NOW -- legacy snapshot, ticket #482",
        "    var legacy = DateTime.Now;",
        '    var msg = $"Updated at {DateTime.Now}";',
        "    safe http.Get();",
        "    http.Get();",
        "    work();;",
        "    var ok = 1;",
        "    return;",
        "  }",
        "",
        "  public void Save(object payload, Dictionary<string, int> meta) {}",
        "  async Task Load() { return; }",
        "  catch {}",
        "  void Stub() {",
        "      throw new NotImplementedException();",
        "  }",
        '  handler PayHandler service Billing',
        '  perm "orders:write" ""',
        '  app.MapGet("/orders", GetOrders);',
        '}',
        '[SuppressMessage("Design", "CA1001", Justification = "   ")]',
        "public sealed class OrdersCleanup {}",
        "",
      ].join("\n"),
    },
    {
      path: "services/orders/OrderModule.cs",
      text: [
        "using Zeta.Tools;",
        "using OrderFlow.Core;",
        "using System.Linq;",
        "using System.Collections.Generic;",
        "",
        "namespace OrderFlow.Orders {",
        "    public sealed class OrderModule {}",
        "}",
        "",
      ].join("\n"),
    },
    {
      path: "services/orders/Generated/Client.cs",
      text: "// TODO: generated client excluded by file set\npublic sealed class Client {}\n",
    },
    {
      path: "services/orders/appsettings.json",
      text: [
        "{",
        '  "feature_flags": {',
        '    "allowPlainText": true',
        "  },",
        '  "examples": {',
        '    "allowPlainText": false',
        "  }",
        "}",
        "",
      ].join("\n"),
    },
    {
      path: "services/orders/appsettings.Development.json",
      text: '{ "env": "development" }\n',
    },
    {
      path: "services/billing/appsettings.json",
      text: '{ "service": "billing" }\n',
    },
    {
      path: "services/orders/routes.flow",
      text: [
        "# OrderFlow routing and deployment policy",
        'debug = "prod"',
        'region = "ap-south-1"',
        "timeout = 000",
        "retries = 6",
        'route GET "/orders" GetOrders',
        'route OPTIONS "/health" HealthCheck',
        'route "/pay" PayHandler',
        "backend orders weight = 60",
        "backend orders weight = 25",
        "dep A -> B",
        "dep B -> C",
        "dep C -> A",
        'rule Check { tag = "" }',
        "",
      ].join("\n"),
    },
    {
      path: "services/orders/prod.env",
      text: [
        'proto = "http"',
        'endpoint = "${proto}://orders.internal"',
        "",
      ].join("\n"),
    },
    {
      path: "services/orders/teams.owners",
      text: "service Billing tier legacy\n",
    },
    {
      path: "rego/authz/a.rego",
      text: [
        "package authz",
        "rule allow_read { }",
        "allow check { shared.is_admin }",
        'perm "orders:read" ""',
        "",
      ].join("\n"),
    },
    {
      path: "rego/authz/b.rego",
      text: [
        "package authz",
        "rule allow_read { }",
        "",
      ].join("\n"),
    },
    {
      path: "infra/permissions.tf",
      text: 'perm "orders:write" ""\n',
    },
    {
      path: "ops/deploy.py",
      text: [
        "# Deployment helper script",
        "api_key = 0xdeadbeef12",
        "mask = 0x0f",
        "",
      ].join("\n"),
    },
  ];
}
