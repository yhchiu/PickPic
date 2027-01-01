# 已知限制

[English](../en/limitations.md) | **繁體中文**

- **Wayland**：Wayland 不讓程式讀取其他視窗或攔截全域快速鍵，所以**捲動擷取**、**作用中視窗**與**全域快速鍵**只能在 X11 使用。在 Wayland 下請到桌面環境的快速鍵設定中，將快捷鍵指定給 `pickpic region`、`pickpic record`、`pickpic workflow "名稱"` 等命令。[在 Wayland 下錄影](recording.md#在-wayland-下錄影)一次只能錄一個螢幕，也無法把檔案拖進視窗，請改用選檔案的按鈕。
- **上傳**：上傳到 S3 的單一檔案上限為 5 GB。在 Wayland 下，上傳進度只顯示在主視窗中。
- **GNOME**：GNOME 預設沒有系統匣，需安裝 AppIndicator 擴充功能；沒有系統匣時，關閉視窗就會結束程式（正在上傳的話，會等傳完才結束）。
- **文字辨識（OCR）**：在 32 位元版本，或不支援 AVX2 的處理器（多為 2013 年以前的機型）上，辨識需要兩到三倍的時間。
- **Windows 7 上的 MP4 錄影**：第三方 `ffmpeg.exe` 編譯版通常以 Windows 10 以上為準，在 Windows 7 上至少需先安裝通用 C 執行階段更新（KB2999226），且不保證能運作。內建的 GIF 錄影不需 `ffmpeg`，在 Windows 7 上可直接使用。
- **與 ShareX 的功能對照**：差異與進度列在 [docs/plans/20261222_sharex-parity/spec.md](../plans/20261222_sharex-parity/spec.md)。
