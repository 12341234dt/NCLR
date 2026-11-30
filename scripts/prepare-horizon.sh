#!/bin/bash
# Clone/pin upstream Horizon and overlay the iOS port crate, its four data
# crates, and the patch that adds them.
#
# Inputs:
#   HORIZON_DIR  upstream checkout (default: sibling ../horizon)
set -euxo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HORIZON_DIR="${HORIZON_DIR:-$ROOT/../horizon}"
PIN="69ab572dbd1bf2f2924a424f791014e09d9d0b50"

ARCHIVE_PARTS="$ROOT/vendor/horizon-69ab572.tar.gz"
if [ ! -d "$HORIZON_DIR/crates/horizon-core" ]; then
    rm -rf "$HORIZON_DIR"
    mkdir -p "$HORIZON_DIR"
    cat "$ARCHIVE_PARTS".?? | tar -xzf - -C "$HORIZON_DIR"
fi

# Stop Git discovery at the parent so vendor trees inside this checkout are
# patched relative to Horizon even when they do not have their own .git.
HORIZON_DIR="$(cd "$HORIZON_DIR" && pwd -P)"
apply_horizon_patch() {
    (cd "$HORIZON_DIR" && GIT_CEILING_DIRECTORIES="$(dirname "$HORIZON_DIR")" git apply "$@")
}

# The port crate plus the four crates it depends on.
rm -rf "$HORIZON_DIR/crates/horizon-ios"
cp -R "$ROOT/port/horizon-ios" "$HORIZON_DIR/crates/horizon-ios"

for crate in hzr-pack hzr-fetch hzr-device hzr-download hzr-bytecode hzr-export \
    hzr-export-behaviour hzr-export-blocks hzr-export-commands hzr-export-creative \
    hzr-export-entity hzr-export-gameplay hzr-export-items hzr-export-mob \
    hzr-export-models hzr-export-registries hzr-export-render hzr-export-shapes \
    hzr-export-structure hzr-export-world; do
    rm -rf "$HORIZON_DIR/crates/$crate"
    cp -R "$ROOT/port/$crate" "$HORIZON_DIR/crates/$crate"
done

# The patched winit carries the UIScene adoption and the late-start path that
# lets the launcher call UIApplicationMain first and start the engine on tap.
rm -rf "$HORIZON_DIR/third_party/winit"
cp -R "$ROOT/port/winit" "$HORIZON_DIR/third_party/winit"

python3 - "$HORIZON_DIR" <<'PY'
import sys
from pathlib import Path

root = Path(sys.argv[1])
members = ["horizon-ios", "hzr-pack", "hzr-fetch", "hzr-device", "hzr-download",
           "hzr-bytecode", "hzr-export", "hzr-export-behaviour", "hzr-export-blocks",
           "hzr-export-commands", "hzr-export-creative", "hzr-export-entity",
           "hzr-export-gameplay", "hzr-export-items", "hzr-export-mob",
           "hzr-export-models", "hzr-export-registries", "hzr-export-render",
           "hzr-export-shapes", "hzr-export-structure", "hzr-export-world"]

# Each crate ships with a standalone `[workspace]` so it can be tested on its
# own; inside Horizon it has to join the parent workspace instead.
for crate in members:
    manifest = root / "crates" / crate / "Cargo.toml"
    lines = manifest.read_text().splitlines()
    kept = [line for line in lines if line.strip() != "[workspace]"]
    manifest.write_text("\n".join(kept).rstrip() + "\n")

workspace = root / "Cargo.toml"
text = workspace.read_text()
for crate in members:
    marker = f'"crates/{crate}"'
    if marker not in text:
        text = text.replace("members = [", "members = [\n    " + marker + ",", 1)
if "[patch.crates-io]" not in text:
    text = text.rstrip() + '\n\n[patch.crates-io]\nwinit = { path = "third_party/winit" }\n'
elif 'winit = { path = "third_party/winit" }' not in text:
    text = text.replace(
        "[patch.crates-io]",
        '[patch.crates-io]\nwinit = { path = "third_party/winit" }',
        1,
    )
workspace.write_text(text)
PY

# Restore the overlay even when a locally modified tree cannot pass the base check.
TOUCH_REMOVED=false
PIXEL_REMOVED=false
TOUCHPAD_REMOVED=false
TOUCHPAD_HARDWARE_REMOVED=false
TOUCHPAD_OPACITY_REMOVED=false
TOUCHPAD_MENU_REMOVED=false
TOUCHPAD_INPUT_MODE_REMOVED=false
restore_touch_overlay() {
    if "$TOUCH_REMOVED"; then
        apply_horizon_patch "$ROOT/patches/mod-api-touch-input.patch"
    fi
    if "$PIXEL_REMOVED"; then
        apply_horizon_patch "$ROOT/patches/pixel-touch-controls.patch"
    fi
    if "$TOUCHPAD_REMOVED"; then
        apply_horizon_patch "$ROOT/patches/touchpad-layout.patch"
    fi
    if "$TOUCHPAD_HARDWARE_REMOVED"; then
        apply_horizon_patch "$ROOT/patches/touchpad-hardware-mode.patch"
    fi
    if "$TOUCHPAD_OPACITY_REMOVED"; then
        apply_horizon_patch "$ROOT/patches/touchpad-opacity.patch"
    fi
    if "$TOUCHPAD_MENU_REMOVED"; then
        apply_horizon_patch "$ROOT/patches/touchpad-menu.patch"
    fi
    if "$TOUCHPAD_INPUT_MODE_REMOVED"; then
        apply_horizon_patch "$ROOT/patches/touchpad-input-mode.patch"
    fi
}
trap restore_touch_overlay EXIT

