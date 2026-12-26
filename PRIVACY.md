# Privacy

> **Fuse 1.0** has only the island and Adjust page. Of what is listed below, it uses only updates, anonymous usage stats, settings, the log file, pasted and exported pictures, saved screenshots (if you turn them on) and starting with Windows. It sends nothing to Claude, Codex or any other AI, and does not listen to the microphone. The rest is about version 0.5 and the full build.

## What leaves this PC

- **Screenshots and circled areas** go only to your own Claude Code, which you sign in to. Anthropic's terms and privacy policy apply to that. A review sends only the area you circled or the window you chose. A question, or a request to change something, sends a picture of the whole screen you are working on, including any other windows visible there, so that Fuse can point at things. Fuse also sends the text it read from that window and what you typed or said.
- **Pictures** are made by the Codex app, which you sign in to with ChatGPT. Codex receives your prompt and any reference pictures you chose. When the picture should start from your screen, Fuse first shows you that picture and the exact prompt, and sends them only if you agree. OpenAI's terms apply.
- **Web search** by Claude needs your approval each time. The exact search words are shown first. After a file you dropped in joins a conversation, Fuse refuses web search.
- **Design ideas.** When you ask for a page or for ideas, Fuse opens a window with Dribbble, Behance, Awwwards, Land-book and Pinterest, and searches them for a few words made from what you said, never from your screen. These are the real sites: they see your visit as in any browser, and their terms apply. Fuse does not download from them. If you choose or circle something there, a picture of it goes to your Claude Code.
- **FreeStyle.** While Fuse builds a page for you, it sends pictures of the whole screen that page is on to your Claude Code, including any other windows visible there, again after each few steps. It stops when you press Esc or move the mouse, and asks before it sends, publishes or deletes anything.
- **Pinterest** opens from a review only after you approve the search words. Fuse does not download from Pinterest.
- **Voice recognition and speech run on your PC.** Turning voice on downloads the speech models once from Hugging Face (about 890 MB), and checks their SHA-256.
- **Claude Code installation** (only if you press Install): Fuse runs Anthropic's official installer, `irm https://claude.ai/install.ps1`.
- **Updates** come from GitHub Releases of `dakiemdarktharr/hey_fuse`. Fuse checks when it starts and every 6 hours.
- **Anonymous usage stats (Beta, on by default).** To find where people get stuck, Fuse sends PostHog (US servers) small events: which feature was used, how long it took, whether it worked, where the practice or Claude setup stopped, plus the app version, Windows build, screen count, scale and language. Each PC gets a random id that names no one. Fuse never sends pictures, screen text, your questions or notes, file, window or document names. Values that are not plain numbers, yes/no or short codes are dropped before anything is queued (`src/Fuse.App/Usage.cs`). Unsent events wait in `%LOCALAPPDATA%\Fuse\usage-pending.json`. Turn it off in Settings ("Send anonymous usage stats"); delete `usage-id.txt` and `usage-pending.json` in that folder to forget the id. No crash reports are sent.

## What is kept on this PC

