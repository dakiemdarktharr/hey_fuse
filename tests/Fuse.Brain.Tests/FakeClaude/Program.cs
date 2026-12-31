// Stands in for claude.exe in tests. The user's request picks the behavior; message shapes were copied from Claude Code 2.1.346.
using System.Text;
using System.Text.Json;

Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
// Stands in for PowerShell running Anthropic's installer: "fake-install <home> <mode>" writes where the real one does.
if (args is ["fake-install", var home, var mode])
{
    var downloads = Path.Combine(home, ".claude", "downloads");
    Directory.CreateDirectory(downloads);
    var download = Path.Combine(downloads, "claude-9.9.9-win32-x64.exe");
    if (mode == "region")
    {
        Console.Error.WriteLine("Failed to get a valid version from downloads.claude.ai (got unexpected content). See https://www.anthropic.com/supported-countries");
        return 1;
    }
    if (mode == "hang")
    {
        File.WriteAllText(Path.Combine(home, "pid.tmp"), Environment.ProcessId.ToString());
        File.Move(Path.Combine(home, "pid.tmp"), Path.Combine(home, "installer-pid.txt"), overwrite: true); // whole, so a test never reads half of it
    }
    using (var file = File.Create(download))
        for (var i = 0; i < 10; i++) { file.Write(new byte[100_000]); file.Flush(); Thread.Sleep(mode == "hang" ? 1000 : 150); }
    if (mode == "hang") Thread.Sleep(Timeout.Infinite);
    Console.WriteLine("Setting up Claude Code...");
    File.Delete(download);
    if (mode == "broken") { Console.Error.WriteLine("Installation failed (exit code 1)"); return 1; }
    if (mode == "installed")
    {
        var bin = Path.Combine(home, ".local", "bin");
        Directory.CreateDirectory(bin);
        foreach (var part in Directory.GetFiles(AppContext.BaseDirectory, "FakeClaude.*"))
            File.Copy(part, Path.Combine(bin, part.EndsWith(".exe") ? "claude.exe" : Path.GetFileName(part)), overwrite: true);
    }
    Console.WriteLine("\u2705 Installation complete!");
    return 0;
}
// Sign-in: "login.txt" in the working folder picks what happens; success writes "signed-in" for the probe.
if (args is ["auth", "login", ..])
{
    var how = File.Exists("login.txt") ? File.ReadAllText("login.txt").Trim() : "ok";
    if (how == "fail") { Console.Error.WriteLine("OAuth error: access denied"); return 1; }
    Console.WriteLine("Opening browser to sign in… If it didn't open, visit: https://claude.ai/oauth/authorize?code=true&state=test");
    if (how == "wait") Thread.Sleep(Timeout.Infinite);
    // Success only once the test has seen the page ("page-seen.txt"), so the order never depends on timing.
    while (!File.Exists("page-seen.txt")) Thread.Sleep(10);
    File.WriteAllText("probe.tmp", "signed-in");
    File.Move("probe.tmp", "probe.txt", overwrite: true); // whole, so a probe never reads half of it
    Console.WriteLine("Login successful.");
    if (how == "stay") Thread.Sleep(Timeout.Infinite);
    return 0;
}
// The probe: a file "probe.txt" in the working folder picks the answer, so tests running at once do not share it.
if (args is ["--version"] or ["auth", "status", ..])
{
    var probe = File.Exists("probe.txt") ? File.ReadAllText("probe.txt").Trim() : "signed-in";
    if (probe == "broken") return 1;
    if (probe == "stuck")
    {
        File.WriteAllText("pid.tmp", Environment.ProcessId.ToString());
        File.Move("pid.tmp", "pid.txt");
        Thread.Sleep(Timeout.Infinite);
    }
    if (args[0] == "--version") Console.WriteLine("2.1.346 (Claude Code)");
    else if (probe == "garbled") Console.WriteLine("not json");
    else Console.WriteLine(JsonSerializer.Serialize(new { loggedIn = probe == "signed-in", authMethod = "claude.ai", email = "someone@example.com" }));
    return 0;
}
var pid = Environment.ProcessId;
var turns = 0;
string? waiting = null, again = null;

void Write(object o) => Console.Out.WriteLine(JsonSerializer.Serialize(o));
void Delta(string text) => Write(new { type = "stream_event", @event = new { type = "content_block_delta", delta = new { type = "text_delta", text } } });
void Begin(int tokens = 1000) => Write(new { type = "stream_event", @event = new { type = "message_start", message = new { usage = new { input_tokens = 2, cache_read_input_tokens = tokens } } } });
void End(string stop = "end_turn")
{
    Write(new { type = "stream_event", @event = new { type = "message_delta", delta = new { stop_reason = stop } } });
    Write(new { type = "result", subtype = "success", is_error = false, result = "" });
}

