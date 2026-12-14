# Fuse: phần design (đọc file này trước)

Dành cho Codex hoặc bất kỳ agent nào nhận việc design, UI và tạo ảnh của Fuse. Đọc xong file này và một task trong [TASKS.md](TASKS.md) là đủ để bắt đầu.

## Lựa chọn của người dùng

| Mục | Giá trị |
|---|---|
| Mascot | **Tia — đã chọn ngày 2026-12-14** |
| Giao diện | **Toyetic, đã duyệt ngày 2026-12-14** (màu và hình thức) |
| Màu | Cardboard `#F4F0E6`, đen gang `#252421`, cam neon `#FF5C00` |

Bản chuẩn: `toyetic/index.html`. Ba hướng cũ ở `index.html` là lịch sử khám phá.

### Quy tắc giao diện (người dùng yêu cầu, áp dụng cho cả bản WPF)

- **Chữ.** Chỉ giữ chữ người dùng phải đọc để hiểu hoặc dùng được tính năng: hướng dẫn thao tác, lỗi kèm cách sửa, tên hành động. Không tiêu đề panel, hero, khẩu hiệu, phụ đề, lời chào, giới thiệu nhân vật hay chữ trang trí. Giọng chuyên nghiệp.
- **Nút.** Menu ba mục: Đặt câu hỏi, Nhận xét thiết kế, Khoanh vùng. Mỗi panel có một hành động chính, nhiều nhất thêm một hành động phụ, và nút đóng. Danh sách lỗi chính là kế hoạch: bấm "Sửa 2 lỗi" là duyệt cả lượt, không có màn hình xác nhận thêm. Esc dừng, một lần hoàn tác trả lại cả lượt.
- **Không đồng phục.** Mỗi việc một dáng giấy: sổ lò xo (nhận xét), bong bóng (hỏi, đang chạy, kết quả), giấy dán băng keo (trả lời), vé răng cưa (các bước sửa), bìa cắt góc (bản nháp), tấm gang (lỗi).
- **Lệch tay.** Mỗi phần tử một sai số nhỏ: nghiêng, lệch hàng hoặc lệch cỡ. Trung bình 5%, trần 8%, tính theo `humanize()`. Sai số cố định theo seed, không nhảy khi vẽ lại. Không làm lệch vị trí chỉ trỏ, khung chọn hay tọa độ trên bài của người dùng.
- **Màu gặp nhau.** Có nét đen ngăn thì mép sạch. Không có nét đen thì hai màu kéo vệt vào nhau như sơn dầu ướt (bộ lọc `smudge` trong `template.html`). Chữ không bao giờ bị lọc.
- **Cụm nút chọn** (từ khoảng 4 nút cùng loại): xếp theo lưới đều cột trước, rồi vẽ thành keycap cơ nằm trong khay đen. Phím đang chọn màu cam và lún xuống; nhấn thì lún sâu hơn. Nút chiếm nhiều cột thành phím dài như Space. Phím thẳng hàng, cùng cỡ, không nghiêng như bàn phím thật: luật sai số chỉ áp dụng cho các nút khác. Nút hành động đơn lẻ vẫn là giấy cắt.
- **Dropdown**: thẻ đen nghiêng, mở ra thành xấp thẻ xòe lệch; mục đang chọn màu cam và to hơn. Không dùng dropdown mặc định của hệ thống. Đủ phím mũi tên, Enter, Esc.
- **Giá trị liên tục**: bánh xoay có gân, phía trên là vạch mức lớn dần. Kéo ngang, lăn chuột hoặc dùng mũi tên. Không dùng thanh trượt.
- **Đặt chỗ.** Panel không che Tia: trên, rồi dưới, rồi bên cạnh. Kéo Tia giữ nguyên panel đang mở. Nút đóng đồng tâm với góc bo.
- **Phím.** 1, 2, C chọn mục menu; mũi tên di chuyển; Esc đóng hoặc dừng; Ctrl+Z hoàn tác.

## Fuse là gì

Trợ lý AI trên Windows cho designer, viết bằng C#, .NET 10 và WPF. Fuse không có cửa sổ chính; nó vẽ đè lên app người dùng đang mở (PowerPoint, Blender, Figma web, Canva).

