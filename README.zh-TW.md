# PickPic

[English](README.md) | **繁體中文**

跨平台螢幕擷取工具，以 Rust 寫成，功能對標 ShareX。不需安裝執行環境，解壓縮即可使用。

| 系統 | 最低版本 | 架構 |
|---|---|---|
| Windows | Windows 7 SP1（不需額外安裝更新或顯示卡驅動程式） | x64、x86 |
| Linux | Debian 10，或其他 glibc 2.28 以上的發行版 | x64 |

![主視窗](docs/images/zh-TW/main.png)

## 特色

- **擷取畫面**：區域（自動偵測視窗與裡面的按鈕和面板、放大鏡、一次選取多個區域）、全螢幕、目前螢幕、作用中視窗、重複上次區域、捲動長截圖、釘選區域，並可設定延遲與是否包含游標。
- **標註與編輯器**：選取時就能直接畫，或在編輯器中慢慢修。內建矩形、橢圓、29 種幾何圖形、35 種圖章、可改字文字章、自訂圖片圖章、直線、箭頭、手繪、螢光筆、文字、步驟編號、模糊、馬賽克、智慧橡皮擦、放大鏡、聚光燈、裁切、剪掉中段與插入圖片，全部支援復原與重做並可隨時調整。
- **圖片效果**：文字與圖片浮水印、邊框、陰影、圓角、撕紙邊緣、旋轉、色彩調整、縮放與限制大小。可設為擷取後自動套用、在編輯器針對單張微調，或一次批次套用到多個檔案。
- **螢幕錄影**：內建 GIF，搭配 `ffmpeg` 可錄製 MP4，支援電腦聲音與麥克風、暫停、倒數、時間上限，以及 Wayland 環境。
- **離線文字辨識（OCR）**：框選畫面即可在本機辨識並複製中文、英文、日文與拉丁字母文字，無需網路，也能一鍵送往翻譯或搜尋。
- **彈性存檔與分享**：PNG、JPEG、WebP、BMP、過大自動轉存 JPEG、另存縮圖、複製圖片／檔案／路徑、多頁預覽列印，並支援上傳至 SFTP／FTPS／FTP／S3、Imgur 與 ShareX 自訂上傳器（`.sxcu`），可設定上傳前詢問並顯示可取消的進度面板。
- **自動化與小工具**：可自訂快速鍵與規則的工作流程、外部程式串接、螢幕尺規、螢幕取色、QR Code 掃描與產生、檔案雜湊、合併與分割圖片、定時自動擷取，以及完整的命令列介面。
- **多國語言與主題**：提供英文、繁體中文、簡體中文、日文與韓文介面，以及深色與淺色主題。

## 安裝

建議直接從 [GitHub Releases](https://github.com/yhchiu/PickPic/releases/latest) 下載對應系統的安裝檔或免安裝版。

| 系統 | 安裝檔 | 免安裝完整版（約 35～39 MB） | 免安裝 lite 版（約 9～13 MB） |
|---|---|---|---|
| Windows（x64／x86） | `pickpic-<版本>-windows-x64-setup.exe`、`…-x86-setup.exe` | `pickpic-<版本>-windows-x64.zip`、`…-x86.zip` | `pickpic-<版本>-windows-x64-lite.zip`、`…-x86-lite.zip` |
| Debian、Ubuntu | `pickpic_<版本>_amd64.deb` + `pickpic-ocr-models_<版本>_all.deb` | — | — |
| 其他 Linux | — | `pickpic-<版本>-linux-x86_64.tar.gz` | `pickpic-<版本>-linux-x86_64-lite.tar.gz` |

完整版與 lite 版執行檔完全相同，lite 版僅省略離線文字辨識模型（Windows 安裝檔可在安裝時自行勾選是否安裝模型）。

- **Windows**：執行 `-setup.exe` 安裝，或解壓縮 `.zip` 後直接執行 `pickpic.exe`（預設可攜模式）。
- **Debian、Ubuntu**：`sudo apt install ./pickpic_<版本>_amd64.deb ./pickpic-ocr-models_<版本>_all.deb`
- **其他 Linux**：解壓縮 `.tar.gz` 後執行 `pickpic`。

升級注意事項、事後補裝模型、安裝 `ffmpeg` 等選用工具與資料夾位置，請見[安裝指南](docs/zh-TW/installation.md)。想自行從原始碼編譯的使用者，請參見[自行編譯](docs/zh-TW/building.md)。

## 使用方法

PickPic 會常駐於系統匣，透過全域快速鍵或主視窗按鈕即可開始擷取：

| 快速鍵 | 動作 |
|---|---|
| `Ctrl+PrintScreen` | 擷取區域 |
| `PrintScreen` | 擷取全螢幕 |
| `Alt+PrintScreen` | 擷取作用中視窗 |
| `Shift+PrintScreen` | 開始或停止錄影 |

拖曳即可選取區域，或直接點擊游標下亮起的按鈕、面板或視窗；按 `A` 可在選取後立刻標註，按 `Enter` 完成、`Esc` 取消。可在「擷取之後」自由勾選存檔、複製、開啟編輯器、列印、文字辨識或上傳。

![選取時直接標註](docs/images/zh-TW/annotate.png)

![編輯器](docs/images/zh-TW/editor.png)

### 詳細文件

| 分類 | 文件 |
|---|---|
| 安裝與環境 | [安裝指南](docs/zh-TW/installation.md) · [已知限制](docs/zh-TW/limitations.md) |
| 擷取與編輯 | [擷取畫面](docs/zh-TW/capturing.md) · [標註與編輯器](docs/zh-TW/annotating.md) · [圖片效果](docs/zh-TW/image-effects.md) |
| 輸出與分享 | [存檔與複製](docs/zh-TW/saving.md) · [列印](docs/zh-TW/printing.md) · [上傳](docs/zh-TW/uploading.md) |
| 錄影與辨識 | [螢幕錄影](docs/zh-TW/recording.md) · [文字辨識（OCR）](docs/zh-TW/text-recognition.md) |
| 自動化與工具 | [工作流程與外部程式](docs/zh-TW/workflows.md) · [小工具](docs/zh-TW/tools.md) · [命令列](docs/zh-TW/command-line.md) |
| 開發相關 | [自行編譯](docs/zh-TW/building.md) · [開發與測試](docs/zh-TW/development.md) · [授權與第三方元件](docs/zh-TW/licenses.md) |

## 授權

Copyright (C) Yu-Hsiung Chiu

PickPic 是自由軟體，依 [GNU 通用公共授權條款第 3 版](LICENSE)（`GPL-3.0-only`）發布，不提供任何擔保。第三方函式庫與模型授權請見[授權與第三方元件](docs/zh-TW/licenses.md)。
