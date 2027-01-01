# 開發與測試

[English](../en/development.md) | **繁體中文**

若尚未建立映像檔與完成首次編譯，請先參見[自行編譯](building.md)。

## 程式碼結構

| Crate | 職責 |
|---|---|
| `crates/pickpic-core` | 與作業系統無關的邏輯：幾何、標註、圖片效果、檔名、上傳、歷史紀錄、文字辨識 |
| `crates/pickpic-platform` | 作業系統介面：螢幕擷取、視窗、輸入、剪貼簿（Windows、X11、Wayland） |
| `crates/pickpic` | 使用者介面與主程式 |
| `crates/pageant` | 取代無法在 Windows 7 執行的同名程式庫 |

`tools/` 包含建置、封裝與測試腳本，Dockerfile 位於 `tools/docker/`。

- 架構設計決策（ADR）：[docs/adr](../adr)
- 程式碼與文件用詞對照：[GLOSSARY.md](../../GLOSSARY.md)
- 與 ShareX 的功能對照與規劃：[docs/plans](../plans/20261222_sharex-parity/spec.md)

## 測試用額外映像檔

```sh
docker build -t pickpic-browser -f tools/docker/browser.Dockerfile tools/docker                 # 瀏覽器長頁面測試
docker build -t pickpic-sway    --target sway  -f tools/docker/wayland.Dockerfile tools/docker  # Wayland（Sway）測試
docker build -t pickpic-gnome   --target gnome -f tools/docker/wayland.Dockerfile tools/docker  # Wayland（GNOME）測試
```

## 測試

多數端對端測試會在虛擬顯示器上以真實滑鼠與鍵盤事件操作程式。部分測試需要文字辨識模型，請先執行 `tools/fetch-models.sh`。

| 檢查項目 | 命令 |
|---|---|
| 單元與整合測試 | `tools/with-xvfb.sh cargo test`（需本機 Rust 與 Xvfb） |
| Debian 10 端對端測試 | `docker run --rm -v "$PWD:/work" pickpic-linux tools/e2e-linux.sh target/linux/release/pickpic` |
| Wayland 端對端測試（Sway） | `docker run --rm --init -v "$PWD:/work" pickpic-sway tools/e2e-wayland.sh target/linux/release/pickpic` |
| Wayland 端對端測試（GNOME） | `docker run --rm --init -v "$PWD:/work" pickpic-gnome tools/e2e-wayland.sh target/linux/release/pickpic` |
| 瀏覽器長頁面（Chromium、Firefox） | `docker run --rm --init --shm-size 512m -v "$PWD:/work" pickpic-browser tools/e2e-browser.sh target/linux/release/pickpic` |
| 上傳到真正的伺服器（OpenSSH、vsftpd、S3 閘道）與鑰匙圈 | `tools/test-servers.sh` |
| Windows 測試（Wine 模擬 Windows 7） | `tools/wine-docker.sh tools/smoke-windows.sh <執行檔>` |
| Windows 7 相容性檢查 | `python3 tools/check_win7_imports.py <執行檔>`（封裝時也會自動執行） |
| `.deb` 在乾淨的 Debian 上安裝（含與不含模型） | `tools/test-deb.sh dist/pickpic_<版本>_amd64.deb dist/pickpic-ocr-models_<版本>_all.deb debian:buster-slim`（後面再加舊版 `.deb` 會一併測試升級） |
| Windows NSIS 安裝檔（Wine 靜默安裝、OCR 與解除安裝） | `tools/test-installer.sh dist/pickpic-<版本>-windows-x64-setup.exe dist/pickpic-<版本>-windows-x86-setup.exe` |
| zip 與 tar.gz（完整版、lite 版與補裝模型） | `tools/test-archives.sh` |

`tools/e2e-linux.sh` 可傳入第二個參數作為截圖輸出資料夾，會在每個步驟存下畫面以便排查失敗。

## 發布 Release

推送與 `Cargo.toml` 版本相符的 tag（例如 `v1.0.0`）會自動觸發 [.github/workflows/release.yml](../../.github/workflows/release.yml)，在 Docker 中建置 Linux（x86_64）與 Windows（x64、x86）、驗證 glibc 2.28／Windows 7 相容性並測試 `.deb` 與 Windows 安裝檔，完成後自動將所有安裝檔、免安裝版與 `SHA256SUMS` 發布到 GitHub Release。亦可在 GitHub Actions 手動以 `workflow_dispatch` 執行乾跑測試。

## 產生文件截圖

`docs/images/en` 與 `docs/images/zh-TW` 的截圖可由腳本一次產生雙語版本：

```sh
docker run --rm --init -v "$PWD:/work" -w /work pickpic-linux tools/screenshots.sh target/linux/release/pickpic
```

在命令最後加上單一截圖名稱（例如 `editor`）則只會重新擷取該張畫面。

## 開發慣例

- 程式碼格式請執行 `cargo fmt`（設定見 [rustfmt.toml](../../rustfmt.toml)）。
- Commit 訊息遵循 [Conventional Commits](https://www.conventionalcommits.org/)。
- 所有介面文字集中於 `crates/pickpic-core/locales/{en,zh-TW,zh-CN,ja,ko}.toml`，由 `crates/pickpic-core/build.rs` 在編譯期驗證各語系鍵值與佔位符一致。
