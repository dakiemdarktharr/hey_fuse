# Việc design, UI và tạo ảnh

Đọc [AGENTS.md](AGENTS.md) trước. Làm từng task một, theo thứ tự trong nhóm. Chữ `<mascot>` và `<giao diện>` là lựa chọn của người dùng ghi ở đầu `AGENTS.md`.

| Mã | Việc | Cần trước | Trạng thái |
|---|---|---|---|
| T1 | HTML Tia + toyetic nhỏ gọn theo 7 ảnh tham chiếu | Người dùng chọn Tia và brief mới 2026-12-14 | đã dựng `toyetic/index.html`; 46 kiểm tra browser đạt; chờ người dùng đánh giá palette/motion |
| A1 | Tìm nét vẽ cuối cho mascot | người dùng chọn mascot | chưa làm |
| A2 | Hoàn thiện mascot SVG | A1 | chưa làm |
| A3 | Icon app và icon khay hệ thống | A2 | chưa làm |
| A4 | Ba hình cho lần mở đầu | A2 | chưa làm |
| A5 | Ảnh đầu README và ảnh chia sẻ GitHub | A2 | chưa làm |
| B1 | Bổ sung bản mẫu: nền tối, tiếng Anh, trạng thái còn thiếu | người dùng chọn giao diện | chưa làm |
| C1 | Lớp overlay WPF: cursor, vệt, mascot, chỉ điểm, highlight | A2, B1 | xong, chờ người dùng thử trên màn hình thật |
| C2 | Các panel WPF | C1 | xong, chờ người dùng thử trên màn hình thật |
| C3 | Board chú thích | C1 | xong, chờ người dùng thử trên màn hình thật |
| C4 | Chế độ demo và bàn giao | C2, C3 | xong, chờ người dùng thử trên màn hình thật |

Nhóm A và B chỉ đụng `design/`. Nhóm C là code C#.

**Cập nhật 2026-12-14:** Người dùng chọn Tia, yêu cầu hướng toyetic trắng cardboard / đen gang / cam neon. T1 ưu tiên bản HTML nhỏ gọn để kiểm tra cảm giác trước khi hoàn thiện mascot/WPF. Palette đề xuất `#F4F0E6 / #252421 / #FF5C00`, chưa được duyệt. Handoff và giới hạn nằm trong `toyetic/README.md`; chưa đánh dấu A1–A5/B1/C1–C4 hoàn tất chỉ từ prototype này.

---

## A. Hình và ảnh

### A1. Tìm nét vẽ cuối cho mascot

Bản SVG hiện tại đúng ý tưởng nhưng là nháp hình học. Cần ba cách vẽ khác nhau của **cùng một nhân vật** để người dùng chọn.

Làm: xem `references/mascot-<mascot>.png`, rồi gọi `image_gen` ba lần, mỗi lần một dòng `Variation`.

```text
Use case: logo-brand
Asset type: character concept sheet for a desktop assistant mascot shown at 40 px beside the mouse cursor
Input images: Image 1: character reference. Keep the same character, colours and parts; redraw the shapes better.
Primary request: one clean concept sheet with the character in three poses: resting, pointing up-right, confused
Subject: <dán dòng Subject của mascot bên dưới>
Variation: <dán một dòng Variation bên dưới>
Style/medium: flat vector-like illustration, solid fills, one bold dark outline of even width, rounded corners
Composition/framing: three poses in one row, equal size, generous space between them, full figure visible
Scene/backdrop: plain light grey #E4E6E8
Constraints: readable silhouette at 32 px; eyes are the largest detail; at most five colours
Avoid: text, letters, gradients, drop shadows, 3D shading, texture, extra characters, props, background scenery
```

Subject:
- `tia`: `a small living spark with three uneven flame tips, orange body with a yellow inner flame, two large dark oval eyes; its tail is a striped cream fuse cord that curls at rest, goes straight like a rod when pointing, and bends into a question mark when confused`
- `khung`: `a living selection box: a pink square with a dark outline and four white square handles on its corners, two large dark oval eyes; it stretches one corner toward the target when pointing and twists out of square when confused`
- `tacke`: `a small green chameleon in side view with a curled tail, two bulging turret eyes and darker green bands; it points with a long pink tongue and looks in two different directions when confused`

Variation:
1. `rounder and softer, larger head, shorter tail or limbs`
2. `sharper and livelier, more asymmetric silhouette, strong diagonal movement`
3. `most simplified, fewest shapes that still read as this character`