| What | Where | Default | How to delete |
|---|---|---|---|
| Settings | `%APPDATA%\Fuse\settings.json` | On | Delete the file (Fuse then uses defaults) |
| Brand memory: short notes on colours, fonts and logo words per project | `%LOCALAPPDATA%\Fuse\brand.json` | On (default) | Settings: turn off. The command "Xem thương hiệu đã nhớ" / "Show remembered brands" lists them, "Xóa thương hiệu đã nhớ" / "Delete remembered brands" deletes them |
| Skill log: names and counts of design principles, no images or text | `%LOCALAPPDATA%\Fuse\skills.json` | Off | Settings, or the command "Xóa nhật ký kỹ năng" / "Delete the skill log" |
| Log file, for finding problems. Keeps about 1 MB and one older file | `%LOCALAPPDATA%\Fuse\log.txt` | On | Delete the file |
| Pasted pictures | `%TEMP%\Fuse\pasted` | On while in use | Cleared when Fuse starts and closes; you can delete the folder |
| Exported pictures from the editor | `%TEMP%\Fuse\export` | On while in use | Delete the folder |
| Pictures you keep | Your Pictures folder, `Fuse\Generated` (or the folder in Settings) | Kept only when you choose | Delete the files |
| Screenshots | Your Pictures folder, `Fuse` | Off (save screenshots is off by default) | Delete the files |
| Fuse's Claude working folder | `%APPDATA%\Fuse\brain` | On | Delete the folder. What Claude Code itself keeps follows Anthropic's terms and privacy policy (https://www.anthropic.com/legal/privacy). |
| Cookies and cache of the design sites in the ideas window | `%LOCALAPPDATA%\Fuse\ideas` | On while in use | Delete the folder |
| Codex pictures | Codex's own folder; Fuse reads the picture and deletes that folder's files | Temporary | Nothing to do |
| Start with Windows | Registry, `HKCU\...\Run` | On (default) | Settings, or turn off |

Voice models are in the `models` folder next to `Fuse.exe`. Uninstalling Fuse removes them.

## Diagnostics

"Diagnose" shows each check on one screen. The "Copy report" button puts a text report on the clipboard only when you press it. The report holds versions, check results and recent log lines. Known secrets are redacted from it. Nothing is sent by Fuse; you paste it where you choose.

## Who to ask

Open an issue at https://github.com/dakiemdarktharr/hey_fuse/issues. Do not put personal data, screenshots or API keys in public issues.

---

# Quyền riêng tư (tiếng Việt)

> **Fuse 1.0** chỉ có đảo và Adjust page. Trong các mục dưới đây, bản này chỉ dùng: cập nhật, thống kê dùng ẩn danh, cài đặt, file nhật ký, ảnh đã dán và ảnh xuất, ảnh chụp màn hình (nếu bạn bật) và khởi động cùng Windows. Bản này không gửi gì tới Claude, Codex hay AI nào khác, và không nghe micro. Phần còn lại nói về bản 0.5 và bản đầy đủ.

## Dữ liệu rời khỏi máy

- **Ảnh chụp và vùng bạn khoanh** chỉ gửi tới Claude Code của chính bạn, nơi bạn đăng nhập. Điều khoản và chính sách của Anthropic áp dụng. Nhận xét chỉ gửi vùng bạn khoanh hoặc cửa sổ bạn chọn. Câu hỏi hoặc yêu cầu chỉnh sửa gửi ảnh cả màn hình bạn đang làm việc, gồm cả các cửa sổ khác đang hiện trên đó, để Fuse chỉ được đúng chỗ. Fuse cũng gửi chữ đọc được từ cửa sổ đó và những gì bạn gõ hoặc nói.
- **Ảnh tạo mới** do app Codex làm, nơi bạn đăng nhập bằng ChatGPT. Codex nhận câu lệnh và ảnh tham khảo bạn chọn. Khi ảnh cần dựa trên màn hình, Fuse cho bạn xem đúng ảnh đó và câu lệnh trước, chỉ gửi khi bạn đồng ý. Điều khoản của OpenAI áp dụng.
- **Tìm web** của Claude cần bạn duyệt mỗi lần. Câu tìm được hiện trước. Khi trong cuộc trò chuyện đã có file bạn thả vào, Fuse từ chối tìm web.
- **Ý tưởng thiết kế.** Khi bạn nhờ làm trang hoặc tìm ý tưởng, Fuse mở một cửa sổ có Dribbble, Behance, Awwwards, Land-book và Pinterest, rồi tìm bằng vài từ lấy từ lời bạn nói, không bao giờ lấy từ màn hình. Đây là trang thật: họ thấy lượt ghé như trong mọi trình duyệt, và điều khoản của họ áp dụng. Fuse không tải gì từ đó. Nếu bạn chọn hoặc khoanh một phần, ảnh phần đó gửi tới Claude Code của bạn.
- **FreeStyle.** Khi dựng trang cho bạn, Fuse gửi ảnh cả màn hình đang chứa trang đó tới Claude Code của bạn, gồm cả các cửa sổ khác đang hiện, lặp lại sau mỗi vài bước. Fuse dừng khi bạn nhấn Esc hoặc di chuột, và hỏi trước khi gửi, đăng hoặc xóa.
- **Pinterest** từ bảng nhận xét chỉ mở sau khi bạn duyệt từ khóa. Fuse không tải gì từ Pinterest.
- **Nhận dạng và đọc giọng nói chạy trên máy bạn.** Khi bật giọng nói, Fuse tải model một lần từ Hugging Face (khoảng 890 MB) và kiểm tra SHA-256.
- **Cài Claude Code** (chỉ khi bạn bấm Cài): Fuse chạy trình cài đặt chính thức của Anthropic, `irm https://claude.ai/install.ps1`.
- **Cập nhật** lấy từ GitHub Releases của `dakiemdarktharr/hey_fuse`. Fuse kiểm tra khi mở và mỗi 6 giờ.
- **Thống kê dùng ẩn danh (bản Beta, bật sẵn).** Để biết người dùng vướng ở đâu, Fuse gửi về PostHog (máy chủ ở Mỹ) các sự kiện nhỏ: dùng tính năng nào, mất bao lâu, có thành công không, bài tập hay bước kết nối Claude dừng ở đâu, kèm phiên bản Fuse, bản Windows, số màn hình, tỉ lệ phóng và ngôn ngữ. Mỗi máy có một mã ngẫu nhiên không gắn với ai. Fuse không bao giờ gửi ảnh, chữ trên màn hình, câu hỏi hay lời dặn, tên file, cửa sổ hay tài liệu. Giá trị nào không phải số, có/không hay mã ngắn đều bị bỏ trước khi xếp hàng (`src/Fuse.App/Usage.cs`). Sự kiện chưa gửi được nằm trong `%LOCALAPPDATA%\Fuse\usage-pending.json`. Tắt trong Cài đặt ("Gửi thống kê dùng ẩn danh"); xóa `usage-id.txt` và `usage-pending.json` trong thư mục đó để quên mã máy. Không gửi báo lỗi tự động.

## Dữ liệu lưu trên máy

| Gì | Ở đâu | Mặc định | Cách xóa |
|---|---|---|---|
| Cài đặt | `%APPDATA%\Fuse\settings.json` | Bật | Xóa file (Fuse dùng mặc định) |
| Bộ nhớ thương hiệu: ghi chú ngắn về màu, font, chữ logo của từng dự án | `%LOCALAPPDATA%\Fuse\brand.json` | Bật (mặc định) | Cài đặt: tắt. Lệnh "Xem thương hiệu đã nhớ" liệt kê, "Xóa thương hiệu đã nhớ" xóa hết |
| Nhật ký kỹ năng: tên và số lần của nguyên tắc thiết kế, không có ảnh hay chữ | `%LOCALAPPDATA%\Fuse\skills.json` | Tắt | Cài đặt, hoặc lệnh "Xóa nhật ký kỹ năng" |
| File nhật ký, để tìm lỗi. Giữ khoảng 1 MB và một file cũ | `%LOCALAPPDATA%\Fuse\log.txt` | Bật | Xóa file |
| Ảnh đã dán | `%TEMP%\Fuse\pasted` | Khi đang dùng | Xóa khi Fuse khởi động và khi đóng; có thể xóa thư mục |
| Ảnh xuất từ trình sửa | `%TEMP%\Fuse\export` | Khi đang dùng | Xóa thư mục |
| Ảnh bạn giữ lại | Thư mục Pictures, `Fuse\Generated` (hoặc thư mục trong Cài đặt) | Chỉ khi bạn chọn giữ | Xóa file |
| Ảnh chụp màn hình | Thư mục Pictures, `Fuse` | Tắt (lưu ảnh chụp mặc định tắt) | Xóa file |
| Thư mục làm việc của Fuse với Claude | `%APPDATA%\Fuse\brain` | Bật | Xóa thư mục. Phần Claude Code tự giữ theo điều khoản và chính sách riêng tư của Anthropic (https://www.anthropic.com/legal/privacy). |
| Cookie và bộ nhớ đệm của các trang design trong cửa sổ ý tưởng | `%LOCALAPPDATA%\Fuse\ideas` | Khi đang dùng | Xóa thư mục |
| Ảnh của Codex | Thư mục của Codex; Fuse đọc ảnh rồi xóa file trong thư mục đó | Tạm thời | Không cần làm gì |
| Khởi động cùng Windows | Registry, `HKCU\...\Run` | Bật (mặc định) | Cài đặt, hoặc tắt |

Model giọng nói nằm trong thư mục `models` cạnh `Fuse.exe`. Gỡ Fuse sẽ xóa chúng.

## Chẩn đoán

"Chẩn đoán" hiện từng kiểm tra trên một màn hình. Nút "Sao chép báo cáo" chỉ đưa báo cáo văn bản lên clipboard khi bạn bấm. Báo cáo gồm phiên bản, kết quả kiểm tra và vài dòng nhật ký gần nhất. Các khóa bí mật đã được che. Fuse không tự gửi gì; bạn tự dán vào nơi bạn chọn.

## Liên hệ

Mở issue tại https://github.com/dakiemdarktharr/hey_fuse/issues. Đừng đưa dữ liệu cá nhân, ảnh chụp hay API key lên issue công khai.
