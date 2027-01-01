# Text recognition (OCR)

**English** | [繁體中文](../zh-TW/text-recognition.md)

Select any part of the screen to copy the text in it. Recognition handles Chinese, English, Japanese, and other Latin-script languages automatically without choosing a language, and runs completely offline on your own computer.

![Text recognition result window](../images/en/text.png)

> Text recognition requires the OCR models. If you installed the lite version, see [Installation — Adding the models later](installation.md#adding-the-models-later). When the models are missing, PickPic tells you which file to download.

## Reading text

Click **Read text** on the **Capture** page (or run `pickpic read-text`) and select an area. The recognized text is copied to the clipboard immediately and shown in a window where you can review and edit it.

- **Join the lines**: removes line breaks without inserting spaces between Chinese characters—handy when pasting wrapped paragraphs. Click **As it was read** to restore the original layout.
- **Columns and tables**: multi-column text is read column by column; table cells are separated with tabs so you can paste straight into a spreadsheet.
- **Translate and Search**: opens Google Translate or Google Search in your browser with the text filled in. Highlight a portion first to send only that part. If the text is too long for a URL, PickPic copies it instead so you can paste it on the page. Nothing is sent anywhere until you click a button.
- **Custom lookup sites**: edit the buttons on the **General** page. `{text}` is replaced with the text and `{language}` with the program's language.
- **Skip the window**: uncheck **Show the text in a window, to check and change it** on the **General** page if you only want the text copied silently.

## Other ways to run OCR

- **History**: recognize text from any saved image in **History**.
- **After a capture / workflows**: check **Read the text in it (OCR)** under **After a capture** or in a [workflow](workflows.md). If you also copy the image, file, path, or upload link, OCR will not overwrite the clipboard.
- **Command line**: `pickpic read-text image.png` prints the recognized text to standard output.

## Tips and limitations

- Vertical text is supported; tilted or skewed text is not.
- Very small or blurry text is more prone to errors—zoom in on screen before capturing.
- On 32-bit builds or CPUs without AVX2 (mostly pre-2013 hardware), recognition takes two to three times longer.
- OCR uses the [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) PP-OCRv6 small models and [OpenCC](https://github.com/BYVoid/OpenCC) character mapping; see [Licenses](licenses.md).
