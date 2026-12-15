using System.Windows;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Board;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Demo;

/// <summary>Every state with made-up data: no AI, no network, nothing saved.</summary>
internal sealed class Scenes : IDisposable
{
    private readonly IStage _stage;
    private readonly Action<string> _log;
    private readonly FuseOverlay _overlay;
    private CancellationTokenSource _running = new();

    /// <param name="log">Told what the user did, so an event that never arrives is noticed.</param>
    public Scenes(IStage stage, Action<string> log)
    {
        (_stage, _log) = (stage, log);
        Settings = new(new());
        _overlay = new(Settings, new Painter(log), stage);
        _overlay.SetMood(MascotMood.Idle);
        _overlay.IdeaChosen += i => log($"Chọn bố cục: {i.Title}");
        _overlay.MenuChosen += c => log($"Menu: {c}");
        _overlay.FixRequested += f => log($"Yêu cầu sửa {f.Count} lỗi");
        _overlay.NextStepRequested += () => log("Bước tiếp theo");
        _overlay.CancelRequested += () => log("Hủy");
        _overlay.UndoRequested += () => log("Hoàn tác");
        _overlay.NewConversationRequested += () => log("Cuộc trò chuyện mới");

        Groups =
        [
            ("Trên màn hình",
            [
                .. Enum.GetValues<MascotMood>().Where(m => m != MascotMood.Hidden).Select(m => ("Tia: " + m, Now(() => _overlay.SetMood(m)))),
                ("Viền sáng và vòng khoanh", CircleAsync),
                ("Chỉ vào bốn góc", PointAsync),
                ("Sáu kiểu đánh dấu", Now(Mark)),
            ]),
            ("Panel",
            [
                ("Hỏi bằng chữ, thả file", AskAsync),
                ("Câu trả lời tới từng đoạn", ReplyAsync),
                ("Review: tới từng phần", () => ReviewAsync(true)),
                ("Review: không có lỗi", () => ReviewAsync(false)),
                ("Review: có lỗi rồi bị ngắt", () => ReviewAsync(true, isCutOff: true)),
                ("Duyệt kế hoạch rồi chạy", PlanAsync),
                ("Hỏi trước khi tìm", async () => _log($"Tìm: {await _overlay.ConfirmSearchAsync("poster hội sách tối giản 2026", _running.Token)}")),
                ("Ảnh vừa tạo", async () => _log($"Ảnh: {await _overlay.ShowImageAsync(new(Samples.Picture(1536, 1024), .04m), _running.Token)}")),
                ("Đang làm, có nút hủy", Now(() => _overlay.ShowProgress("Đang tạo ảnh"))),
                ("Báo lỗi", Now(() => _overlay.ShowError("Claude chưa đăng nhập. Mở Terminal, chạy `claude` để đăng nhập, rồi hỏi lại."))),
            ]),
            ("Bảng tham khảo", [("Mở bảng", BoardAsync)]),
        ];
    }

    public Samples.Settings Settings { get; }
    public IReadOnlyList<(string Title, IReadOnlyList<(string Name, Func<Task> Run)> Scenes)> Groups { get; }

    private MonitorArea Monitor => Placement.MonitorAt(_stage.Monitors, _stage.Cursor ?? _stage.Monitors[0].Work.Center);

    private static Func<Task> Now(Action show) => () =>
    {
        show();
        return Task.CompletedTask;
    };

    /// <summary>Ends whatever the last scene left running or open.</summary>
    public void Clear()
    {
        _running.Cancel();
        _running = new();
        _overlay.SetCursorGlow(false);
        _overlay.ClearTrail();
        _overlay.ClearMarks();
        _overlay.ShowProgress(null);
        _overlay.SetMood(MascotMood.Idle);
        // Closing the front panel brings back the one behind it.
        for (var i = 0; i < 5 && _overlay.Host.Current is { } open; i++) open.Closed?.Invoke();
    }

    /// <summary>False when a panel is still open after <see cref="Clear"/>.</summary>
    public bool IsClear => _overlay.Host.Current is null;

    private Screenshot Region()
    {
        var work = Monitor.Work;
        return Samples.Region with { ScreenBounds = new(work.X + 80, work.Y + 80, 400, 300) };
    }

    private async Task CircleAsync()
    {
        var ct = _running.Token;
        var work = Monitor.Work;
        _overlay.SetMood(MascotMood.Listening);
        _overlay.SetCursorGlow(true);
        int x = work.X + work.Width / 2, y = work.Y + work.Height / 2, rx = work.Width / 6, ry = work.Height / 5;
        for (var i = 0; i < 130 && !ct.IsCancellationRequested; i++)
        {
            var a = i * Math.PI * 2 / 138 - 1;
            _overlay.AddTrailPoint(new(x + (int)((rx + 8 * Math.Cos(3 * a)) * Math.Cos(a)), y + (int)(ry * Math.Sin(a))));
            await Task.Delay(8, CancellationToken.None);
        }
    }

    private async Task PointAsync()
    {
        var work = Monitor.Work;
        int w = Placement.Px(140, Monitor), h = Placement.Px(40, Monitor);
        try
        {
            foreach (var target in new PixelRect[] { new(work.X + 20, work.Y + 20, w, h), new(work.X + work.Width - w - 20, work.Y + 20, w, h), new(work.X + work.Width - w - 20, work.Y + work.Height - h - 20, w, h), new(work.X + 20, work.Y + work.Height - h - 20, w, h) })
            {
                await _overlay.PointAtAsync(target, "Bấm vào đây", _running.Token);
                await Task.Delay(1500, _running.Token);
            }
        }
        catch (OperationCanceledException)
        {
            // Another scene was chosen.
        }
    }

