# 4. Read text with our own copy of the PaddleOCR models

Windows has recognised text by itself since Windows 10, and only in languages
the user has installed. Tesseract would have to be installed too, along with its
languages. On small screen text in Traditional Chinese it got 74 to 100 % of the
letters right, depending on size and colours; the small models of PP-OCRv6 got
99 to 100 %. They read Chinese, Japanese, English and other languages in Latin
script at once, so there is nothing to choose. ShareX has used the same models
since version 22.5.

ONNX Runtime, the usual way to run them, does not support Windows 7. PickPic uses
rten instead, which is written in Rust and runs on every processor. It is fastest
with AVX2; without it, as in 32-bit programs, reading takes two to three times as
long.

## Consequences

- The models take about 26 MB in a package. They lie beside the program rather than
  inside, so it stays small, starts as fast as before, and works without them.
- Since 0.6.1 every archive also exists as "lite", without the models, and the
  Debian package has a second one, pickpic-ocr-models. The program is the same file
  in all of them. It says how to get the models when they are missing, but does not
  download them: that would be the only time it goes online unasked.
- The repository does not contain the models. `tools/fetch-models.sh` gets them and
  checks that they are the expected ones.
- Large pictures are searched in parts, since the memory needed grows with the
  area, and a 32-bit program cannot have more than 2 GB.
- Nothing is sent anywhere.
- The models confuse some traditional letters with simplified ones. A table made
  from OpenCC puts them right where the text is clearly traditional.
- Text that is inclined is not read, unlike in PaddleOCR itself. It is rare on
  screens, and upright boxes keep the program simple.
