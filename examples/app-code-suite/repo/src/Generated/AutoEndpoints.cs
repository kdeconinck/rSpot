// Generated code excluded at the source level.
namespace App.Generated;

public static class AutoEndpoints
{
    public static void Map(WebApplication app)
    {
        Console.WriteLine("generated");
        app.MapGet("/users", AutoList);
    }
}
