# 多國語言介面（簡體中文、日文、韓文）

狀態：完成。

將原本硬編碼的英／繁中雙語 `t(en, zh)` 重構為以 TOML 翻譯檔搭配 `build.rs` 編譯期程式碼產生的多語系架構，零新增依賴套件，新增簡體中文（`zh-CN`）、日文（`ja`）與韓文（`ko`）。

## 分段

1. 多語系核心模型（`Locale`、BCP 47 偵測）、`build.rs` TOML 驗證與程式碼產生、`config::Language` 相容性擴充
2. 依語系選字型（`text.rs`）、多字型去重快取與即時切換（`gui.rs`、`app.rs`）、視窗標題即時更新、`ComboBox` 語言選單
3. 遷移 `pickpic-core` 與 `pickpic-platform`（含圖形、圖章與檔名變數表）至 TOML
4. 遷移 `pickpic` 全部介面字串與語序拼接句型至 `Msg`／`i18n::fmt`，移除舊版 `t(en, zh)`
5. Windows NSIS 安裝程式新增簡體中文、日文、韓文
6. ADR、文件與端對端驗證

## 決定

- 沿用 `pickpic-core` 已有的 `toml` 作為 `[build-dependencies]`，不增加任何新 crate 或 `Cargo.lock` 項目。
- `build.rs` 在編譯期驗證所有語系檔鍵值一致、不得為空且 `{placeholder}` 集合與 `en.toml` 一致；靜態字串產生 `i18n::Msg` 與 `static` 查表（回傳 `&'static str`），帶參數句型產生強型別 `i18n::fmt::*` 函式。
- `config::Language` 保留原本 `kebab-case` 序列化名稱，並加上 BCP 47 alias 與 `#[serde(other)]` 退回 `Auto`，確保新舊版 `settings.toml` 升降級相容。
- `text.rs` 依語系挑選對應系統字型並以 `fontdb::ID` 去重；`gui.rs` 僅載入一次字型資料，切換語言時即時重排 fallback 順序，使作用中語系優先顯示正確地區字形，同時確保語言下拉選單中各語言自稱皆可正常顯示。
- 系統缺少目標語系字型時自動退回英文，並在「一般 → 外觀」顯示提示說明。

## 驗證

- 單元測試：BCP 47／POSIX／Windows locale 偵測、全部 717 筆翻譯鍵與 `i18n::fmt` 佔位符與跳脫括號測試、`Language` 序列化／alias／未知值退回測試、`figures` 五語系名稱唯一性測試、`text::ui_font_order` 排序與去重測試。
- 靜態檢查：`cargo fmt --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、確認 `Cargo.lock` 未變動且無未使用鍵值。
- X11 整合與實機煙霧測試：在 Xvfb 下測試 `x11` 整合測試，並以五種語系啟動真實 `pickpic` 確認視窗與編輯器標題、設定載入無錯誤。

## 未做

- CLI `--help` 說明與錯誤訊息仍維持英文。
- 文件與網站截圖目前維持英文與繁體中文。
- 不支援阿拉伯文等需要複雜字形塑形或從右到左（RTL）排版的語系。
