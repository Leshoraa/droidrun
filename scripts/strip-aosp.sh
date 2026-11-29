#!/usr/bin/env bash
set -euo pipefail

# Strips a standard AOSP/Waydroid system.img + vendor.img into a minimal Micro-AOSP rootfs.
IMG_DIR="${1:-/var/lib/waydroid/images}"
DEST_ROOTFS="${2:-$HOME/.local/share/droidrun/rootfs}"

SYSTEM_IMG="$IMG_DIR/system.img"
VENDOR_IMG="$IMG_DIR/vendor.img"

if [[ ! -f "$SYSTEM_IMG" || ! -f "$VENDOR_IMG" ]]; then
  echo "Error: system.img or vendor.img not found in $IMG_DIR" >&2
  exit 1
fi

MNT_SYS=$(mktemp -d /tmp/droidrun-sys.XXXXXX)
MNT_VEN=$(mktemp -d /tmp/droidrun-ven.XXXXXX)

cleanup() {
  sudo umount "$MNT_SYS" 2>/dev/null || true
  sudo umount "$MNT_VEN" 2>/dev/null || true
  rmdir "$MNT_SYS" "$MNT_VEN" 2>/dev/null || true
}
trap cleanup EXIT

echo "[1/4] Mounting system.img and vendor.img (read-only)..."
sudo mount -o ro,loop "$SYSTEM_IMG" "$MNT_SYS"
sudo mount -o ro,loop "$VENDOR_IMG" "$MNT_VEN"

echo "[2/4] Copying core AOSP userspace to $DEST_ROOTFS..."
mkdir -p "$DEST_ROOTFS"
sudo rsync -a --delete \
  --exclude='/system/media/bootanimation.zip' \
  --exclude='/system/media/audio/*' \
  --exclude='/system/fonts/NotoColorEmoji.ttf' \
  "$MNT_SYS/" "$DEST_ROOTFS/"

sudo mkdir -p "$DEST_ROOTFS/vendor"
sudo rsync -a --delete "$MNT_VEN/" "$DEST_ROOTFS/vendor/"

echo "[3/4] Stripping bloat APKs (Launcher, Browser, Settings, Camera, Telephony, etc.)..."
BLOAT_APPS=(
  "Browser2" "Calendar" "Camera2" "Contacts" "DeskClock" "Dialer"
  "Email" "ExactCalculator" "Gallery2" "Jelly" "Launcher3QuickStep"
  "Messaging" "Music" "QuickSearchBox" "Settings" "Eleven" "Etar"
  "Recorder" "Seedvault" "WallpaperPicker" "HTMLViewer" "PhotoTable"
)

for app in "${BLOAT_APPS[@]}"; do
  sudo rm -rf \
    "$DEST_ROOTFS/system/app/$app" \
    "$DEST_ROOTFS/system/priv-app/$app" \
    "$DEST_ROOTFS/system/product/app/$app" \
    "$DEST_ROOTFS/system/product/priv-app/$app" \
    "$DEST_ROOTFS/system/system_ext/app/$app" \
    "$DEST_ROOTFS/system/system_ext/priv-app/$app"
done

echo "[4/4] Fixing ownership and reporting Micro-AOSP size..."
sudo chown -R "$(id -u):$(id -g)" "$DEST_ROOTFS"
du -sh "$DEST_ROOTFS"
echo "Done! Micro-AOSP rootfs is ready at $DEST_ROOTFS"
