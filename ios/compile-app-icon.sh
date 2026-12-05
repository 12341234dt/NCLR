#!/bin/bash
# Compile the launcher's app icon.
#
# Upstream ships an Icon Composer source (ios/NCLRG.icon) that only the Xcode 27
# actool can read; the GitHub-hosted images still carry Xcode 26, where actool
# aborts on it. Fall back to the legacy PNG renditions in ios/icons so the
# archive still gets a real icon instead of failing the whole build.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$1"
OUT="$2"
ICON_DIR="$3"
ICON_SOURCE="$ROOT/ios/NCLRG.icon"
PARTIAL="$OUT/NCLR-partial.plist"

# Keep the independent in-app brand image; do not copy the old app-icon
# PNGs over the new renditions. The legacy source assets remain in git.
if [ -f "$ICON_DIR/BrandIcon.png" ]; then
    cp "$ICON_DIR/BrandIcon.png" "$APP/"
fi

merge_plist() {
    python3 - "$APP/Info.plist" "$PARTIAL" "$1" <<'PY'
import plistlib
import sys
from pathlib import Path

info_path, partial_path, expected = sys.argv[1:4]
info = plistlib.loads(Path(info_path).read_bytes())
partial = plistlib.loads(Path(partial_path).read_bytes())
primary = partial.get("CFBundleIcons", {}).get("CFBundlePrimaryIcon", {})
name = primary.get("CFBundleIconName", partial.get("CFBundleIconName"))
if name != expected:
    raise SystemExit(f"actool did not register {expected} as the primary icon: {partial}")
for key in ("CFBundleIconFile", "CFBundleIconFiles", "CFBundleIconName",
            "CFBundleIcons", "CFBundleIcons~ipad"):
    info.pop(key, None)
info.update(partial)
Path(info_path).write_bytes(plistlib.dumps(info, sort_keys=False))
PY
}

# Preferred path: the Icon Composer source, when this actool understands it.
if [ -f "$ICON_SOURCE/icon.json" ] && \
   xcrun --sdk iphoneos actool "$ICON_SOURCE" \
       --compile "$APP" \
       --platform iphoneos \
       --minimum-deployment-target 15.0 \
       --target-device iphone \
       --target-device ipad \
       --app-icon NCLRG \
       --output-partial-info-plist "$PARTIAL" \
       --output-format human-readable-text \
       > "$OUT/actool-icon-composer.log" 2>&1 && [ -s "$APP/Assets.car" ]; then
    merge_plist NCLRG
    plutil -lint "$APP/Info.plist"
    echo "Compiled native NCLRG icon: $APP/Assets.car"
    exit 0
fi

echo "warning: this actool cannot read ios/NCLRG.icon, using the PNG renditions" >&2

ASSETS="$OUT/AppIcon.xcassets"
rm -rf "$ASSETS"
mkdir -p "$ASSETS/AppIcon.appiconset"
python3 - "$ICON_DIR" "$ASSETS/AppIcon.appiconset" <<'PY'
import json
import re
import shutil
import sys
from pathlib import Path

src, dst = Path(sys.argv[1]), Path(sys.argv[2])
pattern = re.compile(r"^AppIcon(\d+(?:\.\d+)?)x\1(@\d+x)?(~ipad)?\.png$")
images, seen = [], set()
for png in sorted(src.glob("AppIcon*.png")):
    match = pattern.match(png.name)
    if not match:
        continue
    base, scale, ipad = match.group(1), (match.group(2) or "@1x").lstrip("@"), match.group(3) or ""
    if base == "1024":
        entry = {"size": "1024x1024", "idiom": "ios-marketing",
                 "filename": png.name, "scale": "1x"}
    else:
        entry = {"size": f"{base}x{base}",
                 "idiom": "ipad" if ipad else "iphone",
                 "filename": png.name,
                 "scale": scale}
    key = (entry["size"], entry["idiom"], entry["scale"])
    if key in seen:
        continue
    seen.add(key)
    shutil.copy(png, dst / png.name)
    images.append(entry)
if not images:
    raise SystemExit(f"no AppIcon*.png renditions in {src}")
(dst / "Contents.json").write_text(
    json.dumps({"images": images, "info": {"author": "xcode", "version": 1}}, indent=2)
)
print(f"assembled {len(images)} renditions")
PY

xcrun --sdk iphoneos actool "$ASSETS" \
    --compile "$APP" \
    --platform iphoneos \
    --minimum-deployment-target 15.0 \
    --target-device iphone \
    --target-device ipad \
    --app-icon AppIcon \
    --output-partial-info-plist "$PARTIAL" \
    --output-format human-readable-text --warnings --errors
test -s "$APP/Assets.car"
merge_plist AppIcon
plutil -lint "$APP/Info.plist"
echo "Compiled PNG renditions: $APP/Assets.car"
