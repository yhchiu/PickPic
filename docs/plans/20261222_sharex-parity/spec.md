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
| 圓角、旋轉、色彩調整、撕紙邊緣、效果預覽與一次套用到多個檔案、步驟的起始編號、把文字送去翻譯或搜尋、略過沒有變化的畫面、尺規偵測邊緣 | 完成（0.12.0，[11](issues/11-finishing-touches.md)） |
| 偵測視窗裡的按鈕與面板 | 完成（0.13.0，[12](issues/12-parts-of-windows.md)） |
| 上傳文字與剪貼簿內容 | 完成（0.13.0，[13](issues/13-upload-clipboard.md)） |
| 合併圖片 | 完成（0.13.0，[14](issues/14-combine-pictures.md)） |
| 在編輯器裡調整效果參數 | 完成（0.13.0，[15](issues/15-adjust-effects-in-the-editor.md)） |
| 檔案過大時自動改存 JPEG | 完成（0.14.0，[16](issues/16-jpeg-when-large.md)） |
| 分割圖片 | 完成（0.14.0，[17](issues/17-split-pictures.md)） |
| 另存縮圖 | 完成（0.14.0，[18](issues/18-thumbnails.md)） |
| 列印 | 完成（0.14.0，[19](issues/19-print.md)） |

## 待辦

| 順序 | 項目 | 說明 |
|---|---|---|
| 1 | 複製檔案本身（0.15.0） | [20](issues/20-copy-the-file.md) |
| 2 | 上傳前詢問（0.15.0） | [21](issues/21-ask-before-uploading.md) |
| 3 | 在實機上驗證，其他項目都完成後一次做完 | [01](issues/01-verify-on-real-machines.md) |

實機驗證之後再考慮 1.0：連線與保存密碼最需要實際使用來驗證。

## 還沒做，也沒有排入

各張 ticket 的「未做」列出當時保留的部分。下面是 ShareX 有、但沒有 ticket 的功能。

| 類別 | 項目 |
|---|---|
| 擷取 | 保留視窗的透明與陰影、HDR 校正 |
| 錄影 | 攝影機疊加、WebP 與 APNG 格式 |
| 編輯器 | 仿製工具、更多圖片效果（ShareX 約 200 種） |
| 擷取後動作 | 擷取後的快速選單、另存新檔、在資料夾中顯示、刪除本機檔案（ShareX 共 23 種） |
| 上傳 | 短網址、分享到社群 |
| 工具 | 影片剪輯等 |
| 其他 | 更多檔名代碼、中英文以外的介面語言 |

## 不做

相片編輯器、像素編輯器、網路監看、螢幕測試、影片播放器、無邊框視窗：偏離螢幕擷取，維護成本高。