Giao: `design/concepts/<mascot>-1.png`, `-2.png`, `-3.png`. Với mỗi ảnh, cắt riêng tư thế nghỉ và thu về 40 px, ghép cả ba lên nền trắng, xám `#8C9196` và đen `#232323` thành `design/concepts/<mascot>-40px.png`.

Xong khi: người dùng đã chọn một bản hoặc nói rõ lấy gì từ bản nào. **Dừng ở đây chờ họ chọn.**

### A2. Hoàn thiện mascot SVG

Vẽ lại theo bản đã chọn, trong `mascots/build.py`. Không dùng công cụ tự đổi ảnh sang SVG: kết quả nhiều điểm thừa và không diễn được tâm trạng.

- Giữ đủ 7 file: `idle`, `listening`, `thinking`, `talking`, `pointing`, `happy`, `confused`. Tên trùng enum `MascotMood` trong `src/Fuse.Contracts/Overlay.cs`.
- Chỉ dùng path, ellipse, rect và stroke. Không filter, mask, gradient hay ảnh nhúng, vì C1 sẽ đổi sang hình WPF.
- `pointing` luôn chỉ lên góc phải trên. App tự lật hoặc xoay theo hướng cần chỉ.
- Chuyển động nhẹ và tắt khi máy bật giảm chuyển động (khối `MOTION` đã làm sẵn).
- Lỗi đã biết ở `tia`: ba ngọn lửa đều nhau nên giống vương miện; cạnh bên gãy góc ở chỗ nối với đáy; cuộn dây ở `thinking` bị chồng nét.

Giao: `mascots/<mascot>/*.svg` mới, và `references/mascot-<mascot>.png` xuất lại (lưới 4 cột, mỗi hình 320 px, có tên tâm trạng, nền `#E4E6E8`).

Xong khi: ở 32 px vẫn phân biệt được cả 7 tâm trạng trên nền trắng, xám và đen; `index.html` hiện hình mới mà không phải sửa.

### A3. Icon app và icon khay hệ thống

Vẽ bằng SVG, không dùng `image_gen`. Từ 48 px trở lên dùng nguyên mascot. Ở 16, 20, 24 và 32 px vẽ bản riêng: chỉ phần đầu, bỏ đuôi và chi tiết, mắt to hơn, cạnh bám lưới pixel.

Giao:
- `design/icon/fuse.svg` và `design/icon/fuse-small.svg`
- `design/icon/fuse.ico` chứa 16, 20, 24, 32, 48, 64, 256 px, nền trong suốt
- `design/icon/preview.png`: mọi cỡ trên nền taskbar sáng `#F3F3F3` và tối `#202020`

Xong khi: mở lại file `.ico` bằng Pillow thấy đủ 7 cỡ, và cỡ 16 px vẫn nhận ra nhân vật. Gắn icon vào `src/Fuse.App` là việc của phiên điều phối: báo người dùng.

### A4. Ba hình cho lần mở đầu

Minh họa ba bước dùng Fuse, đặt cạnh chữ trong cửa sổ lần mở đầu. Cùng nhân vật, cùng nét, đi thành một bộ.

```text
Use case: illustration-story
Asset type: onboarding illustration, set of three, shown at 280 x 180 px
Input images: Image 1: character reference. Keep the character design, colours and outline unchanged.
Primary request: <dán một dòng Scene bên dưới>
Style/medium: flat vector-like illustration, solid fills, one bold dark outline of even width
Composition/framing: 14:9 landscape, character large and slightly off-centre, calm empty space around it
Color palette: the character keeps its own colours; everything else is white and neutral greys #D9DCDE, #8C9196, #3F3F3F
Constraints: transparent background; reads clearly at 280 px wide; one idea per picture
Avoid: text, letters, numbers, logos, real app interfaces, gradients, shadows, people, hands
```

Scene:
1. `hold`: `the character perks up beside a plain mouse cursor arrow that glows, above three blank keyboard keys pressed down together`
2. `circle`: `the character draws one closed loop around a simple layout of three blank cards`
3. `approve`: `the character presents a short checklist of three blank lines with check marks, while a tilted card straightens into place`

Giao: `design/onboarding/hold.png`, `circle.png`, `approve.png`, mỗi ảnh đúng 1120 x 720, nền trong suốt thật.

