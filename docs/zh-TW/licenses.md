# 授權與第三方元件

[English](../en/licenses.md) | **繁體中文**

Copyright (C) Yu-Hsiung Chiu

PickPic 是自由軟體，依 [GNU 通用公共授權條款第 3 版](../../LICENSE)（`GPL-3.0-only`）發布，不提供任何擔保。

原始碼：<https://github.com/yhchiu/PickPic>

## 第三方元件

- **內含的 Rust 函式庫**：各自保有其授權條款，全文附在安裝檔的 `THIRD-PARTY-LICENSES.txt`（`.deb` 套件位於 `/usr/share/doc/pickpic/THIRD-PARTY-LICENSES.txt`）。
- **文字辨識（OCR）模型**：使用 [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) 的 PP-OCRv6 small 模型，採用 **Apache License 2.0**；授權聲明附於 `models` 資料夾內的 `LICENSE.txt`（或 `/usr/share/doc/pickpic-ocr-models/copyright`）。
- **繁簡字對照表**：取自 [OpenCC](https://github.com/BYVoid/OpenCC)，採用 **Apache License 2.0**。
