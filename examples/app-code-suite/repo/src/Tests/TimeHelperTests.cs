// Unit test file excluded from NO_DATETIME_NOW.
namespace App.Tests;

public static class TimeHelperTests
{
    public static void UsesCurrentTime()
    {
        var expected = DateTime.Now;
    }
}
