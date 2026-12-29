#!/usr/bin/env bash
# Usage: scripts/download-model.sh qwen3-4b|bitnet-2b
set -euo pipefail
cd "$(dirname "$0")/../models"
case "${1:-}" in
  qwen3-4b) url=https://huggingface.co/ggml-org/Qwen3-4B-GGUF/resolve/main/Qwen3-4B-Q4_K_M.gguf ;;
  bitnet-2b) url=https://huggingface.co/microsoft/bitnet-b1.58-2B-4T-gguf/resolve/main/ggml-model-i2_s.gguf ;;
  *) echo "usage: $0 qwen3-4b|bitnet-2b"; exit 1 ;;
esac
file="${url##*/}"
[ -f "$file" ] && { echo "$file already present"; exit 0; }
curl -fL -C - -o "$file.part" "$url" && mv "$file.part" "$file"
echo "Check the licence and checksum on the model page before use."
