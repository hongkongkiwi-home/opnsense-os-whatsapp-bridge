#!/usr/bin/env bash
# Build/run whatsapp-bridge with Apple Container (macOS 26+, Apple silicon).
set -euo pipefail
command -v container >/dev/null || { echo "Apple Container CLI not found (macOS 26+)" >&2; exit 1; }
IMAGE="${IMAGE:-whatsapp-bridge:local}"
if [ "${PULL:-0}" = "1" ]; then
  container image pull --arch arm64 "${IMAGE}"
else
  container build --arch arm64 -t "$IMAGE" -f Dockerfile .
fi
mkdir -p "${APPDATA:-$PWD/data}"
container delete --force whatsapp-bridge >/dev/null 2>&1 || true
container run --rm -d --name whatsapp-bridge --arch arm64 \
  -p "${PORT:-9510}:9510" \
  -e WHATSAPP_LISTEN=0.0.0.0:9510 \
  -e WHATSAPP_DATA_DIR=/var/lib/whatsapp-bridge \
  -e WHATSAPP_DEVICE_NAME="${WHATSAPP_DEVICE_NAME:-Apple Container}" \
  -v "${APPDATA:-$PWD/data}:/var/lib/whatsapp-bridge" \
  "$IMAGE"
echo "started whatsapp-bridge on port 9510"