1. Giữ Ctrl, rồi Win, rồi Alt (hoặc giữ phím Menu). Cursor sáng lên, mascot hiện cạnh cursor.
2. Khoanh một vùng: Fuse đưa 3-4 phương án bố cục, bảng màu HEX và chỉ lỗi thiết kế. Vòng chưa khép thì hủy.
3. Khoanh từ khoảng 60% màn hình: mở board đóng băng để chú thích, kéo, xóa từng vật thể làm bản tham chiếu.
4. Giữ rồi thả mà không khoanh (khi giọng nói tắt): mở ô gõ chữ nhỏ cạnh cursor.
5. Fuse trả lời, chỉ đúng nút cần bấm, hoặc sửa thẳng trong app. Người dùng duyệt một lần cho cả lượt, Esc để dừng, một nút hoàn tác cả lượt.

Giao diện có tiếng Việt và tiếng Anh. Người dùng là designer: họ nhìn ra ngay khoảng cách lệch, màu sai và hình vẽ cẩu thả.

## Những gì đã có trong thư mục này

| Đường dẫn | Nội dung |
|---|---|
| `toyetic/index.html` | Hướng hiện hành: Tia + toyetic, palette chỉnh trực tiếp, menu gọn, sổ tay và motion nhiều lớp. Xem `toyetic/README.md` để build và kiểm tra |
| `index.html` | Bản mẫu khám phá trước khi chọn: 3 mascot, 3 giao diện, 11 trạng thái. Giữ để tham khảo, không tự áp màu cũ lên hướng toyetic |
| `mascots/build.py` | Nguồn của mọi SVG mascot. Sửa hình thì sửa ở đây, chạy `python design/mascots/build.py` để ghi lại 21 file |
| `mascots/<tên>/<mood>.svg` | Kết quả do `build.py` tạo. Không sửa tay |
| `references/mascot-<tên>.png` | 7 tâm trạng của từng mascot, để xem và làm ảnh tham chiếu khi tạo ảnh |
| `references/ui-<giao diện>.png` | 11 trạng thái của từng giao diện, chụp từ `index.html` |

Mở `index.html` bằng trình duyệt. Phần sau dấu `#` chọn thẳng một màn hình, ví dụ `index.html#tia-xam-suggest`. Trạng thái: `glow`, `trail`, `ask`, `reply`, `suggest`, `flaws`, `point`, `plan`, `board`, `lang`, `settings`.

## Ngôn ngữ hình ảnh

Mascot vẽ trong khung 96 x 96, hiện thật ở **40 px** cạnh cursor, phải đọc được ở 32 px. Hình phẳng, góc bo, viền đậm màu tối, không gradient, không bóng đổ, không 3D.

| Mascot | Mô tả | Màu |
|---|---|---|
| `tia` | Tia lửa có ba ngọn, hai mắt to. Đuôi là dây ngòi sọc: cuộn khi nghĩ, căng thẳng khi chỉ, thành dấu hỏi khi chưa hiểu | viền `#43160A`, cam `#FF7417`, vàng `#FFC93C`, dây `#F3E9DC` và `#B4552A` |
| `khung` | Khung chọn vuông, bốn tay nắm trắng. Diễn cảm bằng cách kéo lệch bốn góc | viền `#3B0A26`, hồng `#F2408F`, trắng |
| `tacke` | Tắc kè hoa nhìn nghiêng, hai mắt lồi nhìn hai hướng, đuôi cuộn, chỉ bằng lưỡi | viền `#10301F`, xanh `#45C46B`, `#C9F07A`, `#1F8F5F`, lưỡi `#FF6B8B` |

| Giao diện | Nguyên tắc | Màu và font |
|---|---|---|
| `xam` | Không dùng màu nào ngoài trắng, xám, đen. Gợi ý nằm trong cột bám mép phải | `#3F3F3F`, `#565656`, `#D6D6D6`, `#FFFFFF`; Archivo |
| `can` | Tờ giấy can đặt lên bài: bút xanh để nói, bút đỏ để chỉ lỗi. Gợi ý trải ngang phía dưới | `#F3F9FD`, `#8DBBDA`, `#1A5A8E`, `#C0112E`; Alegreya Sans, ghi chú Patrick Hand |
| `nhan` | Nhãn dán cắt viền trắng, dán rời quanh vùng khoanh. Lời đáp là bong bóng thoại | `#FFE04A`, `#FFFFFF`, `#1D1A4B`, `#C9105A`; Baloo 2 |

Giá trị đầy đủ nằm ở các khối `[data-dir=...]` trong CSS của `index.html`.

Câu chữ: ngắn, động từ rõ, nút nói đúng việc sẽ xảy ra ("Sửa 2 lỗi", không phải "Xác nhận"). Báo lỗi nói cái gì hỏng và phải làm gì.

