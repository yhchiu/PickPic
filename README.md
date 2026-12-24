# PickPic

跨平台螢幕擷取工具，用 Rust 寫成，功能對標 ShareX。不需安裝執行環境，解壓縮就能用。

| 系統 | 最低版本 | 架構 |
|---|---|---|
| Windows | Windows 7 SP1（不需額外安裝更新或顯示卡驅動程式） | x64、x86 |
| Linux | Debian 10，或其他 glibc 2.28 以上的發行版 | x64 |

![主視窗](docs/images/main.png)
![選取時直接標註](docs/images/annotate.png)
![編輯器](docs/images/editor.png)
![圖片效果](docs/images/effects.png)
![小工具](docs/images/tools.png)

## 功能

- **擷取**：區域（可自動偵測視窗、有放大鏡，可一次選多個）、全螢幕、目前螢幕、作用中視窗、重複上次區域、捲動長截圖，可設定延遲與是否包含游標
- **標註**：選取區域時就能直接畫，也可以在編輯器裡慢慢修。有矩形、橢圓、直線、箭頭、手繪、螢光筆、文字、步驟編號、模糊、馬賽克、智慧橡皮擦、放大鏡、聚光燈，可復原與重做，加上後仍可移動與調整
- **編輯器**：另有裁切、剪掉中段、插入圖片（選檔案、貼上或拖放）
- **圖形與圖章**：29 種幾何圖形（多邊形、星形、箭號、對話框等，可設定填滿色並在裡面寫字）、35 種圖章（打勾、警告、手指、表情等）、可改字的文字章，也能用自己的圖片當圖章
- **圖片效果**：文字或圖片浮水印、邊框、陰影、縮放與限制大小。存成一組就能在擷取後自動套用，設定時有預覽
- **錄影**：GIF（內建），或 MP4（需要 [ffmpeg](#錄影)）。MP4 可錄下電腦播放的聲音與麥克風；可暫停、倒數，或錄滿指定時間自動停止。[Wayland 下也能錄](#在-wayland-下錄影)
- **文字辨識（OCR）**：框選畫面就能複製裡面的文字，支援中文、英文、日文等，不必選擇語言。完全在本機處理，不需要網路
- **擷取後動作**：存檔、複製圖片或路徑、開啟編輯器、釘選在螢幕上、辨識文字、上傳、通知
- **工作流程**：每個工作流程有自己的快速鍵，擷取後動作、圖片效果、存檔位置、檔名、格式、錄影與上傳目的地都能各自設定
- **外部程式**：存檔後自動交給其他程式處理，例如壓縮或轉檔
- **上傳**：[自己的伺服器](#上傳到自己的伺服器)（SFTP、FTP、S3 相容儲存）、Imgur，或匯入 ShareX 自訂上傳器（`.sxcu`）。[顯示進度，隨時可取消](#上傳進度與取消)，完成後自動複製連結。預設不上傳，選定目的地後才會送出
- **小工具**：螢幕尺規、螢幕取色、掃描與產生 QR Code、檔案雜湊、定時自動擷取
- **其他**：歷史紀錄、全域快速鍵、系統匣、檔名樣式（與 ShareX 相同的 `%y`、`%mo` 等代碼）
- **圖片格式**：PNG、JPEG、WebP、BMP。JPEG 可設定品質、色彩細節（4:4:4／4:2:2／4:2:0）與漸進式；WebP 可選無損或有損並設定品質
- 介面有繁體中文與英文、深色與淺色
- 檔名、資料夾與歷史紀錄的時間預設跟隨系統時區，也可在「一般」頁指定時區（例如 `Asia/Taipei` 或 `UTC+8`）

## 安裝

安裝檔分成完整版與 lite 版。程式完全相同，差別只在有沒有附上辨識文字要用的模型；其他功能都一樣。

| 系統 | 完整版（約 35～39 MB） | lite 版（約 9～13 MB） |
|---|---|---|
| Windows | `pickpic-0.11.0-windows-x64.zip`、`…-x86.zip` | `pickpic-0.11.0-windows-x64-lite.zip`、`…-x86-lite.zip` |
| Debian、Ubuntu | `pickpic_0.11.0_amd64.deb` 加上 `pickpic-ocr-models_0.11.0_all.deb` | 只裝 `pickpic_0.11.0_amd64.deb` |
| 其他 Linux | `pickpic-0.11.0-linux-x86_64.tar.gz` | `pickpic-0.11.0-linux-x86_64-lite.tar.gz` |

**Windows**：解壓縮 zip 後執行 `pickpic.exe`。設定與圖片預設放在同一個資料夾；刪除其中名為 `portable` 的檔案，就會改放在使用者設定檔。

**Debian、Ubuntu**

```sh
sudo apt install ./pickpic_0.11.0_amd64.deb ./pickpic-ocr-models_0.11.0_all.deb
```

從 0.6.0 升級時請兩個一起裝：0.6.0 的模型包在程式的套件裡，只升級程式就不能辨識文字了。從 0.6.1 以後的版本升級時只裝程式即可，模型沒有改變。

**之後才想補裝模型**

- Windows 與 tar.gz：解壓縮 `pickpic-0.11.0-models.zip`，把裡面的 `models` 資料夾放到程式旁邊。
- Debian、Ubuntu：安裝 `pickpic-ocr-models_0.11.0_all.deb`。

不必重新啟動 PickPic。不想要了，刪除 `models` 資料夾或移除套件即可。

## 使用

| 快速鍵 | 動作 |
|---|---|
| `Ctrl+PrintScreen` | 擷取區域 |
| `PrintScreen` | 擷取全螢幕 |
| `Alt+PrintScreen` | 擷取作用中視窗 |
| `Shift+PrintScreen` | 開始或停止錄影 |

### 選取區域

拖曳選取，或點一下選取視窗。

| 按鍵 | 作用 |
|---|---|
| `A` | 選取後先不完成，出現工具列可直接標註；再按一次恢復 |
| `Ctrl`＋拖曳 | 加選另一個區域。所有區域存成一張圖，中間透明（JPEG 為白色） |
| 方向鍵 | 微調，加 `Ctrl` 一次 10 像素，加 `Shift` 改變大小 |
| `M` | 開關放大鏡 |
| `Enter`、雙擊 | 完成 |
| `Ctrl+C`、`Ctrl+S` | 工具列出現時，只複製或只存檔 |
| `Esc`、右鍵 | 退回一步，或取消 |

想每次都先標註，請到「擷取」頁取消「放開滑鼠即完成選取，不先標註」，也可以只在某個工作流程取消。工具列擋到內容時，拖曳它的空白處就能移開。選了「在編輯器繼續」，畫好的標註仍可修改；選取多個區域時則會先合併成一張圖。

### 標註

- **圖形**（`S`）與**圖章**（`M`）按鈕會打開圖庫。圖形用拖曳畫出，雙擊可在裡面寫字；圖章點一下就蓋上，按住拖曳可直接決定大小。
- **自己的圖章**：在編輯器的圖章圖庫按「加入自己的圖片…」，選取區域時也能使用。圖片會複製到設定資料夾裡的 `stamps`，原本的檔案可以移動或刪除；透明的部分會保留。
- **步驟編號**（`N`）可用 1、A、a、I、i，切換時同一組會一起換。
- **智慧橡皮擦**（`D`）以周圍的顏色蓋掉拖曳的範圍，適合單色或漸層的背景。
- **放大鏡**（`G`）放大框內的內容；**聚光燈**（`O`）把框外變暗，可放好幾個。
- **剪掉中段**（`U`，僅編輯器）拖出一段橫條或直條，移除後把兩邊接起來。
- **插入圖片**：`Ctrl+V` 貼上；在編輯器裡也可以按 `I` 選檔案，或直接拖進視窗。

### 圖片效果

在「圖片效果」頁新增一組效果，右邊會顯示預覽。勾選「每次擷取都套用」，或在工作流程的「擷取之後」選用。

| 效果 | 說明 |
|---|---|
| 文字浮水印 | 可用與檔名相同的變數，例如 `© %y`。描邊讓文字在深色與淺色背景上都看得清楚 |
| 圖片浮水印 | 例如公司標誌，透明的部分會保留 |
| 邊框 | 加在圖片外圍，不蓋住內容 |
| 陰影 | 背景可選透明或單一顏色。JPEG 與 BMP 沒有透明，會變成白色 |
| 縮放 | 依百分比縮小或放大 |
| 限制大小 | 超過指定的寬或高才縮小，較小的圖片維持原狀 |

- 效果由上到下依序套用。例如先縮放再加浮水印，浮水印就不會跟著變小。
- 浮水印可放在九個位置之一，或斜向鋪滿整張圖。圖片太小時浮水印會縮小，不會被切掉。
- 存檔、複製、釘選與上傳都會套用，選取區域時按「複製」「存檔」也一樣。錄影不套用。
- 先開編輯器時，等編輯完成才套用；編輯器右上方可以改選別組，或選「無」。
- 重新開啟的檔案與歷史紀錄裡的圖可能已經有效果，不會自動再加一次；需要時在編輯器裡選。
- 辨識文字使用套用效果前的圖片。
- 效果失敗時（例如找不到浮水印圖片），只會保留沒有效果的原圖並顯示原因，不會複製或上傳。

### 辨識文字

需要模型，見[安裝](#安裝)；沒有模型時，程式會說明要下載哪個檔案。

選擇「辨識文字」並框選範圍後，文字會直接複製，並開啟視窗供檢查與修改。

- **合併成一行**會去掉換行，中文之間不留空白，適合貼上被拆成多行的段落；**還原**可回到辨識結果。
- 分欄的內容會逐欄讀；表格的欄位之間以 Tab 隔開，可直接貼到試算表。
- 不想開視窗，可在「一般」頁取消「顯示結果視窗，可檢查並修改」。
- 也可以辨識歷史紀錄裡的圖片，或在「擷取之後」與工作流程勾選「辨識圖中的文字」。若圖片、路徑或連結也要複製，就不會用文字蓋掉剪貼簿。
- 直排文字可以辨識，傾斜的文字不行。字很小或圖片模糊時容易出錯，請先放大畫面再擷取。

### 上傳到自己的伺服器

![上傳到自己的伺服器](docs/images/upload.png)

到「上傳」頁按「新增伺服器」。支援 SFTP、FTPS、FTP，以及 Amazon S3 與相容的儲存服務。可以設定好幾台，工作流程能各選各的。

| 欄位 | 說明 |
|---|---|
| 資料夾 | 以 `/` 開頭是從根目錄算起，否則從登入後的位置算起。不存在會自動建立 |
| 子資料夾、檔名 | 可用與檔名樣式相同的代碼，例如 `%y-%mo`。檔名留空就沿用原檔名 |
| 公開網址 | 上面的「資料夾」在網站上的網址，用來組成連結。沒有填寫時會複製 `sftp://` 這類位置，或 S3 的物件網址 |

- **測試連線**會上傳一個小檔案再刪除；填了公開網址時，也會確認從連結打得開。
- **第一次連線**要確認伺服器的指紋，請與管理者提供的核對。之後指紋若改變就拒絕連線，確定沒問題才到設定裡清除舊指紋。FTPS 的憑證若由公認機構簽發，就不必確認。
- **密碼**不會寫進設定檔。沒有填寫時，需要時才詢問；登入成功後，Windows 會加密保存在設定資料夾，只有同一個帳號、同一台電腦能讀取；Linux 交給桌面環境的鑰匙圈（GNOME、較新的 KDE、KeePassXC），沒有鑰匙圈就只記到程式結束。
- **SFTP** 可用密碼、金鑰檔（可有密碼），或 ssh-agent、Pageant 裡的金鑰。金鑰檔只記錄位置，不會複製。
- **FTP** 沒有加密，密碼與檔案在途中可能被看見。伺服器支援的話，請改用 FTPS 或 SFTP。
- 遠端已有同名的檔案時會直接覆蓋。擔心重複的話，請在檔名加上 `%ra{8}` 或時間。
- 上傳失敗或取消詢問時，本機的檔案不受影響，可從歷史紀錄再上傳一次。
- **定時自動擷取**會在開始前先登入一次，該問的當場問完，進行中不再打擾。

### 上傳進度與取消

![上傳進度](docs/images/progress.png)

上傳時，螢幕右下角會顯示每個檔案的進度、速度與剩餘時間，按「取消」就會停止。

- 按「隱藏」後上傳照常進行，主視窗下方也看得到進度。
- 擷取與錄影時，這個面板會暫時收起來，不會被拍進畫面。
- **取消後不留下不完整的檔案**：FTP 與 SFTP 會把已傳的部分刪掉，其他服務只收完整的檔案。若伺服器沒有回應，無法確認是否刪除，通知會說明。
- 取消不會復原伺服器上原本的同名檔案：FTP 與 SFTP 一開始上傳就會覆蓋它，S3 則是全部送出後才覆蓋。
- 檔案已經全部送出時，自己的伺服器仍會刪除它；Imgur 等網站則可能來不及取消，這時連結會記在歷史紀錄，但不會複製。
- 選「結束」會取消進行中的上傳。只關閉主視窗則會繼續傳完。

### 工作流程

想讓不同的快速鍵做不同的事，請到「工作流程」頁新增。例如「文件截圖」用 `Ctrl+Shift+D` 選取區域，開啟編輯器，再以 JPEG 存到專案資料夾；平常的截圖完全不受影響。

- 勾選「自訂設定」的項目才會有自己的設定，其餘跟隨一般設定。
- 可從快速鍵、「擷取」頁、系統匣或命令列 `pickpic workflow "文件截圖"` 啟動。
- 在編輯器裡完成的圖片，仍會依原本的工作流程存檔與上傳。

### 外部程式

在「外部程式」頁設定好，再到「擷取之後」或工作流程裡勾選。

| 用途 | 程式 | 參數 | 輸出副檔名 |
|---|---|---|---|
| 就地壓縮 PNG | `oxipng` | `$input` | |
| 縮小一半，另存新檔 | `magick` | `$input -resize 50% $output` | |
| 用其他軟體開啟 | `gimp` | `$input`（取消勾選「等它結束」） | |

`$input` 是擷取的檔案，`$output` 是同資料夾的新檔案，後續的複製路徑與上傳會改用它。含空白的參數請用雙引號包住，檔名則不需要。任何一個程式失敗就會停止並通知，檔案會保留，也不會上傳。

### 錄影

選擇「螢幕錄影」並框選範圍後開始。旁邊的控制列可以暫停、停止或捨棄，再按一次錄影快速鍵也會停止。錄全螢幕時控制列會入鏡，建議先到「快速鍵」頁設定「暫停或繼續錄影」的按鍵。

- **聲音**（僅 MP4）：可分別勾選「電腦播放的聲音」與「麥克風」，使用系統的預設裝置。控制列的橫條顯示目前音量，沒有起伏就表示沒錄到。Linux 需要 PulseAudio 或 PipeWire（套件 `libpulse0`，多數桌面環境已內建）。
- **暫停**的時間不會留在影片裡。
- **影片編碼**：H.264 幾乎到處都能播放；H.265 與 VP9 的檔案約小三分之一，但需要較快的電腦。

MP4 需要 ffmpeg：Debian 與 Ubuntu 請執行 `sudo apt install ffmpeg`；Windows 可下載 [gyan.dev 的 essentials 版](https://www.gyan.dev/ffmpeg/builds/)，把 `ffmpeg.exe` 放到 `pickpic.exe` 旁邊。這個版本以 Windows 10 為準，在 Windows 7 上至少要先安裝通用 C 執行階段更新（KB2999226），而且不保證能用。

#### 在 Wayland 下錄影

1. 桌面會先詢問要分享哪個螢幕或視窗。選視窗會直接錄下整個視窗；選螢幕則接著框選範圍。
2. 錄螢幕時，控制列可能剛好擋在畫面中，因為 Wayland 不讓程式決定視窗的位置。請先把它拖到範圍外，再按「開始」。錄整個螢幕時沒有空位，它會自己縮小。
3. 要停止，可以按控制列的「停止」、再執行一次 `pickpic record`，或按桌面本身的停止分享按鈕。

- 在桌面的對話框勾選「記住」後，下次就不再詢問。想改選別的，請到「擷取」頁的「錄影」按「下次重新選擇」。
- 錄視窗時，影片維持開始時的大小；視窗改變大小，畫面會等比例縮放。關閉視窗就會停止並存檔。
- 需要 PipeWire 0.3 以上，Debian 11 與 Ubuntu 22.04 起都有。Debian 10 的版本太舊，請在登入畫面改選 Xorg 工作階段。

### 捲動長截圖

用來擷取瀏覽器長頁面、聊天紀錄等超出畫面的內容。選擇「捲動擷取」後，點一下視窗或拖曳選出會捲動的部分，按 `Enter`，程式就會自動往下捲並接成一張圖，到底時自動完成。

- 從目前的位置開始往下。要從頁首開始，請先捲到頂端，或在「擷取」頁開啟「捲動擷取從頁面頂端開始」。
- 滑鼠移出選取範圍會暫停，移回來就繼續；按 `Esc` 或「完成」會提前結束並保留已擷取的內容。
- 黏在上下緣的標題列與懸浮按鈕只會出現一次。固定不動的側欄會重複出現，只框選中間的內容欄即可避開。
- 圖片較慢載入的網頁，可調高「捲動間隔」。圖片高度上限約 65,000 像素。

### 小工具

**螢幕尺規**在「擷取」頁，其餘在「小工具」頁。

- **螢幕尺規**：拖曳就會顯示寬、高、對角線長度與角度，點一下則測量視窗。可拖曳邊框或用方向鍵微調，按 `Enter` 複製尺寸。
- **產生 QR Code**：輸入文字時立即顯示，可以複製、存檔或釘選在螢幕上。
- **檔案雜湊**：選檔案或拖進視窗，一次算出 CRC-32、MD5、SHA-1、SHA-256、SHA-512。把網站提供的值貼到「核對」，就會說明是否相符；也可以選另一個檔案來比較。

**定時自動擷取**每隔 1 秒到 1 天擷取一次，可限制張數。內容可以是全螢幕、目前螢幕、作用中視窗、開始時選的區域，或某個工作流程。

- 一定會存檔，並照設定套用圖片效果、執行外部程式與上傳。不會複製，也不會開視窗，以免打擾你正在做的事。
- 從按鈕開始時，主視窗會縮到最小。要停止，可再執行一次「開始或停止自動擷取」（系統匣、快速鍵或 `pickpic auto-capture`），或回到「小工具」頁按「停止」。
- 前一張還沒存好或傳完就跳過這一次；選取區域時會暫停。
- 失敗時（例如斷線）只通知一次，之後照常繼續。目前的錯誤會顯示在「小工具」頁。
- 錄影中可以同時自動擷取，但必須在錄影前開始。

### 命令列

程式已在執行時，命令會交給它處理：

```sh
pickpic region                  # 還有 fullscreen monitor window last-region scrolling
                                # record color-picker scan-qr read-text pin-region ruler
pickpic workflow "文件截圖"      # 執行工作流程
pickpic pause                   # 暫停或繼續錄影
pickpic auto-capture            # 開始或停止定時自動擷取
pickpic open 圖片.png            # 用編輯器開啟
pickpic upload 檔案              # 上傳到「上傳」頁選定的目的地
pickpic read-text 圖片.png       # 印出圖片裡的文字
pickpic checksum 檔案            # 印出檔案的各種雜湊值
pickpic capture -o 圖片.png      # 不開介面直接擷取，適合寫腳本
pickpic capture -o 圖片.jpg --quality 80
pickpic capture -o 圖片.png --effects "網站用"   # 套用這組圖片效果
pickpic --help
```

## 限制

- **Wayland** 不讓程式讀取其他視窗，所以捲動截圖、作用中視窗與全域快速鍵只能在 X11 使用。請在桌面環境的設定裡，把快速鍵指定給 `pickpic region`、`pickpic record`、`pickpic workflow "名稱"` 等命令。[錄影](#在-wayland-下錄影)一次只能錄一個螢幕。
- **上傳**到 S3 的單一檔案上限是 5 GB。在 Wayland 下，進度只顯示在主視窗。
- **GNOME** 沒有系統匣，需安裝 AppIndicator 擴充功能；沒有系統匣時，關閉視窗就會結束程式（正在上傳的話，傳完才結束）。
- **辨識文字**在 32 位元版本，或不支援 AVX2 的處理器（多為 2013 年以前的機型）上，需要兩到三倍的時間。
- 與 ShareX 的差距列在 [docs/plans](docs/plans/20261222_sharex-parity/spec.md)。

## 開發

只需要 Docker。工具鏈都在映像檔裡，本機不必安裝 Rust。

```sh
docker build -t pickpic-linux   -f tools/docker/linux.Dockerfile   tools/docker
docker build -t pickpic-windows -f tools/docker/windows.Dockerfile tools/docker
docker build -t pickpic-browser -f tools/docker/browser.Dockerfile tools/docker   # 只有瀏覽器測試需要

# 只有 Wayland 測試需要
docker build -t pickpic-sway    --target sway  -f tools/docker/wayland.Dockerfile tools/docker
docker build -t pickpic-gnome   --target gnome -f tools/docker/wayland.Dockerfile tools/docker

tools/fetch-models.sh           # 下載辨識文字的模型到 models/，測試與封裝都需要
tools/build-linux.sh build --locked --release -p pickpic
tools/build-windows.sh x86_64
tools/build-windows.sh i686
tools/package.sh                # 產生 dist/ 下的安裝檔
```

| 檢查 | 命令 |
|---|---|
| 單元與整合測試 | `tools/with-xvfb.sh cargo test`（需本機 Rust 與 Xvfb） |
| Debian 10 端對端測試 | `docker run --rm -v "$PWD:/work" pickpic-linux tools/e2e-linux.sh target/linux/release/pickpic` |
| Wayland 端對端測試（Sway） | `docker run --rm --init -v "$PWD:/work" pickpic-sway tools/e2e-wayland.sh target/linux/release/pickpic` |
| Wayland 端對端測試（GNOME） | `docker run --rm --init -v "$PWD:/work" pickpic-gnome tools/e2e-wayland.sh target/linux/release/pickpic` |
| 瀏覽器長頁面（Chromium、Firefox） | `docker run --rm --init --shm-size 512m -v "$PWD:/work" pickpic-browser tools/e2e-browser.sh target/linux/release/pickpic` |
| 上傳到真正的伺服器（OpenSSH、vsftpd、S3 閘道）與鑰匙圈 | `tools/test-servers.sh` |
| Windows 測試（Wine 模擬 Windows 7） | `docker run --rm --init -v "$PWD:/work" pickpic-windows tools/smoke-windows.sh 執行檔` |
| Windows 7 相容性 | `python3 tools/check_win7_imports.py 執行檔`（封裝時也會自動執行） |
| `.deb` 在乾淨的 Debian 上安裝，有模型與沒有模型 | `tools/test-deb.sh dist/pickpic_0.11.0_amd64.deb dist/pickpic-ocr-models_0.11.0_all.deb debian:buster-slim`（後面再加舊版的 `.deb`，會一併測試升級） |
| zip 與 tar.gz，完整版、lite 版與補裝模型 | `tools/test-archives.sh` |

程式分成三個套件：`pickpic-core`（與平台無關的邏輯）、`pickpic-platform`（作業系統介面）、`pickpic`（介面與程式本體）。另有 `pageant`，用來取代不能在 Windows 7 執行的同名程式庫。設計決策記錄在 [docs/adr](docs/adr)。

## 授權

PickPic 是自由軟體，依 [GNU 通用公共授權條款第 3 版](LICENSE)（GPL-3.0-only）發布，不提供任何擔保。

內含的第三方函式庫各有其授權，全文附在安裝檔的 `THIRD-PARTY-LICENSES.txt`（`.deb` 則在 `/usr/share/doc/pickpic/`），模型的授權則在 `models` 資料夾裡。辨識文字使用 [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) 的 PP-OCRv6 模型，繁簡字對照取自 [OpenCC](https://github.com/BYVoid/OpenCC)，兩者都採用 Apache License 2.0。
