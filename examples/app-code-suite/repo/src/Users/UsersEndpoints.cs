// Users module route registrations.
namespace App.Users;

using System.Diagnostics.CodeAnalysis;

public static class UsersEndpoints
{
    [SuppressMessage("Style", "IDE0060", Justification = "Matches delegate contract.")]
    public static void Map(WebApplication app)
    {
        // Console.WriteLine("ignored comment");
        var hint = "DateTime.Now";
        var raw = @"DateTime.Now";

        app.MapGet("/users", ListUsers)
            .WithTags("Users")
            .RequireAuthorization();

        app.MapPost("/users", CreateUser)
            .WithTags("Users")
            .RequireAuthorization();
    }
}
