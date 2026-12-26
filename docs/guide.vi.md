# Hey Fuse: hướng dẫn sử dụng (tiếng Việt)

> Hướng dẫn này dành cho bản 0.5 và bản đầy đủ. Fuse 1.0 chỉ có Adjust page, xem [README](../README.md).

Trạng thái: đang phát triển sớm. Fuse chạy từ đầu đến cuối, nhưng phần lớn mới thử trên file mẫu. Xem mục "Chưa thử" ở cuối.

## Lần đầu mở
1. Mở Fuse. Fuse hỏi ngôn ngữ (Tiếng Việt hoặc English). Đổi được sau trong Cài đặt.
2. Fuse nằm ở khay, biểu tượng cạnh đồng hồ. Bấm chuột phải để mở Cài đặt, Nối với Figma, Nối với Blender hoặc Thoát Fuse. Bấm đúp mở Cài đặt.
3. Fuse cần Claude Code, đã cài và đã đăng nhập. Ảnh cần app Codex, đăng nhập bằng tài khoản ChatGPT. Fuse không dùng OpenAI API key.

## Gọi Fuse
- **Giữ Ctrl, rồi Win, rồi Alt**, đúng thứ tự. Giữ cả ba. Con trỏ sáng lên khi đang giữ. Thả ra là kết thúc.
- Hoặc **giữ phím Menu**. Nhấn nhanh phím Menu vẫn mở menu chuột phải thường.
- Khi đang giữ phím:
  - **Nói** để hỏi. Cần bật giọng nói trong Cài đặt.
  - **Khoanh vùng** bằng chuột trái. Bạn nhận gợi ý bảng màu, bố cục và lỗi thiết kế được đánh dấu. Vòng không khép kín thì hủy.
  - Khoanh từ khoảng 60% màn hình để mở **bảng tham khảo**: di chuyển, cắt, xóa, vẽ và ghi chú trên bản chụp đứng yên, rồi bấm "Dùng bản này". Fuse lập kế hoạch sửa file cho giống bản đó.
- Chuột trái khi đang giữ phím chỉ vẽ. Nó không bấm vào app bên dưới.
- Giữ rồi thả mà không khoanh, một ô gõ chữ nhỏ hiện cạnh con trỏ. Gõ câu hỏi ở đó. Hỏi cách làm một việc, như "chỉ mình cách thêm bóng đổ", thì Fuse chỉ từng bước trên màn hình.
- Fuse không nghe "Hey Fuse" nếu chưa bật giọng nói.

## Menu
Ba mục, cũng chọn được bằng phím 1, 2, 3 và mũi tên rồi Enter:
- **Adjust page** (1): trang web hay cửa sổ ở trước thành từng phần để kéo, đổi cỡ, đổi màu, ghi chú, rồi chép sang AI khác.
- **Ask** (2): gõ câu hỏi, hoặc chọn lệnh: nhận xét cửa sổ, khoanh vùng, làm trang mới.
- **Terminology** (3): 100 thuật ngữ UI, UX và chuyển động, mỗi mục có một clip minh họa.

## Sửa file
- Với PowerPoint, Blender và Figma, Fuse đọc file đang mở, liệt kê từng bước định làm và chờ bạn duyệt một lần cho cả lượt.
- Sau khi nhận xét, nút **"Sửa N lỗi"** đã là lời duyệt nên Fuse sửa ngay. Fuse vẫn hỏi nếu file đã đổi từ lúc nhận xét, hoặc phải xóa, thêm slide, sang slide khác hay đổi bố cục slide.
- Fuse sửa từng bước. **Esc** dừng. Nút **Hoàn tác** một lần đảo lại cả lượt.
- Hoàn tác bị từ chối nếu bạn sửa file sau Fuse. Khi đó tự bấm Ctrl+Z.
- Canva chưa được hỗ trợ.

### PowerPoint
Sửa trực tiếp bài đang mở. Không hỗ trợ WPS. Không sửa được chữ trong biểu đồ và SmartArt, không tô màu cả bảng hay cả nhóm.

### Blender
Sửa cảnh đang mở ở Object Mode qua add-on Fuse Bridge. Fuse từ chối đối tượng có animation, đối tượng lấy từ file khác, và vật liệu có texture hoặc node riêng. Giữ một cửa sổ Blender đang mở.

### Figma
Chạy qua plugin Fuse Bridge trong **app Figma trên máy** (bản trình duyệt không thêm được plugin):
1. Bấm chuột phải biểu tượng Fuse cạnh đồng hồ, chọn **Nối với Figma**. Fuse ghi file plugin và mở thư mục.
2. Trong Figma (app máy), mở file thiết kế. Bấm chuột phải vào vùng vẽ, chọn Plugins > Development > Import plugin from manifest, dán đường dẫn Fuse hiện ra.
3. Bấm chuột phải lần nữa, chạy **Fuse Bridge**. Nhập mã Figma lấy từ chuột phải biểu tượng Fuse > Sao chép mã nối Figma. Chỉ cần làm một lần.
4. Giữ cửa sổ Fuse Bridge mở khi Fuse đang sửa. Fuse từ chối layer bị khóa, layer ở trang khác, thiếu font, và đặt vị trí trong auto layout.

