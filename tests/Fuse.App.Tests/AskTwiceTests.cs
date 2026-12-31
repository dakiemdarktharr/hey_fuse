namespace Fuse.App.Tests;

public class AskTwiceTests
{
    [Fact]
    public void The_first_time_only_asks_and_only_a_second_time_soon_after_does_it()
    {
        var now = 5_000_000L;
        var reset = new AskTwice(() => now);
        Assert.False(reset.IsAgain());
        now += 30_000;
        Assert.True(reset.IsAgain());
        // Done once, it asks again.
        Assert.False(reset.IsAgain());
        now += 30_001;
        Assert.False(reset.IsAgain());
        Assert.True(reset.IsAgain());
    }
}