## Luật

- **Phạm vi.** Chỉ sửa `design/`, `src/Fuse.Overlay/`, `tests/Fuse.Overlay.Tests/`. Cần đổi `src/Fuse.Contracts`, `src/Fuse.App`, `Fuse.slnx` hay file ở gốc repo thì dừng và báo người dùng; phiên điều phối giữ các file đó.
- **Người khác đang sửa cùng checkout.** Chạy `git status` trước. File lạ chưa commit ngoài phạm vi trên là của phiên khác: không sửa, không stash, không reset, không đổi nhánh.
- **Git.** Làm trên `main`. Thêm file theo tên, không dùng `git add -A`. Commit nhỏ, thông điệp tiếng Anh. Không ghi Codex, OpenAI hay AI nào là tác giả hoặc co-author. Không force-push. Có sửa C# thì chỉ push khi test đạt.
- **Bí mật.** Không đọc, in, sao chép hay commit `.env.local`. Repo này public: không đưa vào ảnh hay tài liệu thông tin cá nhân, đường dẫn máy, ảnh chụp màn hình thật của người dùng.
- **Ổ C gần đầy.** Không tải model hay cache về C. Dùng `.tools/` ở gốc repo (không bị commit).
- **Máy đang có người dùng.** Không chiếm chuột hay bàn phím, không đóng app của họ, đóng những gì mình mở.
- **Thư viện hoặc font mới** phải có giấy phép hợp với MIT và được ghi nguồn. `THIRD_PARTY_NOTICES.md` ở gốc repo: báo người dùng nội dung cần thêm.

Nếu máy có `CLAUDE.md` ở gốc repo thì đọc thêm. File đó chỉ nơi để ghi chú dự án (Ground Truths, Decisions, Handoffs); nội dung ở đó thắng file này khi mâu thuẫn.

## Tạo ảnh

- Dùng công cụ `image_gen` có sẵn trong Codex, qua tài khoản đang đăng nhập. **Không** dùng `OPENAI_API_KEY`, không chuyển sang CLI hay API trả phí khi lỗi. Lỗi thì báo người dùng.
- `image_gen` không mở SVG. Trước khi tạo, xem file PNG trong `references/` bằng `view_image` để nó nằm trong hội thoại, rồi nói rõ vai trò: "Image 1: character reference, keep the design unchanged".
- Ảnh sinh ra nằm trong `$CODEX_HOME/generated_images/`. Chép bản dùng được vào đúng đường dẫn ghi trong task. Không để repo trỏ tới thư mục kia.
- Đừng tin kích thước ảnh trả về. Đo lại, rồi cắt và thu bằng Pillow về đúng số px trong task.
- Không tạo chữ trong ảnh: chữ tiếng Việt hay sai dấu. Chữ thêm sau bằng HTML, SVG hoặc WPF.
- Không có logo, giao diện thật của PowerPoint, Figma, Blender, Canva, và không mô phỏng phong cách của họa sĩ hay nhân vật có bản quyền.
- Lưu prompt cuối cùng vào `design/prompts.md`: tên file, ảnh tham chiếu đã dùng, prompt.
- Trong app, mascot luôn là SVG. Ảnh tạo ra chỉ để tìm ý, làm minh họa và ảnh giới thiệu.

## Lệnh

```powershell
python design\mascots\build.py                  # ghi lại SVG mascot
tools\dev.ps1 test tests\Fuse.Overlay.Tests     # test module này
tools\dev.ps1 test Fuse.slnx                    # trước khi push code C#
```

Đổi SVG sang PNG trong suốt (máy không có ImageMagick hay Inkscape). Edge chạy ẩn, không đụng cửa sổ của người dùng. Dùng đường dẫn đầy đủ:

```powershell
& "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe" --headless=new --hide-scrollbars --force-prefers-reduced-motion --default-background-color=00000000 --user-data-dir="<repo>\.tools\tmp\edge" --window-size=1024,1024 --screenshot="<file ra>.png" "file:///<file vào>.svg"
```

## Khi xong một task

1. Tự xem lại ảnh hoặc giao diện bằng mắt, gồm cỡ thật 40 px nếu có mascot.
2. Đổi trạng thái task trong `TASKS.md`, ghi một dòng kết quả và điều chưa kiểm chứng.
3. Commit, push.
4. Báo người dùng bằng tiếng Việt, ngắn: có gì, xem ở đâu, cần họ quyết định gì.