# The touch overlay changes lines introduced by ios-all.patch. Remove that
# known overlay before checking the base patch, then reapply it below.
if apply_horizon_patch --reverse --check "$ROOT/patches/touchpad-input-mode.patch" 2>/dev/null; then
    apply_horizon_patch --reverse "$ROOT/patches/touchpad-input-mode.patch"
    TOUCHPAD_INPUT_MODE_REMOVED=true
fi
if apply_horizon_patch --reverse --check "$ROOT/patches/touchpad-menu.patch" 2>/dev/null; then
    apply_horizon_patch --reverse "$ROOT/patches/touchpad-menu.patch"
    TOUCHPAD_MENU_REMOVED=true
fi
if apply_horizon_patch --reverse --check "$ROOT/patches/touchpad-opacity.patch" 2>/dev/null; then
    apply_horizon_patch --reverse "$ROOT/patches/touchpad-opacity.patch"
    TOUCHPAD_OPACITY_REMOVED=true
fi
if apply_horizon_patch --reverse --check "$ROOT/patches/touchpad-hardware-mode.patch" 2>/dev/null; then
    apply_horizon_patch --reverse "$ROOT/patches/touchpad-hardware-mode.patch"
    TOUCHPAD_HARDWARE_REMOVED=true
fi
if apply_horizon_patch --reverse --check "$ROOT/patches/touchpad-layout.patch" 2>/dev/null; then
    apply_horizon_patch --reverse "$ROOT/patches/touchpad-layout.patch"
    TOUCHPAD_REMOVED=true
fi
if apply_horizon_patch --reverse --check "$ROOT/patches/pixel-touch-controls.patch" 2>/dev/null; then
    apply_horizon_patch --reverse "$ROOT/patches/pixel-touch-controls.patch"
    PIXEL_REMOVED=true
fi
if apply_horizon_patch --reverse --check "$ROOT/patches/mod-api-touch-input.patch" 2>/dev/null; then
    apply_horizon_patch --reverse "$ROOT/patches/mod-api-touch-input.patch"
    TOUCH_REMOVED=true
fi

if apply_horizon_patch --check "$ROOT/patches/ios-all.patch"; then
    apply_horizon_patch "$ROOT/patches/ios-all.patch"
elif apply_horizon_patch --reverse --check "$ROOT/patches/ios-all.patch"; then
    echo "iOS patch already applied"
else
    echo "iOS patch does not apply to $PIN" >&2
    exit 1
fi

# The mod API's touch hook: a hook declaration, its entry point and the call in
# the touch path. Optional mods may subscribe to it; the engine build does not
# require any particular package to be present. Applied on top of the iOS patch.
for patch in mod-api-touch-input pixel-touch-controls touchpad-layout touchpad-hardware-mode touchpad-opacity touchpad-menu touchpad-input-mode; do
    if apply_horizon_patch --check "$ROOT/patches/$patch.patch"; then
        apply_horizon_patch "$ROOT/patches/$patch.patch"
    elif apply_horizon_patch --reverse --check "$ROOT/patches/$patch.patch"; then
        echo "$patch already applied"
    else
        echo "patch $patch does not apply to $PIN" >&2
        exit 1
    fi
    case "$patch" in
        mod-api-touch-input) TOUCH_REMOVED=false ;;
        pixel-touch-controls) PIXEL_REMOVED=false ;;
        touchpad-layout) TOUCHPAD_REMOVED=false ;;
        touchpad-hardware-mode) TOUCHPAD_HARDWARE_REMOVED=false ;;
        touchpad-opacity) TOUCHPAD_OPACITY_REMOVED=false ;;
        touchpad-menu) TOUCHPAD_MENU_REMOVED=false ;;
        touchpad-input-mode) TOUCHPAD_INPUT_MODE_REMOVED=false ;;
    esac
done

# The experimental touch sprites are embedded by the renderer at build time.
mkdir -p "$HORIZON_DIR/crates/horizon-client-render/src/touch/assets"
cp -R "$ROOT/assets/bedrock-touch/." "$HORIZON_DIR/crates/horizon-client-render/src/touch/assets/"

echo "prepared $HORIZON_DIR at $PIN"
