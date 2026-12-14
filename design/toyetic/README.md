# Tia / Toyetic — bản thử 01

Mở **index.html** trực tiếp bằng Edge hoặc Chrome. Đây là một HTML độc lập, gồm toàn bộ CSS, JavaScript và SVG; không tải font, không cần mạng hay máy chủ.

Có thể xem qua localhost để thao tác trong panel trình duyệt:

```powershell
node design/toyetic/preview.mjs
# http://127.0.0.1:8768
```

## Brief đã nhận, 2026-12-14

- Người dùng **chọn Tia**. Không chọn một trong ba UI cũ.
- Hướng mới: toyetic, bảng màu trắng cardboard / đen gang / cam neon.
- Ảnh 1–3: nhịp chữ lệch, mảng nhãn cắt, tương phản mạnh của menu.
- Ảnh 4: lấy đà, nén–giãn, bật nhảy, đàn hồi và chuyển động phụ trễ.
- Ảnh 5–7: cuốn sổ, tab giấy, phân tầng nội dung.
- Trợ lý phải gọn để designer còn diện tích nhìn bài. Chỉ bung phần cần dùng.

Ảnh tham chiếu chỉ dùng để hiểu ý; không chép ảnh, nhân vật, nhãn hiệu, chữ hay asset game vào sản phẩm. Hình học Tia lấy từ nguồn SVG hiện có của dự án; không tạo hay sửa ảnh raster.

## Diễn giải đang chờ người dùng xem

| Vai trò | Màu đề xuất | Cảm giác |
|---|---|---|
| Cardboard | `#F4F0E6` | Bìa giấy trắng ấm, khô, có hạt rất nhẹ |
| Cast iron | `#252421` | Gang đậm, hơi ấm; chữ, nét, nền menu |
| Neon orange | `#FF5C00` | Cam sáng, trực diện; điểm nhấn và hành động |

Tỷ lệ tham khảo trong UI: 70% giấy / 23% gang / 7% cam. Màu lõi Tia là sắc cam pha giấy. Tia giữ silhouette và dây ngòi cũ; các sắc màu được gắn vào palette để thử đồng bộ với UI. Đây chưa phải bản vẽ mascot hay màu thương hiệu được duyệt cuối.

Chữ gang trên giấy: **13.64:1**. Chữ gang trên cam: **5.01:1**. Các con số là hai cặp chữ chính ở palette mặc định, không phải tuyên bố toàn bộ UI đạt kiểm định WCAG. Khi đổi màu, tỷ lệ được tính lại ngay.

## Thử những gì

1. Bấm Tia để bung/thu menu. Kéo Tia sang góc khác; popup tự dịch để nằm trong vùng làm việc.
2. **Soi thiết kế**: phản hồi mẫu, chỉ lỗi trên poster, chuyển các tab nhìn kỹ / bố cục / màu.
3. **Thử bố cục**: chọn một trong ba cách sắp xếp → duyệt một lượt sửa → nhìn ba bước chạy → giữ hoặc hoàn tác cả lượt. Esc dừng giữa chừng, phần đã sửa vẫn hoàn tác được.
4. **Phác ý tưởng**: chọn chữ/hình/chân trang, kéo hoặc dùng mũi tên, xóa, ghi chú và hoàn tác. Đây là bản tham chiếu trên poster mẫu.
5. **Khoanh vùng** hoặc C: vòng hở hủy, vòng kín mở nhận xét, vùng lớn từ 60% diện tích khung mở board. Click không kéo mở ô gõ chữ.
6. **Bảng màu** trên thanh preview: đổi ba màu trực tiếp, xem logo/app icon, ghi điều muốn sửa, lưu cục bộ hoặc xuất JSON. Lưu không gửi lựa chọn đi đâu và không chốt thay người dùng.
7. **Tia & motion**: tám chuyển động, pause, chạy lại, tốc độ 0.25×–1.5×, kéo timeline, kiểm tra 32/40/64 px và giảm chuyển động. Thử lỗi và nút thử lại.
8. Nền sáng/tối và chế độ tập trung. Các điều khiển trên thanh preview là công cụ đánh giá, không thuộc UI thường trực của app.

Ở khung 1440 × 1000, menu mặc định chiếm khoảng 7% vùng làm việc; sổ bố cục khoảng 9%; thu gọn khoảng 1%. Số này ước tính bằng bounding box popup và vùng mascot, không bao gồm bóng đổ. Màn hình điện thoại chỉ phục vụ xem thử, không phải mục tiêu ứng dụng WPF.

## Motion

Không phải 3D hay spritesheet: SVG có thân và dây ngòi ở hai nhóm riêng; Web Animations API điều khiển phần thân, vị trí toàn nhân vật và dây ngòi với các mốc thời gian khác nhau. Giữ viewBox 96 × 96 cố định. Chuyển động hữu hạn trở về điểm neo, không tích lũy dịch chuyển. Khi nghỉ chỉ chuyển động nhẹ; không lặp nhảy liên tục trong vùng làm việc.

- Nhảy: 920 ms; nén ở 16%, đỉnh ở 50%, tiếp đất ở 73%, hồi dáng ở 100%.
- Bẹp/bật: 1.1 s; thân mềm xuống rồi lấy lại dáng.
- Vươn: 900 ms; xoay: 1.1 s; chỉ: 760 ms; bối rối: 1.2 s.
- Nghỉ: vòng 2.4 s; nghĩ: vòng 1.8 s, dây ngòi có chuyển động riêng.
- Theo `prefers-reduced-motion`; có công tắc thử trong HTML.

Đã xem các mốc của động tác nhảy và bố cục ở ảnh chụp. Các động tác còn lại được kiểm tra điều khiển/timeline tự động; độ tự nhiên của mọi chuyển động cần người dùng xem trực tiếp. Một số đường dây ngòi trong hình gốc còn chồng nét; chưa tuyên bố đây là bộ mascot hoàn thiện để đưa vào WPF.

## Kiểm tra và nguồn

```powershell
python design/toyetic/build.py
node --check design/toyetic/toyetic.js
node design/toyetic/qa.mjs
```

QA chạy Edge headless với profile riêng trong `.tools/tmp/`, không điều khiển trình duyệt của người dùng. Đã đạt **46 kiểm tra**: hỏi/gửi nội dung có ký tự HTML, luồng sửa/giữ/hoàn tác, Esc giữa lượt, board phím/xóa/hoàn tác/ghi chú, vòng hở/kín/lớn, tám chuyển động có lớp độc lập, pause/scrub, trở về điểm neo, giảm motion, đổi/lưu palette, kéo Tia, tránh mép, viewport 1440/1024/390 và không có exception trình duyệt. Log và ảnh tạo lại trong `qa/` (không commit).

Nguồn: `template.html`, `toyetic.css`, `toyetic.js`, `build.py`. `index.html` là artifact sinh ra; sửa nguồn rồi build lại. Build chỉ đọc `design/mascots/tia/*.svg`, không ghi đè mascot gốc. Font hệ thống, không có dependency hoặc font tải mới.

Giới hạn: phản hồi AI, nội dung giọng nói và kết nối app thật chưa được nối; bản này chỉ mô phỏng thao tác trên poster được dựng trong HTML. Chưa làm WPF, icon ICO, thông điệp tiếng Anh đầy đủ hoặc xuất ảnh AI. Chờ người dùng đánh giá palette, độ gọn và độ đàn hồi trước khi phát triển hướng này tiếp.