Xong khi: ba ảnh đặt cạnh nhau nhìn ra cùng một nhân vật, kiểm tra kênh alpha bằng Pillow, và đọc được trên cả nền của giao diện đã chọn lẫn nền trắng.

### A5. Ảnh đầu README và ảnh chia sẻ GitHub

Không để `image_gen` vẽ giao diện: nó sẽ bịa ra tính năng. Dựng bằng HTML từ `index.html`: trạng thái `suggest` của `<giao diện>`, phóng to mascot, thêm chữ thật.

- `design/brand/social.png`, đúng 1280 x 640, dưới 1 MB. Chữ: "Fuse" và "Circle anything on screen. Get design help." Chừa 40 px mỗi mép.
- `design/brand/readme-light.png` và `readme-dark.png`, đúng 1600 x 800.
- Nguồn HTML để trong `design/brand/` để sửa lại được.

Ghi chữ "Concept" nhỏ trên ảnh cho tới khi app thật chạy được, vì README đang nói chưa tính năng nào chạy. Chèn ảnh vào `README.md` và tải ảnh chia sẻ lên GitHub là việc của người dùng hoặc phiên điều phối.

---

## B. Bản mẫu

### B1. Bổ sung bản mẫu

Bản mẫu mới có tiếng Việt, một app nền sáng và các trạng thái suôn sẻ. Thêm vào `index.html`, cho giao diện đã chọn:

- **Nền app:** sáng, tối (như app dựng 3D), và ảnh nhiều màu. Vệt khoanh, highlight và mascot phải thấy rõ trên cả ba.
- **Tiếng Anh:** nút đổi ngôn ngữ, đổi mọi chữ của Fuse. Chữ dài hơn không được vỡ khung.
- **Trạng thái còn thiếu:**
  - `thinking`: đang chờ câu trả lời, trước chữ đầu tiên
  - `error`: ví dụ "Fuse chưa đăng nhập được Claude Code. Mở Terminal, chạy `claude` rồi đăng nhập, sau đó gọi lại Fuse."
  - `guide`: hướng dẫn real-time theo bước, có bước hiện tại và bước kế
  - `picture`: đang tạo ảnh (khoảng 45 giây), rồi hiện ảnh với nút dùng, tạo lại, bỏ
  - `listening`: giọng nói bật, hiện chữ vừa nghe
- **Panel gần mép màn hình:** quy tắc lật sang phía còn chỗ, không che vùng vừa khoanh.

Xuất lại `references/ui-<giao diện>.png` đủ trạng thái mới. Giữ nguyên hai giao diện kia.

Xong khi: chữ đạt tương phản 4,5:1, nét và icon đạt 3:1 (tính bằng số, ghi lại kết quả); đi hết bằng phím Tab và Enter; không chữ nào tràn ở hai ngôn ngữ.

---

## C. Làm thật trong WPF

Contract phải cài: `IOverlay` trong `src/Fuse.Contracts/Overlay.cs`. Kiểu dữ liệu nằm trong `Brain.cs`, `Design.cs`, `Editing.cs`, `Geometry.cs`, `Screen.cs`. Đọc lại các file này trước khi viết vì chúng còn đổi. Hiện `src/Fuse.Overlay` mới có file project.

Luật chung cho nhóm C:
- Tọa độ là pixel vật lý ở mọi nơi. Chỉ đổi sang đơn vị WPF ở sát lớp vẽ. Đặt tên phân biệt pixel ảnh và pixel màn hình; dùng `Screenshot.ToScreen` để đổi.
- Mọi hàm của `IOverlay` gọi được từ luồng bất kỳ. Sự kiện bàn phím, chuột tới từ luồng nền.
- Không cướp focus, trừ khi người dùng bấm hoặc gõ trong Fuse. Phần không có nút phải để chuột xuyên qua.
- `Fuse.Core` tự ẩn cửa sổ của Fuse lúc chụp. Overlay không cần đặt `WDA_EXCLUDEFROMCAPTURE`.
- Chuỗi tiếng Việt và tiếng Anh nằm trong file resource, không viết thẳng trong code.
- Không nuốt lỗi, không tự chuyển sang cách khác mà không báo. Cảnh báo build được tính là lỗi.

### C1. Lớp overlay

`SetCursorGlow`, `AddTrailPoint`, `ClearTrail`, `SetMood`, `PointAtAsync`, `ShowMarks`, `ClearMarks`.

