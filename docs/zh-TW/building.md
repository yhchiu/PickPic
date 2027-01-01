# 自行編譯

[English](../en/building.md) | **繁體中文**

一般使用者建議直接從 GitHub 的[最新版本（Releases）](https://github.com/yhchiu/PickPic/releases/latest)下載現成安裝檔，請見[安裝](installation.md)。

## 環境需求

只需要 Docker。工具鏈都在映像檔裡，本機不必安裝 Rust。Linux 建置會在 Debian 10 映像檔中執行，以確保編譯出的執行檔能在最舊的支援系統（glibc 2.28、Windows 7）上啟動。

```sh
git clone https://github.com/yhchiu/PickPic.git
cd PickPic
```

## 建立建置映像檔

```sh
docker build -t pickpic-linux   -f tools/docker/linux.Dockerfile   tools/docker
docker build -t pickpic-windows -f tools/docker/windows.Dockerfile tools/docker
```

## 編譯程式

```sh
tools/fetch-models.sh                                   # 下載文字辨識模型到 models/
tools/build-linux.sh build --locked --release -p pickpic  # → target/linux/release/pickpic
tools/build-windows.sh x86_64                           # → target/windows/x86_64-win7-windows-gnu/release/pickpic.exe
tools/build-windows.sh i686                             # → target/windows/i686-win7-windows-gnu/release/pickpic.exe
```

文字辨識模型檔案過大，不放在版本庫裡。`fetch-models.sh` 會下載模型並逐一核對雜湊值。沒有模型時程式依然能執行，只是無法辨識文字；程式會依序從環境變數 `PICKPIC_MODELS` 指定的資料夾、執行檔旁的 `models` 資料夾，以及相對於執行檔的 `../share/pickpic/models`（Debian 套件安裝位置）尋找模型。

Windows 版本使用 tier 3 的 `*-win7-windows-gnu` target，從原始碼編譯標準函式庫，原因詳見 [ADR 0001](../adr/0001-windows-7-toolchain.md)。

## 封裝安裝檔

```sh
tools/package.sh            # 或只封裝單一平台：tools/package.sh linux / tools/package.sh windows
```

會在 `dist/` 底下產生與 Release 相同的檔案：Windows NSIS 安裝檔（`-setup.exe`）、免安裝 zip 與 tar.gz（皆含完整版與 lite 版）、`.deb` 套件、獨立模型 zip 與 `SHA256SUMS`，並自動檢查 Windows 執行檔是否引用了 Windows 7 不支援的 API。

## 不用 Docker 直接編譯

若在較新的 Linux 上已安裝 Rust（最低版本見 [Cargo.toml](../../Cargo.toml) 的 `rust-version`），也可以直接編譯試用：

```sh
cargo build --release -p pickpic
```

以此方式編譯的執行檔會相依於本機的 glibc，可能無法在較舊的 Linux 發行版執行；另需安裝 X11、xkbcommon 與 Wayland 相關函式庫（清單見 [linux.Dockerfile](../../tools/docker/linux.Dockerfile)）。

## 下一步

專案結構、測試與文件截圖產生方式請見[開發與測試](development.md)。
