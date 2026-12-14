using System.IO;
using System.Net;
using System.Net.Http;
using System.Text;
using Fuse.Contracts;

namespace Fuse.Brain.Tests;

public sealed class OpenAiImageGeneratorTests : IDisposable
{
    private const string Good = """{"data":[{"b64_json":"AQID"}],"usage":{"input_tokens":1050,"input_tokens_details":{"text_tokens":50,"image_tokens":1000},"output_tokens":200}}""";
    private readonly string _env = Path.GetTempFileName();
    private readonly Recorder _web = new();
    public void Dispose() => File.Delete(_env);

    private OpenAiImageGenerator Generator(string env = "# note\nOPENAI_API_KEY=test-key\n")
    {
        File.WriteAllText(_env, env);
        return new OpenAiImageGenerator(_env, new HttpClient(_web), () => UiLanguage.English);
    }

    private static ImageRequest Request(ImageTier tier = ImageTier.Draft, byte[]? reference = null, byte[]? mask = null) =>
        new("A cat", tier, reference is null ? [] : [reference], mask, Portrait: true);

    [Theory]
    [InlineData(ImageTier.Draft, "gpt-image-2")]
    [InlineData(ImageTier.Final, "gpt-image-2.6-flare")]
    public async Task Pictures_are_always_low_quality_and_cost_comes_from_usage(ImageTier tier, string model)
    {
        var image = await Generator().GenerateAsync(Request(tier));
        Assert.Equal([1, 2, 3], image.Png);
        Assert.Equal(0.01425m, image.CostUsd); // 50 text at $5, 1000 image at $8 and 200 output at $30 per million
        Assert.EndsWith("/generations", _web.Url);
        Assert.Contains($"\"model\":\"{model}\"", _web.Body);
        Assert.Contains("\"quality\":\"low\"", _web.Body);
        Assert.Contains("\"size\":\"1024x1536\"", _web.Body);
        Assert.Equal("Bearer test-key", _web.Key);
    }

    [Fact]
    public async Task References_and_mask_go_to_the_edit_endpoint()
    {
        await Generator().GenerateAsync(Request(reference: [0xFF, 0xD8, 9], mask: [0x89, 0x50, 9]));
        Assert.EndsWith("/edits", _web.Url);
        Assert.Contains("name=\"image[]\"", _web.Body);
        Assert.Contains("image/jpeg", _web.Body);
        Assert.Contains("name=mask", _web.Body);
        await Assert.ThrowsAsync<ArgumentException>(() => Generator().GenerateAsync(Request(mask: [0x89, 0x50])));
    }

    [Fact]
    public async Task A_paid_picture_is_kept_when_its_price_is_unknown()
    {
        _web.Answer = """{"data":[{"b64_json":"AQID"}]}""";
        Assert.Null((await Generator().GenerateAsync(Request())).CostUsd);
    }

    [Fact]
    public async Task Without_a_key_nothing_is_sent()
    {
        var generator = Generator("OPENAI_API_KEY=\n");
        Assert.False(generator.IsConfigured);
        Assert.Contains(".env.local", (await Assert.ThrowsAsync<BrainException>(() => generator.GenerateAsync(Request()))).UserMessage);
        Assert.Null(_web.Url);
        File.WriteAllText(_env, "OPENAI_API_KEY=later");
        Assert.True(generator.IsConfigured);
    }

    [Theory]
    [InlineData(401, "invalid_api_key", "rejected this API key")]
    [InlineData(403, null, "Verify the organization")]
    [InlineData(429, "insufficient_quota", "out of credit")]
    [InlineData(429, "rate_limit_exceeded", "Wait a minute")]
    [InlineData(400, "moderation_blocked", "declined this picture")]
    [InlineData(400, "invalid_value", "Change the description")]
    [InlineData(502, null, "having trouble")]
    public async Task Failures_say_what_to_do_and_never_repeat_the_key(int status, string? code, string expected)
    {
        _web.Status = (HttpStatusCode)status;
        _web.Answer = code is null ? "<html>" : $"{{\"error\":{{\"code\":\"{code}\",\"message\":\"Bad key test-k**y\"}}}}";
        var error = await Assert.ThrowsAsync<BrainException>(() => Generator().GenerateAsync(Request()));
        Assert.Contains(expected, error.UserMessage);
        if (status == 401) Assert.DoesNotContain("test-k", error.ToString());
    }

    private sealed class Recorder : HttpMessageHandler
    {
        public HttpStatusCode Status = HttpStatusCode.OK;
        public string Answer = Good;
        public string? Url, Body, Key;

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct)
        {
            (Url, Key) = (request.RequestUri!.ToString(), request.Headers.Authorization!.ToString());
            Body = Encoding.Latin1.GetString(await request.Content!.ReadAsByteArrayAsync(ct));
            return new HttpResponseMessage(Status) { Content = new StringContent(Answer) };
        }
    }
}