- Cửa sổ trong suốt luôn ở trên, không hiện trong taskbar và Alt+Tab, phủ đúng khi các màn hình có tỉ lệ DPI khác nhau.
- Vệt vẽ mượt khi nhận hàng trăm điểm mỗi giây; không giữ tốn CPU khi không có gì hiện.
- Mascot dựng từ SVG của A2 thành hình vector WPF, không dùng ảnh bitmap. Tắt chuyển động khi Windows tắt hiệu ứng.
- `PointAtAsync`: mascot bay tới cạnh mục tiêu, chĩa đúng vào nó, nhãn luôn nằm trong màn hình.
- Đủ 6 loại `MarkKind`.

Test: đổi tọa độ ở 100%, 125%, 150% và màn hình có tọa độ âm; cách đặt nhãn ở bốn góc; gọi từ luồng nền.

### C2. Các panel

`AskForTextAsync`, `AppendReply`, `ShowReview`, `ConfirmPlanAsync`, `ShowError`. Thêm cửa sổ chọn ngôn ngữ lần đầu và cửa sổ Cài đặt, là hai class public trong `Fuse.Overlay` nhận `ISettingsStore`.

- `AskForTextAsync`: trả `null` khi Esc hoặc bấm ra ngoài; trả focus lại cho app cũ.
- `AppendReply`: chữ tới từng đoạn nhỏ, panel không giật.
- `ShowReview`: `PreviewSvg` là dữ liệu từ model. Không chạy script, không tải tài nguyên ngoài; SVG hỏng thì hiện lỗi ở đúng thẻ đó. Bấm vào mã HEX để sao chép.
- `ConfirmPlanAsync`: hiện hết các bước trước khi hỏi. Đóng bằng bất kỳ cách nào khác nút đồng ý đều là `false`.
- Cài đặt có đúng các mục trong `FuseSettings`, câu chữ lấy từ bản mẫu.

Test: Esc, đóng cửa sổ và hủy bằng token; thứ tự Tab; SVG hỏng; chữ dài ở hai ngôn ngữ.

### C3. Board chú thích

`OpenBoardAsync`, dùng khi vòng khoanh lớn.

- Nền là ảnh chụp đóng băng. Công cụ: chọn, vẽ, mũi tên, chữ, xóa, hoàn tác, làm lại.
- Biến phần tử trong vùng thành vật thể kéo và xóa được, dùng `ScreenContext.Elements`; nếu không có thì người dùng tự khoanh để tách. Chỗ trống lấp bằng màu xung quanh, làm trên máy.
- "Lấp đẹp hơn" mới tạo ảnh AI, và chỉ khi người dùng bấm. Nhận `IImageGenerator` qua constructor; nút ẩn khi `IsConfigured` là `false`.
- Kết quả: ảnh đã sắp xếp và `Changes` viết bằng câu thường, ví dụ "Kéo cột thứ ba sang phải 40 px".

Test: hoàn tác và làm lại theo chuỗi thao tác; lấp màu trên nền trơn và nền chuyển sắc; kết quả đúng kích thước ảnh gốc.

### C4. Chế độ demo và bàn giao

Công cụ nhỏ `tests/Fuse.Overlay.Tests/Demo` (project riêng, không thêm vào `Fuse.slnx`) chạy mọi trạng thái bằng dữ liệu giả, không cần AI, có phím tắt để thoát ngay.

Bàn giao: chụp các trạng thái từ demo, đặt cạnh bản mẫu, liệt kê chỗ lệch. Ghi kết quả test thật và những gì cần người dùng tự thử, gồm nhiều màn hình và DPI khác nhau. Nếu `CLAUDE.md` trên máy có chỉ thư mục `Handoffs`, ghi một file ở đó.

### Cần phiên điều phối quyết định trước C2

`IOverlay` hiện chưa có chỗ cho các việc sau. Không tự sửa contract; báo người dùng chuyển lời:
- Bắt đầu câu trả lời mới hoặc xóa câu cũ (chỉ có `AppendReply`).
- Hiện tiến độ từng bước khi đang sửa, và nút hoàn tác cả lượt.
- Hiện ảnh vừa tạo (`BrainEvent.ImageNeeded` đã có, nơi hiện thì chưa).
- Báo lại người dùng đã chọn phương án bố cục nào trong `ShowReview`.
