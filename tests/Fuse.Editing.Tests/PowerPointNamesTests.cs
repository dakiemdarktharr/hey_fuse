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

    [Theory]
    [InlineData("Original", "Changed")]
    [InlineData("#2", "Changed")]
    [InlineData("#3", "Original")]
    public void Changing_text_does_not_lose_or_redirect_a_later_target(string target, string words)
    {
        var window = new Window();
        var shapes = window.View.Slide.Shapes;
        var title = shapes.AddShape(17, 40, 0, 100, 30);
        title.TextFrame.Text = "Original";
        var body = shapes.AddShape(17, 10, 50, 100, 30);
        body.TextFrame.Text = "Body";
        var steps = PowerPointActions.All.Check(new EditPlan("s", DesignApp.PowerPoint,
        [
            ActionSetTests.Step("set_text", ("shape", target), ("text", words)),
            ActionSetTests.Step("place", ("shape", "original"), ("x", "80")),
        ]));
        var session = new PowerPointSession(new object(), window, new PictureShelf(), null);
        session.CheckTargets(steps);
        foreach (var step in steps) session.Apply(step);
        Assert.Equal(80, title.Left);
        Assert.Equal(10, body.Left);
        Assert.Equal(words, (target == "#3" ? body : title).TextFrame.Text);
    }

    private static void Preflight(params EditStep[] plan)
    {
        var window = new Window();
        var shapes = window.View.Slide.Shapes;
        shapes.AddShape(17, 0, 0, 10, 10).Name = "Title";
        shapes.AddShape(19, 0, 0, 10, 10);
        shapes.AddShape(6, 0, 0, 10, 10).GroupItems.All.Add(new Shape([]) { Id = 5, Name = "Child" });
        var session = new PowerPointSession(new object(), window, new PictureShelf(), null);
        session.CheckTargets(PowerPointActions.All.Check(new EditPlan("s", DesignApp.PowerPoint, plan)));
    }

    [Theory]
    [InlineData("row")]
    [InlineData("column")]
    [InlineData("both")]
    public void A_cell_address_cannot_replace_a_whole_title(string coordinates)
    {
        EditStep Cell(string shape) => coordinates == "both"
            ? ActionSetTests.Step("set_text", ("shape", shape), ("text", "Oops"), ("row", "2"), ("column", "2"))
            : ActionSetTests.Step("set_text", ("shape", shape), ("text", "Oops"), (coordinates, "2"));
        var title = ActionSetTests.Step("set_text", ("shape", "#2"), ("text", "Changed"));
        var add = ActionSetTests.Step("add_text", ("name", "card"), ("text", "Hi"), ("x", "1"), ("y", "1"), ("width", "20"));
        Assert.Throws<EditException>(() => Preflight(title, Cell("#2")));
        Assert.Throws<EditException>(() => Preflight(add, Cell("card")));
    }

    [Fact]
    public void Applying_a_cell_edit_checks_the_actual_shape_too()
    {
        var window = new Window();
        var title = window.View.Slide.Shapes.AddShape(17, 0, 0, 10, 10);
        title.TextFrame.Text = "Original";
        var session = new PowerPointSession(new object(), window, new PictureShelf(), null);
        var cell = ActionSetTests.Step("set_text", ("shape", "#2"), ("text", "Oops"), ("row", "2"), ("column", "2"));
        var step = Assert.Single(PowerPointActions.All.Check(new EditPlan("s", DesignApp.PowerPoint, [cell])));
        Assert.Throws<EditException>(() => session.Apply(step));
        Assert.Equal("Original", title.TextFrame.Text);
    }

    [Theory]
    [InlineData("3", "1")]
    [InlineData("1", "3")]
    public void A_bad_cell_is_caught_before_the_title_changes(string row, string column)
    {
        var title = ActionSetTests.Step("set_text", ("shape", "#2"), ("text", "Changed"));
        var cell = ActionSetTests.Step("set_text", ("shape", "#3"), ("text", "Oops"), ("row", row), ("column", column));
        Assert.Throws<EditException>(() => Preflight(title, cell));
        Preflight(title, ActionSetTests.Step("set_text", ("shape", "#3"), ("text", "OK"), ("row", "2"), ("column", "2")));
    }

    [Theory]
    [InlineData("#2")]
    [InlineData("title")]
    public void A_deleted_shape_cannot_be_targeted_again(string target)
    {
        Assert.Throws<EditException>(() => Preflight(ActionSetTests.Step("delete", ("shape", "#2")),
            ActionSetTests.Step("delete", ("shape", target))));
    }

    [Fact]
    public void A_deleted_group_takes_its_members_with_it()
    {
        Assert.Throws<EditException>(() => Preflight(ActionSetTests.Step("delete", ("shape", "#4")),
            ActionSetTests.Step("place", ("shape", "Child"), ("x", "80"))));
    }

    [Fact]
    public void Deleting_a_new_shape_retires_its_name_until_reused()
    {
        var add = ActionSetTests.Step("add_text", ("text", "Hi"), ("name", "card"), ("x", "1"), ("y", "1"), ("width", "20"));
        var remove = ActionSetTests.Step("delete", ("shape", "CARD"));
        Assert.Throws<EditException>(() => Preflight(add, remove, remove));
        Preflight(add, remove, add, remove);
    }

    public sealed class Grid
    {
        public string Text { get; set; } = "";
        public Grid Rows => this;
        public Grid Columns => this;
        public int Count => 2;
        public Grid Cell(int row, int column) => this;
        public Grid Shape => this;
        public Grid TextFrame => this;
        public Grid TextRange => this;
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
        public int LockAspectRatio => 0;
        public int HasTable => Type == 19 ? -1 : 0;
        public int HasTextFrame => Type == 17 ? -1 : 0;
        public Shelf GroupItems { get; } = new();
        public Grid Table { get; } = new();
        public Grid TextFrame => Table;

        public void ZOrder(int isBack)
        {
            all.Remove(this);
            all.Insert(isBack == 1 ? 0 : all.Count, this);
        }
    }
}
