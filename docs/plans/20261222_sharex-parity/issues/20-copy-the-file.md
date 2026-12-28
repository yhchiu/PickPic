# 複製檔案本身

狀態：完成（0.15.0）。

把存好的檔案放進剪貼簿，在資料夾、郵件或聊天軟體貼上時得到原檔。錄影的 MP4 與 GIF 也可以。

## 分段

1. 平台：Windows 的 `CF_HDROP`、Linux 的 X11 剪貼簿
2. 「擷取之後」與歷史紀錄的「…」選單
3. 測試、文件

## 決定

- 剪貼簿一次只能放一樣東西。同時勾選時，後面的蓋掉前面的：圖片、檔案、路徑、上傳後的連結。
- 需要先存檔。勾選時一併勾選「儲存成檔案」；之後又取消存檔時，與外部程式一樣說明原因。
- 外部程式產生新檔案時，複製的是新檔案。
- Linux 同時提供三種格式，因為各個檔案管理員認得的不同：
  - `text/uri-list`：Dolphin、瀏覽器、郵件與聊天軟體
  - `x-special/gnome-copied-files`：Thunar、Nemo、Nautilus 43 之後的版本
  - 文字：一般是檔案路徑。GNOME 3.30 到 3.38（Debian 10、11）的 Nautilus 只從文字判斷，所以在這些桌面上改用它自己的寫法。
- 不用 arboard 內建的檔案功能：Linux 只提供第一種格式，Windows 則需要 Windows 7 沒有的 `PathCchStripPrefix`。
- Wayland 下先用桌面給剪貼簿程式的協定（Sway、KDE），沒有這個協定的桌面（GNOME）才經由 X11。Sway 只有在 X11 視窗位於前方時才理會 X11 的剪貼簿，一開始只用 X11 時，其他程式讀不到檔案。
- 自動擷取不複製，不動使用者的剪貼簿。

## 驗證

- 單元測試：三種格式的內容、特殊字元的網址編碼、哪些 GNOME 版本只讀文字。
- 端對端測試：X11 與 Sway 讀取剪貼簿的內容；GNOME 48 的 Wayland 桌面實際貼進檔案管理員；Wine 檢查 `CF_HDROP` 的檔案。
- 手動在容器裡的檔案管理員貼上，檔名含空白與中文：
  - Debian 10：Nautilus 3.30、Thunar、PCManFM、Nemo、Caja
  - Debian 13：Nautilus、Thunar、PCManFM-Qt、Dolphin

## 未做

- 沒有測過郵件與聊天軟體，也沒有在 KDE 桌面上測過，已列入 [01](01-verify-on-real-machines.md)。
- Debian 10 的 Dolphin 在容器裡只顯示全黑的視窗，無法測試。
- 一次只能複製一個檔案，歷史紀錄沒有多選。
- Linux 上結束 PickPic 後，剪貼簿裡的檔案就不見了。
