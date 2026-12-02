#!/bin/sh
# Builds the gallery for OpenHarmony / HarmonyOS, packages the HAP, installs it on a connected
# device and starts it:
#   scripts/ohos.sh
#   scripts/ohos.sh --release
#   scripts/ohos.sh --log
# Needs `ohrs`, DevEco Studio (or Command Line Tools) and a signing config in
# `tools/mobile-gallery/ohos/build-profile.json5`. Set DEVECO_CONTENTS or DEVECO_SDK_HOME if
# DevEco Studio is not installed at `/Applications/DevEco-Studio.app/Contents`.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
ohos=$root/tools/mobile-gallery/ohos

if [ -z "${DEVECO_CONTENTS:-}" ]; then
    if [ -d "/Applications/DevEco-Studio.app/Contents" ]; then
        DEVECO_CONTENTS="/Applications/DevEco-Studio.app/Contents"
    elif [ -n "${DEVECO_SDK_HOME:-}" ] && [ -d "$(dirname "$DEVECO_SDK_HOME")/tools" ]; then
        DEVECO_CONTENTS="$(dirname "$DEVECO_SDK_HOME")"
    fi
fi

if [ -n "${DEVECO_CONTENTS:-}" ]; then
    if [ -z "${DEVECO_SDK_HOME:-}" ] || [ ! -d "$DEVECO_SDK_HOME" ]; then
        export DEVECO_SDK_HOME="$DEVECO_CONTENTS/sdk"
    fi
    export PATH="$DEVECO_CONTENTS/tools/node/bin:$DEVECO_CONTENTS/tools/hvigor/bin:$DEVECO_CONTENTS/tools/ohpm/bin:$DEVECO_SDK_HOME/default/openharmony/toolchains:$PATH"
fi

release_flag=""
show_log=0
for arg in "$@"; do
    case "$arg" in
        --release) release_flag="--release" ;;
        --log) show_log=1 ;;
    esac
done

cd "$root"
ohrs build -p cpui-mobile-gallery -a arm64 $release_flag --dist "$ohos/dist"

mkdir -p "$ohos/entry/libs/arm64-v8a"
cp "$ohos/dist/arm64-v8a/libcpui_gallery.so" "$ohos/entry/libs/arm64-v8a/libcpui_gallery.so"
cp "$ohos/dist/index.d.ts" "$ohos/entry/src/main/ets/types/libcpui_gallery/Index.d.ts"

cd "$ohos"
ohpm install --all
hvigorw assembleHap --mode module -p product=default --no-daemon

hap="$ohos/entry/build/default/outputs/default/entry-default-signed.hap"
if [ ! -f "$hap" ]; then
    echo "Signed HAP not found at $hap." >&2
    echo "Configure signingConfigs in tools/mobile-gallery/ohos/build-profile.json5 (e.g. via DevEco Studio) before installing." >&2
    exit 1
fi

bundle="${OHOS_BUNDLE:-com.ohos.ability_demo}"
hdc install -r "$hap"
hdc shell aa start -a EntryAbility -b "$bundle"
if [ "$show_log" = 1 ]; then
    hdc hilog | grep -iE "cpui|winit|softbuffer|NativeAbility|DefaultXComponent"
fi
