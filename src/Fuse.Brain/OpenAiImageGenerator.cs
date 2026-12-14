using System.IO;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Net.Http.Json;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>Pictures from OpenAI. Failures are <see cref="BrainException"/>; nothing is retried, because each try costs money.</summary>
/// <param name="envFile">Holds a line OPENAI_API_KEY=... and is read on each use, so a key pasted later works at once.</param>
/// <param name="http">Its timeout should allow about three minutes; OpenAI says a picture can take two.</param>
public sealed class OpenAiImageGenerator(string envFile, HttpClient http, Func<UiLanguage> language) : IImageGenerator
{
    private const int MaxReferences = 16;
    // USD per million tokens, the same for both models. https://developers.openai.com/api/docs/pricing on 2026-12-14
    private const decimal TextIn = 5m, ImageIn = 8m, Output = 30m;

    public bool IsConfigured => ReadKey() is not null;

    public async Task<GeneratedImage> GenerateAsync(ImageRequest request, CancellationToken ct = default)
    {
        var lang = language();
        var key = ReadKey() ?? throw new BrainException(Say.In(lang,
            "Chưa có OpenAI API key nên Fuse chưa tạo ảnh được. Dán key vào file .env.local rồi thử lại.",
            "There is no OpenAI API key yet, so Fuse can't make pictures. Paste the key into .env.local, then try again."), $"No OPENAI_API_KEY in {envFile}");
        if (request.Mask is not null && request.References.Count == 0) throw new ArgumentException("A mask needs a reference image to apply to.", nameof(request));
        if (request.References.Count > MaxReferences) throw new BrainException(Say.In(lang,
            $"Chỉ dùng được tối đa {MaxReferences} ảnh tham khảo mỗi lần. Bỏ bớt ảnh rồi thử lại.",
            $"A picture can use at most {MaxReferences} references. Remove some, then try again."), $"{request.References.Count} references");

        var fields = new Dictionary<string, string>
        {
            ["model"] = request.Tier == ImageTier.Final ? "gpt-image-2.6-flare" : "gpt-image-2",
            ["prompt"] = request.Prompt,
            ["quality"] = "low", // the price target allows nothing higher
            ["size"] = request.Portrait ? "1024x1536" : "1536x1024",
            ["output_format"] = "png",
        };
        using var message = new HttpRequestMessage(HttpMethod.Post,
            "https://api.openai.com/v1/images/" + (request.References.Count > 0 ? "edits" : "generations"));
        message.Headers.Authorization = new AuthenticationHeaderValue("Bearer", key);
        if (request.References.Count > 0)
        {
            var form = new MultipartFormDataContent();
            foreach (var (name, value) in fields) form.Add(new StringContent(value), name);
            for (var i = 0; i < request.References.Count; i++) form.Add(ImagePart(request.References[i]), "image[]", $"reference{i}.{Format(request.References[i])}");
            if (request.Mask is { } mask) form.Add(ImagePart(mask), "mask", "mask.png");
            message.Content = form;
        }
        else message.Content = JsonContent.Create(fields);

        try
        {
            using var response = await http.SendAsync(message, ct);
            var body = await response.Content.ReadAsStringAsync(ct);
            if (!response.IsSuccessStatusCode) throw Failure(response.StatusCode, body, lang);
            using var json = JsonDocument.Parse(body);
            var png = Convert.FromBase64String(json.RootElement.GetProperty("data")[0].GetProperty("b64_json").GetString()!);
            return new GeneratedImage(png, Cost(json.RootElement));
        }
        catch (HttpRequestException e)
        {
            throw new BrainException(Say.In(lang, "Không kết nối được tới OpenAI. Kiểm tra mạng rồi thử lại.",
                "Couldn't reach OpenAI. Check your connection, then try again."), e.Message, e);
        }
        catch (TaskCanceledException e) when (!ct.IsCancellationRequested)
        {
            throw new BrainException(Say.In(lang, "OpenAI tạo ảnh quá lâu nên Fuse đã dừng. Thử lại sau ít phút.",
                "OpenAI took too long, so Fuse stopped waiting. Try again in a few minutes."), e.Message, e);
        }
        catch (Exception e) when (e is JsonException or KeyNotFoundException or FormatException or InvalidOperationException)
        {
            throw new BrainException(Say.In(lang, "OpenAI trả về kết quả Fuse không đọc được. Hãy thử lại.",
                "OpenAI sent back something Fuse can't read. Try again."), e.Message, e);
        }
    }

