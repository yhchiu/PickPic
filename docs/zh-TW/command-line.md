# 命令列

[English](../en/command-line.md) | **繁體中文**

程式已在執行時，介面相關命令會交給它處理。也可以直接把圖片檔案拖到 PickPic 執行檔圖示上以編輯器開啟。

## 常用命令

```sh
pickpic                         # 啟動，或顯示執行中的主視窗
pickpic --hidden                # 啟動並隱藏到系統匣
pickpic --version               # 顯示版本、版權與授權資訊
pickpic --help                  # 顯示完整說明

# 擷取與工具
pickpic region                  # 擷取區域
pickpic fullscreen              # 擷取全螢幕
pickpic monitor                 # 擷取目前螢幕
pickpic window                  # 擷取作用中視窗
pickpic last-region             # 重複上次區域
pickpic scrolling               # 捲動長截圖
pickpic record                  # 開始或停止錄影
pickpic pause                   # 暫停或繼續錄影
pickpic color-picker            # 螢幕取色
pickpic scan-qr                 # 掃描畫面上的 QR Code
pickpic read-text               # 框選區域並辨識文字（OCR）
pickpic pin-region              # 框選區域並釘選在螢幕上
pickpic ruler                   # 螢幕尺規
pickpic auto-capture            # 開始或停止定時自動擷取
pickpic upload-clipboard        # 預覽剪貼簿內容，確認後上傳

# 工作流程與檔案
pickpic workflow "文件截圖"      # 執行指定名稱的工作流程
pickpic open 圖片.png            # 用編輯器開啟
pickpic upload 檔案.png          # 上傳到「上傳」頁選定的目的地
pickpic print 圖片.png           # 開啟列印預覽視窗

# 控制執行中的程式
pickpic show                    # 顯示主視窗
pickpic folder                  # 開啟截圖資料夾
pickpic quit                    # 結束 PickPic
```

## 不開介面與批次命令

以下命令直接在終端機執行、不開啟主視窗，適合寫入腳本。

### 直接擷取

```sh
pickpic capture [區域] -o 輸出檔 [--cursor] [--delay 秒數] [--quality 1-100] [--effects 名稱]
```

- `區域`：`fullscreen`（預設）、`monitor`、`window`，或 `X,Y,寬x高`。
- `--quality`：JPEG 或有損 WebP 的品質（未指定時依程式設定）。
- `--effects`：套用指定名稱的[圖片效果](image-effects.md)（未指定時不套用）。

範例：

```sh
pickpic capture -o 圖片.png
pickpic capture 100,100,800x600 -o 圖片.jpg --quality 85 --effects "網站用"
```

### 批次套用圖片效果

```sh
pickpic apply "網站用" *.png
pickpic apply "網站用" *.jpg -o 結果
```

對符合的檔案套用指定名稱的圖片效果。結果存到 `-o 資料夾`，或放在原檔案旁的新資料夾。永遠不會修改或覆蓋原檔。

### 合併圖片

```sh
pickpic combine 1.png 2.png -o 合併.png
pickpic combine *.png --across --per-line 3 --gap 10 --align middle --same-size --background FFFFFF -o 網格.png
```

參數：`--across`、`--per-line 張數`、`--gap 像素`、`--align start|middle|end`、`--same-size`、`--background RRGGBB`、`--quality 1-100`。

### 分割圖片

```sh
pickpic split 長截圖.png --height 1200
pickpic split 圖片.png --columns 3 --rows 3 -o 切片
```

指定 `--columns`／`--rows` 或 `--width`／`--height`（兩組擇一）。結果輸出到 `-o 資料夾`，或放在原檔案旁的新資料夾。

### 文字辨識（OCR）與檔案雜湊

```sh
pickpic read-text 圖片.png       # 印出圖片裡的文字
pickpic checksum 壓縮檔.zip      # 印出 CRC-32、MD5、SHA-1、SHA-256 與 SHA-512
```
