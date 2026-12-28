namespace Example.App;

public class Reporter
{
    [SuppressMessage("Style", "S100")]
    [SuppressMessage("Style", "S200", Justification = "   ")]
    [SuppressMessage("Style", "S300", Justification = "Matches external contract.")]
    public void Run()
    {
        var TmpBanner = "starting";
        Console.WriteLine(TmpBanner);
        Debug.WriteLine("done");
    }
}
