#!/bin/sh
# Downloads the models that read text into models/, unless they are there. They
# are too large for the repository. Every file has to match its checksum.
# PP-OCRv6 is part of PaddleOCR, under the Apache License 2.0.
set -eu
cd "$(dirname "$0")/.."
mkdir -p models
find=https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx/resolve/28fe5895c24fd108c19eb3e8479f4ab385fbfc62
read=https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513
# The same files, for when the first site does not answer.
copy=https://raw.githubusercontent.com/ShareX/ShareX/v22.5.0/ShareX.OCR/Models

matches() { echo "$2  $1" | sha256sum --check --status 2>/dev/null; }

fetch() { # fetch FILE SHA256 URL...
    file=models/$1 sum=$2
    shift 2
    if [ -f "$file" ] && matches "$file" "$sum"; then return; fi
    for url in "$@"; do
        echo "downloading $url"
        if curl -fsSL --retry 2 --max-time 180 -o "$file.part" "$url" && matches "$file.part" "$sum"; then
            mv -f "$file.part" "$file"
            return
        fi
    done
    rm -f "$file.part"
    echo "cannot get $file" >&2
    exit 1
}

fetch PP-OCRv6_small_det.onnx d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e \
    "$find/inference.onnx" "$copy/PP-OCRv6_small_det/inference.onnx"
fetch PP-OCRv6_small_rec.onnx 5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634 \
    "$read/inference.onnx" "$copy/PP-OCRv6_small_rec/inference.onnx"
fetch PP-OCRv6_small_rec.yml ab078671bb49f06228eadccd34f1bb501e157f7a047095ffb943ba81512c77d1 \
    "$read/inference.yml" "$copy/PP-OCRv6_small_rec/inference.yml"