    /// <summary>Null when the usage is missing or changed shape: the picture is already paid for, so it is kept.</summary>
    private static decimal? Cost(JsonElement response)
    {
        if (!response.TryGetProperty("usage", out var usage) || usage.ValueKind != JsonValueKind.Object
            || !usage.TryGetProperty("output_tokens", out var output) || !usage.TryGetProperty("input_tokens_details", out var input)
            || !input.TryGetProperty("text_tokens", out var text) || !input.TryGetProperty("image_tokens", out var image)) return null;
        return (text.GetInt32() * TextIn + image.GetInt32() * ImageIn + output.GetInt32() * Output) / 1_000_000m;
    }

    private static BrainException Failure(HttpStatusCode status, string body, UiLanguage lang)
    {
        string? code = null, text = null;
        try
        {
            using var json = JsonDocument.Parse(body);
            var error = json.RootElement.GetProperty("error");
            code = error.TryGetProperty("code", out var c) ? c.GetString() : null;
            // A rejected key is partly repeated in OpenAI's message, which must not reach a log.
            if (status != HttpStatusCode.Unauthorized) text = error.TryGetProperty("message", out var m) ? m.GetString() : null;
        }
        catch (Exception e) when (e is JsonException or KeyNotFoundException or InvalidOperationException) { } // a proxy's error page; the status still says enough
        var message = (status, code) switch
        {
            (HttpStatusCode.Unauthorized, _) => Say.In(lang, "OpenAI không nhận API key này. Kiểm tra lại key trong .env.local.", "OpenAI rejected this API key. Check the key in .env.local."),
            (HttpStatusCode.Forbidden, _) => Say.In(lang, "Tài khoản OpenAI chưa được phép dùng model ảnh này. Vào platform.openai.com để xác minh tổ chức.", "This OpenAI account can't use the image model yet. Verify the organization at platform.openai.com."),
            (_, "insufficient_quota" or "billing_hard_limit_reached") => Say.In(lang, "Tài khoản OpenAI đã hết tiền hoặc chạm giới hạn chi. Kiểm tra mục Billing.", "The OpenAI account is out of credit or at its spending limit. Check Billing."),
            (HttpStatusCode.TooManyRequests, _) => Say.In(lang, "OpenAI đang giới hạn số lần tạo ảnh. Chờ một phút rồi thử lại.", "OpenAI is limiting requests right now. Wait a minute, then try again."),
            (_, "moderation_blocked") => Say.In(lang, "OpenAI từ chối nội dung ảnh này. Hãy đổi mô tả hoặc ảnh tham khảo.", "OpenAI declined this picture. Change the description or the references."),
            ( >= HttpStatusCode.InternalServerError, _) => Say.In(lang, "OpenAI đang gặp sự cố. Thử lại sau ít phút.", "OpenAI is having trouble. Try again in a few minutes."),
            _ => Say.In(lang, "OpenAI không nhận yêu cầu tạo ảnh này. Hãy đổi mô tả rồi thử lại.", "OpenAI didn't accept this picture request. Change the description, then try again."),
        };
        return new BrainException(message, $"HTTP {(int)status} {code}: {text}");
    }

    private string? ReadKey()
    {
        if (!File.Exists(envFile)) return null;
        foreach (var line in File.ReadLines(envFile))
            if (line.Split('=', 2) is [var name, var value] && name.Trim() == "OPENAI_API_KEY" && value.Trim().Trim('"') is { Length: > 0 } key) return key;
        return null;
    }

    internal static string Format(byte[] image) => image switch
    {
        [0x89, 0x50, ..] => "png",
        [0xFF, 0xD8, ..] => "jpeg",
        [0x52, 0x49, 0x46, 0x46, ..] => "webp",
        _ => throw new ArgumentException("References must be PNG, JPEG or WebP."),
    };

    private static ByteArrayContent ImagePart(byte[] image) =>
        new(image) { Headers = { ContentType = new MediaTypeHeaderValue("image/" + Format(image)) } };
}
