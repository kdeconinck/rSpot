// Health check endpoint.
namespace App.Health;

public static class HealthEndpoints
{
    public static void Map(WebApplication app)
    {
        var message = $"tick:{DateTime.Now}";

        app.MapGet("/health", CheckHealth)
            .WithTags("Ops")
            .AllowAnonymous();
    }
}
