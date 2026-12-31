using Fuse.Contracts;
using Fuse.Editing.PowerPoint;

namespace Fuse.Editing.Tests;

/// <summary>How a plan's own names are kept apart from the slide's, on a stand-in for one slide.</summary>
public class PowerPointNamesTests
{
    [Fact]
    public void A_plan_means_its_own_shape_when_the_slide_already_has_one_of_that_name()
    {
        var window = new Window();
        Add(window, x: 10);
        Add(window, x: 50);

        var shapes = window.View.Slide.Shapes.All;
        Assert.Equal([50, 10], shapes.Select(s => s.Left));
        // The first one can still be asked for by its name.
        Assert.Equal(10, Assert.Single(shapes, s => s.Name == "card").Left);
    }

    /// <summary>One plan: a card, sent to the back.</summary>
    private static void Add(Window window, int x)
    {
        var steps = PowerPointActions.All.Check(new EditPlan("s", DesignApp.PowerPoint,
        [
            ActionSetTests.Step("add_shape", ("kind", "rectangle"), ("x", $"{x}"), ("y", "20"), ("width", "30"), ("height", "40"), ("name", "card")),
            ActionSetTests.Step("set_order", ("shape", "Card"), ("to", "back")),
        ]));
        var session = new PowerPointSession(new object(), window, new PictureShelf(), null);
        session.CheckTargets(steps);
        foreach (var step in steps) session.Apply(step);
    }

    // Public with PowerPoint's own names, because the session finds them by name.

    public sealed class Window
    {
        public Window() => Presentation = new(View.Slide);
        public Showing View { get; } = new();
        public Deck Presentation { get; }
    }

    public sealed class Showing
    {
        public Page Slide { get; } = new();
    }

    public sealed class Deck(Page only)
    {
        public string FullName => "deck.pptx";
        public bool Final => false;
        public Pages Slides { get; } = new(only);
    }

    public sealed class Pages(Page only)
    {
        public int Count => 1;
        public Page Item(int _) => only;
    }

    public sealed class Page
    {
        public int SlideID => 256;
        public int SlideIndex => 1;
        public Shelf Shapes { get; } = new();
    }

    public sealed class Shelf
    {
        /// <summary>From back to front.</summary>
        public List<Shape> All { get; } = [];
        public int Count => All.Count;
        public Shape Item(int number) => All[number - 1];

        public Shape AddShape(int kind, float x, float y, float width, float height)
        {
            var id = All.Count + 2;
            var made = new Shape(All) { Id = id, Name = $"Rectangle {id}", Type = kind, Left = x, Top = y, Width = width, Height = height };
            All.Add(made);
            return made;
        }
    }

    public sealed class Shape(List<Shape> all)
    {
        public int Id { get; init; }
        public string Name { get; set; } = "";
        public int Type { get; init; }
        public float Left { get; set; }
        public float Top { get; set; }
        public float Width { get; set; }
        public float Height { get; set; }
        public int HasTable => 0;
        public int HasTextFrame => 0;

        public void ZOrder(int isBack)
        {
            all.Remove(this);
            all.Insert(isBack == 1 ? 0 : all.Count, this);
        }
    }
}
