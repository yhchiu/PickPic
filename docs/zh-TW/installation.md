# 安裝

[English](../en/installation.md) | **繁體中文**

建議直接從 GitHub 的[最新版本（Releases）](https://github.com/yhchiu/PickPic/releases/latest)下載安裝檔。如果想自行從原始碼編譯，請參見[自行編譯](building.md)。

## 選擇安裝檔

每個版本皆同時提供安裝檔與免安裝壓縮檔，並分完整版與 lite 版。程式完全相同，差別只在有沒有附上[文字辨識](text-recognition.md)所需的模型。

| 系統 | 安裝檔 | 免安裝完整版（約 35～39 MB） | 免安裝 lite 版（約 9～13 MB） |
|---|---|---|---|
| Windows（64 位元） | `pickpic-<版本>-windows-x64-setup.exe` | `pickpic-<版本>-windows-x64.zip` | `pickpic-<版本>-windows-x64-lite.zip` |
| Windows（32 位元） | `pickpic-<版本>-windows-x86-setup.exe` | `pickpic-<版本>-windows-x86.zip` | `pickpic-<版本>-windows-x86-lite.zip` |
| Debian、Ubuntu | `pickpic_<版本>_amd64.deb`（可選加裝 `pickpic-ocr-models_<版本>_all.deb`） | — | — |
| 其他 Linux | — | `pickpic-<版本>-linux-x86_64.tar.gz` | `pickpic-<版本>-linux-x86_64-lite.tar.gz` |

Release 頁面中的 `SHA256SUMS` 列出所有檔案的 SHA-256 雜湊值。可以用 `sha256sum -c SHA256SUMS --ignore-missing` 核對，或直接用 PickPic 內建的「檔案雜湊」小工具驗證。

### 系統需求

| 系統 | 最低版本 | 架構 |
|---|---|---|
| Windows | Windows 7 SP1（不需額外安裝更新或顯示卡驅動程式） | x64、x86 |
| Linux | Debian 10，或其他 glibc 2.28 以上的發行版 | x64 |

## Windows

- **安裝檔（`-setup.exe`）**：執行 `pickpic-<版本>-windows-x64-setup.exe`（32 位元 Windows 請用 `-x86-setup.exe`）。安裝過程中可勾選是否安裝離線 OCR 模型與桌面捷徑；設定與截圖存放在使用者設定檔。
- **免安裝版（`.zip`）**：解壓縮 zip 後執行 `pickpic.exe` 即可，不需安裝任何執行環境。設定與截圖預設放在同一個資料夾；若想改放在使用者設定檔，刪除 `pickpic.exe` 旁邊名為 `portable` 的檔案即可。

## Debian、Ubuntu

```sh
sudo apt install ./pickpic_<版本>_amd64.deb ./pickpic-ocr-models_<版本>_all.deb
```

不需要文字辨識的話，只裝第一個套件即可。安裝後 PickPic 會出現在應用程式選單中。

從 0.6.0 升級時請兩個一起裝：0.6.0 的模型包在程式的套件裡，只升級程式就不能辨識文字了。從 0.6.1 以後的版本升級時只裝程式即可，模型沒有改變。

## 其他 Linux

解壓縮 tar.gz 後執行 `pickpic`。壓縮檔內附有 `pickpic.desktop` 與 `pickpic.png`，可用來加入應用程式選單。

## 之後才想補裝模型

- Windows 與 tar.gz：解壓縮 `pickpic-<版本>-models.zip`，把裡面的 `models` 資料夾放到程式旁邊。
- Debian、Ubuntu：安裝 `pickpic-ocr-models_<版本>_all.deb`。

不必重新啟動 PickPic。不想要了，刪除 `models` 資料夾或移除套件即可。

## 選用外部程式與套件

| 用途 | 安裝方式 |
|---|---|
| MP4 錄影 | **Debian、Ubuntu**：`sudo apt install ffmpeg`。**Windows**：下載 [gyan.dev 的 essentials 版](https://www.gyan.dev/ffmpeg/builds/)，把 `ffmpeg.exe` 放到 `pickpic.exe` 旁邊。這個版本以 Windows 10 為準，在 Windows 7 上至少要先安裝通用 C 執行階段更新（KB2999226），而且不保證能用。 |
| Linux 錄製聲音 | PulseAudio 或 PipeWire（套件 `libpulse0`，多數桌面環境已內建） |
| Wayland 錄影 | PipeWire 0.3 以上 |
| Linux 列印 | `cups-client`，裝有印表機的桌面通常已經內建 |
| GNOME 系統匣 | 安裝 AppIndicator 擴充功能 |

## 設定與截圖位置

| 情況 | 設定 | 歷史紀錄與記錄檔 | 圖片 |
|---|---|---|---|
| Windows 免安裝 zip | `pickpic.exe` 旁的 `config` | `pickpic.exe` 旁的 `data` | `pickpic.exe` 旁的 `Screenshots` |
| Windows 安裝檔（或刪除 `portable` 後） | `%APPDATA%\pickpic` | `%LOCALAPPDATA%\pickpic` | `Pictures\PickPic` |
| Linux | `~/.config/pickpic` | `~/.local/share/pickpic` | `~/Pictures/PickPic` |

截圖儲存資料夾可在「儲存」頁更改。

## 移除

- **Windows 安裝檔**：從 Windows「設定」／「控制台」解除安裝，或執行安裝目錄內的 `uninstall.exe`。
- **Windows zip 與 Linux tar.gz**：刪除解壓縮的資料夾即可；若要一併清除設定與歷史紀錄，再刪除上表對應的資料夾。
- **Debian、Ubuntu**：`sudo apt remove pickpic pickpic-ocr-models`。