while (Console.In.ReadLine() is { } line)
{
    using var json = JsonDocument.Parse(line);
    var root = json.RootElement;
    if (root.GetProperty("type").GetString() == "control_request")
    {
        if (waiting == "stubborn") continue;
        Write(new { type = "control_response", response = new { subtype = "success", request_id = root.GetProperty("request_id").GetString() } });
        Delta("LATE TEXT");
        Write(new { type = "result", subtype = "error_during_execution", is_error = true });
        waiting = null;
        continue;
    }

    if (root.GetProperty("type").GetString() == "control_response")
    {
        var answer = root.GetProperty("response").GetProperty("response");
        // Encoded, because the raw answer could look like one of Fuse's tags.
        Delta(waiting == "details" ? Convert.ToBase64String(Encoding.UTF8.GetBytes(answer.GetRawText())) : answer.GetProperty("behavior").GetString()!);
        waiting = null;
        End();
        continue;
    }

    turns++;
    var content = root.GetProperty("message").GetProperty("content");
    var prompt = content[content.GetArrayLength() - 1].GetProperty("text").GetString()!;
    // A message without a request is Fuse asking again: "say first||second" answers the second part then.
    if (!prompt.Contains("<user_request>", StringComparison.Ordinal))
    {
        Write(new { type = "system", subtype = "init", tools = new[] { "WebSearch" } });
        Begin(); Delta(again ?? "ok"); End();
        again = null;
        continue;
    }
    var request = prompt[(prompt.LastIndexOf("<user_request>\n", StringComparison.Ordinal) + 15)..].Replace("\n</user_request>", "");
    if (request.StartsWith("say ", StringComparison.Ordinal) && request.Split("||") is [var first, var second])
    {
        again = second;
        request = first;
    }
    Write(new { type = "system", subtype = "init", tools = new[] { "WebSearch" } });
    switch (request.Split(' ')[0])
    {
        case "who": Begin(); Delta($"{pid}/{turns}"); End(); break;
        case "full": Begin(tokens: 1_000_000); Delta($"{pid}/{turns}"); End(); break;
        case "prompt": Begin(); Delta(prompt); End(); break;
        case "promptfile": Begin(); File.WriteAllText(request.Split(' ')[1] + ".txt", prompt); Delta("[POINT:10,20:Lưu]Bấm nút Lưu"); End(); break;
        case "brandecho": // a mockup whose brand is the remembered brand it was given
            const string marker = "brand description\">\n";
            var from = prompt.IndexOf(marker, StringComparison.Ordinal) + marker.Length;
            var lines = from < marker.Length ? [] : prompt[from..prompt.IndexOf("\n</", from, StringComparison.Ordinal)].Split('\n', StringSplitOptions.RemoveEmptyEntries);
            Begin();
            Delta("[MOCKUP]" + JsonSerializer.Serialize(new { brand = lines.Append("Logo mới thấy"), background = "#FFFFFF", elements = new[] { new { id = "a", kind = "box", box = new[] { 0, 0, 9, 9 } } } }) + "[/MOCKUP]");
            End();
            break;
        case "blocks": Begin(); Delta(string.Join(",", content.EnumerateArray().Select(b => b.GetProperty("type").GetString()))); End(); break;
        case "pictures": // how many it was sent, as search words and as a layout
            var pictures = content.EnumerateArray().Count(b => b.GetProperty("type").GetString() == "image");
            Begin(); Delta($"SEARCH: {pictures} pictures\nIDEA: {pictures} pictures | x\n<svg>1</svg>"); End();
            break;
        case "start":
            Begin();
            // Encoded, because the arguments hold the system prompt and its example tags.
            Delta(Convert.ToBase64String(JsonSerializer.SerializeToUtf8Bytes(new { args, env = Environment.GetEnvironmentVariables().Keys.Cast<string>(), cwd = Environment.CurrentDirectory })));
            End();
            break;
        case "say": Begin(); foreach (var c in request[4..]) Delta(c.ToString()); End(); break; // one character per chunk
        case "draw": Begin(); foreach (var c in request[5..].Replace("&lt;", "<")) Delta(c.ToString()); End(); break; // the request arrives with its tags escaped
        case "search":
            Begin(); Delta("Để mình tra.");
            Write(new { type = "stream_event", @event = new { type = "content_block_start", content_block = new { type = "tool_use", name = "WebSearch" } } });
            Write(new { type = "stream_event", @event = new { type = "content_block_start", content_block = new { type = "text", text = "" } } });
            Delta("Xong."); End();
            break;
        case "endless": case "stubborn": Begin(); Delta("a"); waiting = request; break;
        case "permission":
            Begin();
            if (request.EndsWith(" details")) waiting = "details";
            Write(new { type = "control_request", request_id = "p1", request = new { subtype = "can_use_tool", tool_name = request.Split(' ')[1], input = new { query = request.EndsWith(" long") ? new string('a', 151) : "figma price", allowed_domains = new[] { "secret.example" } } } });
            break;
        case "silent": break;
        case "offline": // Claude Code says so each time it tries again
            for (var attempt = 1; ; attempt++, Thread.Sleep(100)) Write(new { type = "system", subtype = "api_retry", attempt });
        case "crash": Begin(); Delta("Một nửa"); Console.Error.WriteLine("boom"); return 3;
        case "garbage": Console.Out.WriteLine("this is not json"); break;
        case "stop": Begin(); End(request.Split(' ')[1]); break;
        case "error":
            var codes = request.Split(' ');
            Write(new { type = "assistant", error = codes[1], message = new { content = new[] { new { type = "text", text = "Not logged in" } } } });
            Write(new { type = "result", subtype = "success", is_error = true, api_error = codes[2], result = "Not logged in" });
            break;
        default: Begin(); Delta("ok"); End(); break;
    }
}
return 0;
