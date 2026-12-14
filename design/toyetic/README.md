# Giao diện Fuse: bản chuẩn toyetic

Mở `index.html` bằng Edge hoặc Chrome. Một file độc lập, không cần mạng. Màu và hình thức đã được duyệt ngày 2026-12-14. Quy tắc giao diện nằm ở `design/AGENTS.md`.

Ảnh tham chiếu chỉ dùng để hiểu ý; không chép nhân vật, nhãn hiệu hay asset nào vào sản phẩm.

## Luồng

1. Bấm Tia hoặc kéo Tia sang chỗ khác. Menu: Đặt câu hỏi, Nhận xét thiết kế, Khoanh vùng (C).
2. Nhận xét thiết kế có ba tab: Lỗi (đánh số trên bài), Bố cục, Màu (bấm để chép mã).
3. "Sửa 2 lỗi" hoặc "Áp dụng" chạy ngay. Esc dừng, Hoàn tác trả lại cả lượt.
4. Khoanh từ 60% khung trở lên mở bản nháp: kéo vật thể, Delete để xóa, thêm ghi chú. Vòng chưa khép thì hủy.

Ba nút trên thanh đầu trang (Màu, Chuyển động, Nền tối) là công cụ xem thử, không thuộc app.

## Motion

Không phải 3D hay spritesheet: SVG có thân và dây ngòi ở hai nhóm riêng; Web Animations API điều khiển phần thân, vị trí toàn nhân vật và dây ngòi với các mốc thời gian khác nhau. Giữ viewBox 96 × 96 cố định. Chuyển động hữu hạn trở về điểm neo, không tích lũy dịch chuyển. Khi nghỉ chỉ chuyển động nhẹ; không lặp nhảy liên tục trong vùng làm việc.

- Nhảy: 920 ms; nén ở 16%, đỉnh ở 50%, tiếp đất ở 73%, hồi dáng ở 100%.
- Bẹp/bật: 1.1 s; thân mềm xuống rồi lấy lại dáng.
- Vươn: 900 ms; xoay: 1.1 s; chỉ: 760 ms; bối rối: 1.2 s.
- Nghỉ: vòng 2.4 s; nghĩ: vòng 1.8 s, dây ngòi có chuyển động riêng.
- Theo `prefers-reduced-motion`; có công tắc thử trong HTML.

## Sửa và kiểm tra

Sửa `template.html`, `toyetic.css`, `toyetic.js`; `index.html` do `build.py` tạo ra.

```powershell
python design/toyetic/build.py
node design/toyetic/qa.mjs
```

QA chạy Edge ẩn với profile riêng: 103 kiểm tra đạt, gồm các luồng trên, độ lệch tay (trung bình 5%, cao nhất 7,6%), mỗi panel không quá hai hành động, không che Tia ở sáu vị trí, và ba cỡ khung. Ảnh ghi vào `qa/`, không commit.

Phản hồi trong bản này là dữ liệu mẫu, chưa nối AI hay app thật. Chưa có tiếng Anh.
