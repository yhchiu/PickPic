# 與 ShareX 的功能對照

比對對象是 ShareX v22.5.0（2026-11-26）的原始碼與說明文件，最近一次盤點為 2026-12-23。

## 已完成

| ShareX 功能 | 狀態 |
|---|---|
| 區域、視窗、螢幕、上次區域擷取 | 完成 |
| 捲動擷取 | 完成（X11、Windows） |
| GIF、MP4 錄影 | 完成（X11、Windows；Wayland：0.11.0，[03](issues/03-wayland-recording.md)） |
| 標註編輯器、圖形、圖章 | 完成 |
| 擷取後動作、檔名樣式、歷史紀錄 | 完成 |
| Imgur、自訂上傳器 | 完成 |
| 螢幕取色、QR 掃描、釘選 | 完成 |
| 每個快速鍵各自的設定、外部程式 | 完成（0.3.0，[07](issues/07-workflows.md)） |
| 錄影的聲音、暫停、倒數、固定時長 | 完成（0.4.0，[08](issues/08-recording-sound-and-pause.md)） |
| 選取時直接標註、選取多個區域、編輯器其餘工具 | 完成（0.5.0，[09](issues/09-annotate-and-edit.md)） |
| 文字辨識（OCR），與 ShareX 使用相同的模型 | 完成（0.6.0，[02](issues/02-ocr.md)） |
| 浮水印與圖片效果、自訂圖章 | 完成（0.7.0，[05](issues/05-image-effects.md)） |
| 尺規、產生 QR Code、檔案雜湊、定時自動擷取 | 完成（0.8.0，[06](issues/06-small-tools.md)） |
| FTP、FTPS、SFTP、S3 相容儲存 | 完成（0.9.0，[04](issues/04-more-destinations.md)） |
| 上傳進度與取消 | 完成（0.10.0，[10](issues/10-upload-progress-and-cancel.md)） |

## 待辦，依建議順序

| 順序 | 項目 | 說明 |
|---|---|---|
| 1 | 補齊圖片效果、標註、文字辨識與小工具 | [11](issues/11-finishing-touches.md) |
| 2 | 在實機上驗證，其他項目都完成後一次做完 | [01](issues/01-verify-on-real-machines.md) |

實機驗證之後再考慮 1.0：連線與保存密碼最需要實際使用來驗證。

## 不做

相片編輯器、像素編輯器、網路監看、螢幕測試、影片播放器、無邊框視窗：偏離螢幕擷取，維護成本高。
