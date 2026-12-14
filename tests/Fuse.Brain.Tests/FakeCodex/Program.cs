// Stands in for codex.exe. The word after "scenario:" in the request picks what happens; messages are copied from the real 0.167.0.
// CODEX_HOME/login.txt holds what "login status" prints, and no file means signed out.
using System.Diagnostics;
using System.Text;
using System.Text.Json;

Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
var home = Environment.GetEnvironmentVariable("CODEX_HOME")!;
if (args is ["login", "status"])
{
    var login = Path.Combine(home, "login.txt");
    Console.Error.WriteLine(File.Exists(login) ? File.ReadAllText(login) : "Not logged in");
    return File.Exists(login) ? 0 : 1;
}
if (args is ["child"]) { Thread.Sleep(60_000); return 0; }

var request = Console.In.ReadToEnd();
File.WriteAllText(Path.Combine(home, "seen.json"), JsonSerializer.Serialize(new
{
    args, request,
    leaked = Environment.GetEnvironmentVariables().Keys.Cast<string>().Where(k => k.StartsWith("OPENAI_") || (k.StartsWith("CODEX_") && k != "CODEX_HOME")),
    references = Directory.GetFiles(Environment.CurrentDirectory).Select(f => new { name = f, size = new FileInfo(f).Length }),
}));
var id = Guid.NewGuid().ToString();
Console.Error.WriteLine("Reading additional input from stdin...");
Console.WriteLine($$"""{"type":"thread.started","thread_id":"{{id}}"}""");
Console.WriteLine("""{"type":"turn.started"}""");
switch (request.Split("scenario:").Last().Trim())
{
    case "picture":
        var folder = Directory.CreateDirectory(Path.Combine(home, "generated_images", id)).FullName;
        File.WriteAllBytes(Path.Combine(folder, "exec-1.png"), [1, 2, 3]);
        Reply("done");
        return 0;
    case "declined":
        Reply("The request is not allowed.");
        return 0;
    case "limit":
        return Fail("You've hit your usage limit. Try again later.");
    case "expired":
        return Fail("unexpected status 401 Unauthorized: Missing bearer or basic authentication in header");
    case "offline":
        return Fail("workspace routing discovery failed");
    case "old":
        return Fail("The 'gpt-6-astra' model is not supported when using Codex with a ChatGPT account.");
    case "garbage":
        Console.WriteLine("not json");
        return 0;
    case "hang":
        var child = Process.Start(new ProcessStartInfo(Environment.ProcessPath!, "child") { UseShellExecute = false })!;
        File.WriteAllText(Path.Combine(home, "pids.tmp"), $"{Environment.ProcessId} {child.Id}");
        File.Move(Path.Combine(home, "pids.tmp"), Path.Combine(home, "pids.txt"));
        Thread.Sleep(60_000);
        return 0;
    default:
        return 9;
}

void Reply(string text) => Console.WriteLine(JsonSerializer.Serialize(new { type = "item.completed", item = new { id = "item_0", type = "agent_message", text } }));
int Fail(string message)
{
    Console.WriteLine(JsonSerializer.Serialize(new { type = "turn.failed", error = new { message } }));
    return 1;
}
