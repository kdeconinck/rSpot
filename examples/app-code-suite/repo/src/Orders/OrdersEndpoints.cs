// Orders module route registrations.
namespace App.Orders;

public static class OrdersEndpoints
{
    public static void Map(WebApplication app)
    {
        Console.WriteLine("Mapping orders");

        app.MapGet("/orders", ListOrders)
            .WithTags("Orders");

        app.MapPost("/orders", CreateOrder)
            .RequireAuthorization();
    }
}