### Add-on Blender
Bấm chuột phải biểu tượng Fuse, chọn **Nối với Blender**. Fuse cài add-on vào Blender 5.0 trở lên mới nhất trên máy và bật lên. Lúc này Blender phải đóng. Nếu lỗi, Fuse hiện đường dẫn file zip và các bước cài tay (Edit > Preferences > Add-ons > Install from Disk).

## Ảnh
Ảnh do app Codex tạo, đăng nhập bằng ChatGPT. Mỗi ảnh mất khoảng 30 đến 60 giây. Có thể hủy khi đang chạy. Fuse hiện ảnh; bạn giữ, thử lại hoặc bỏ. Ảnh giữ lại được lưu trong thư mục ảnh chụp, mục `Generated`. Ảnh bạn thả vào (PNG hoặc JPEG dưới 50 MB) có thể được chèn theo kế hoạch.

## Pinterest
Fuse chỉ mở trang tìm Pinterest sau khi bạn duyệt đúng từ khóa nó hiện ra. Bạn khoanh các pin thích; Fuse không quét hay tải hàng loạt từ Pinterest.

## Giọng nói
Bật trong Cài đặt. Fuse tải khoảng 890 MB model giọng (Whisper để nhận dạng, Supertonic để đọc) và kiểm tra SHA-256. Nhận dạng chạy trên máy bạn. Giữ phím để ngắt khi Fuse đang đọc.

## Cài đặt
Ngôn ngữ, giọng nói, phím Menu, khởi động cùng Windows, lưu ảnh chụp (mặc định tắt), và thư mục ảnh chụp.

## Dữ liệu rời khỏi máy
- **Claude Code** (tài khoản bạn đã đăng nhập) nhận câu bạn gõ hoặc nói, file bạn thả vào, và ảnh màn hình. Khi nhận xét một vùng, Fuse chỉ gửi vùng đó. Khi hỏi hoặc nhờ sửa, Fuse gửi **cả màn hình bạn đang trỏ vào**, kèm tên các nút và chữ trong cửa sổ. Khi nhờ sửa, Fuse gửi cả nội dung slide, trang Figma hoặc cảnh Blender đang mở.
- **Tìm web** của Claude: Fuse hiện câu cần tìm và chờ bạn duyệt. Bạn cũng có thể cho phép tìm suốt cuộc trò chuyện. Khi trong cuộc trò chuyện đã có file bạn thả vào, Fuse từ chối tìm web.
- **Codex** (ảnh): nhận câu lệnh, ảnh bạn thả vào, và ảnh màn hình nếu bạn nhờ vẽ dựa trên thứ đang hiện.
- **Pinterest**: chỉ từ khóa bạn đã duyệt, khi mở trang.
- Nhận dạng và đọc giọng chạy trên máy bạn.
- Fuse không giữ ảnh chụp trừ khi bạn bật "lưu ảnh chụp".

## File lưu ở đâu
- Cài đặt: `%APPDATA%\Fuse\settings.json`
- Nhật ký: `%LOCALAPPDATA%\Fuse\log.txt`
- File plugin Figma: `%LOCALAPPDATA%\Fuse\plugins\figma`. Mã Figma: `%LOCALAPPDATA%\Fuse\figma-code.txt`
- Zip add-on Blender: `%LOCALAPPDATA%\Fuse\plugins\fuse_bridge.zip`
- Model giọng: thư mục `models` cạnh Fuse.exe (hoặc biến `FUSE_VOICE_MODELS`)
- Ảnh chụp và ảnh tạo giữ lại: thư mục Pictures, `Fuse` (hoặc thư mục đặt trong Cài đặt)

## Lỗi thường gặp
- **Không tìm thấy Claude Code, hoặc báo chưa đăng nhập:** cài Claude Code, đăng nhập, rồi thử lại. Bản cài bằng npm (`claude.cmd`) không được nhận.
- **Không tìm thấy Codex:** cài app Codex và đăng nhập ChatGPT.
- **Plugin Figma không nối được:** kiểm tra cửa sổ Fuse Bridge đang mở, mã đúng, và file đang mở trong app máy. Nếu cổng 47811 bị chiếm, Fuse báo.
- **Không cài được add-on Blender:** đóng Blender, bấm Nối với Blender lại, hoặc cài file zip bằng tay.
- **Hoàn tác bị từ chối:** bạn đã sửa file sau Fuse. Tự hoàn tác.
- **Giữ phím không có gì xảy ra:** kiểm tra đúng thứ tự phím, hoặc bật tùy chọn phím Menu.
- **Ảnh lâu:** bình thường; nhấn Esc để hủy.

## Chưa thử
- Micro và loa: nhận "Hey Fuse" và ngắt lời mới thử với giọng tổng hợp.
- Figma: plugin mới thử với bản giả lập, chưa thử trong Figma thật. Bản trình duyệt chưa kỳ vọng chạy được.
- PowerPoint: file trên OneDrive có AutoSave, Protected View và nhiều bài mở cùng lúc chưa thử.
- Blender dưới 5.2, bản Steam hay Store, cảnh lớn chưa thử.
- Ảnh qua Codex: mới thử một hoặc hai ảnh tham khảo.
- Canva: chưa hỗ trợ.
