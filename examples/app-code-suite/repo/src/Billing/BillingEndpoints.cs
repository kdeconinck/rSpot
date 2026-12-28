// Billing module route registrations.
namespace App.Billing;

using System.Diagnostics.CodeAnalysis;

public static class BillingEndpoints
{
    [SuppressMessage("Performance", "CA1822")]
    [SuppressMessage("Design", "CA1031", Justification = "   ")]
    public static void Map(WebApplication app)
    {
        var stamp = DateTime.Now;

        app.MapGet("/users", BillingHandlers.ListUsers)
            .WithTags("Billing")
            .RequireAuthorization();
    }
}