    private void Mark()
    {
        var bounds = Monitor.Bounds;
        int w = bounds.Width / 8, h = bounds.Height / 12;
        _overlay.ShowMarks(new([], bounds.Width, bounds.Height, bounds), [.. Enum.GetValues<MarkKind>().Select((kind, i) =>
            new ScreenMark(kind, new(bounds.Width / 4 + i % 3 * bounds.Width / 5, bounds.Height / 4 + i / 3 * bounds.Height / 4, w, h), kind == MarkKind.Note ? "Giữ khoảng cách này bằng mép trái của tiêu đề" : kind.ToString(), null))]);
    }

    private async Task AskAsync()
    {
        var typed = await _overlay.AskForTextAsync(_stage.Cursor ?? _stage.Monitors[0].Work.Center, _running.Token);
        _log(typed is null ? "Đóng ô hỏi" : $"Hỏi: \"{typed.Text}\", {typed.Files.Count} file");
    }

    private async Task ReplyAsync()
    {
        var ct = _running.Token;
        _overlay.SetMood(MascotMood.Thinking);
        _overlay.BeginReply();
        await Task.Delay(1200, CancellationToken.None);
        if (ct.IsCancellationRequested) return;
        _overlay.SetMood(MascotMood.Talking);
        foreach (var word in (Samples.Reply + "\n\n" + Samples.Reply).Split(' '))
        {
            if (ct.IsCancellationRequested) return;
            _overlay.AppendReply(word + " ");
            await Task.Delay(50, CancellationToken.None);
        }
        _overlay.SetMood(MascotMood.Idle);
    }

    private async Task ReviewAsync(bool hasFlaws, bool isCutOff = false)
    {
        var ct = _running.Token;
        var region = Region();
        _overlay.SetMood(MascotMood.Thinking);
        _overlay.BeginReply();
        foreach (var part in isCutOff ? Samples.Parts.Take(1) : Samples.Parts)
        {
            await Task.Delay(2500, CancellationToken.None);
            if (ct.IsCancellationRequested) return;
            _overlay.ShowReview(hasFlaws ? part : part with { Flaws = [] }, region);
            _log($"Đã tới: {(hasFlaws ? part.Flaws.Count : 0)} lỗi, {part.Palettes.Count} bảng màu, {part.Ideas.Count} bố cục");
        }
        if (isCutOff)
        {
            await Task.Delay(2500, CancellationToken.None);
            if (ct.IsCancellationRequested) return;
            _overlay.ShowError("Claude ngắt giữa chừng nên phần còn lại không tới. Hãy hỏi lại.");
        }
        _overlay.SetMood(isCutOff ? MascotMood.Confused : MascotMood.Idle);
    }

    private async Task PlanAsync()
    {
        var ct = _running.Token;
        var plan = Samples.Plan with { Steps = [.. Samples.Plan.Steps, new("Bỏ khung thừa", "delete", new Dictionary<string, string> { ["shape"] = "#12" })] };
        var agreed = await _overlay.ConfirmPlanAsync(plan, ct);
        _log(agreed ? "Đồng ý kế hoạch" : "Không đồng ý kế hoạch");
        if (!agreed) return;
        for (var done = 0; done <= plan.Steps.Count && !ct.IsCancellationRequested; done++)
        {
            _overlay.ShowPlanProgress(plan, done);
            await Task.Delay(900, CancellationToken.None);
        }
    }

    private async Task BoardAsync()
    {
        var (context, region) = Gallery.Reference(Monitor);
        var result = await _overlay.OpenBoardAsync(context, region, _running.Token);
        _log(result is null ? "Đóng bảng" : "Dùng bản này:" + string.Concat(result.Changes.Select(c => "\n  " + c)));
    }

    public void Dispose()
    {
        _running.Cancel();
        _overlay.Dispose();
    }

    /// <summary>Fails the first time, so both outcomes can be seen; then paints a flat color where the hole was.</summary>
    private sealed class Painter(Action<string> log) : IImageGenerator
    {
        private bool _hasFailed;

        public bool IsConfigured => true;

        public async Task<GeneratedImage> GenerateAsync(ImageRequest request, CancellationToken ct = default)
        {
            log("Lấp giả: lần đầu báo lỗi, các lần sau tô một màu");
            await Task.Delay(2500, ct);
            if (!_hasFailed)
            {
                _hasFailed = true;
                throw new InvalidOperationException("Đây là lỗi giả của bản demo. Bấm lại để thấy lần thành công.");
            }
            var (w, h) = request.Portrait ? (1024, 1536) : (1536, 1024);
            var visual = new DrawingVisual();
            using (var dc = visual.RenderOpen()) dc.DrawRectangle(Brushes.Teal, null, new Rect(0, 0, w, h));
            var image = new System.Windows.Media.Imaging.RenderTargetBitmap(w, h, 96, 96, PixelFormats.Pbgra32);
            image.Render(visual);
            return new(BoardArt.Encode(image), null);
        }
    }
}
