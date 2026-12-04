#!/bin/sh
set -eu

cd "$(dirname "$0")"
plugin_dir=$(pwd -P)

if [ "$(uname -s)" != Darwin ]; then
    printf '%s\n' "Build the macOS plug-ins on macOS." >&2
    exit 1
fi

arch=${MPOLY_ARCH:-$(uname -m)}
case "$arch" in
    arm64) rust_target=aarch64-apple-darwin ;;
    x86_64) rust_target=x86_64-apple-darwin ;;
    *) printf 'Unsupported macOS architecture: %s\n' "$arch" >&2; exit 1 ;;
esac

dpf_revision=4238e1c7f0351bbe488d79f0899c540543ac7583
dpf_dir=${DPF_PATH:-"$plugin_dir/target/DPF"}
if [ ! -d "$dpf_dir" ]; then
    mkdir -p "$dpf_dir"
    git -C "$dpf_dir" init --quiet
    git -C "$dpf_dir" remote add origin https://github.com/DISTRHO/DPF.git
fi
if ! git -C "$dpf_dir" cat-file -e "$dpf_revision^{commit}" 2>/dev/null; then
    git -C "$dpf_dir" fetch --depth=1 origin "$dpf_revision"
fi
if [ "$(git -C "$dpf_dir" rev-parse --verify HEAD 2>/dev/null || true)" != "$dpf_revision" ]; then
    if [ -n "${DPF_PATH:-}" ]; then
        printf 'DPF_PATH must point to the pinned DPF revision %s\n' "$dpf_revision" >&2
        exit 1
    fi
    git -C "$dpf_dir" checkout --quiet --detach "$dpf_revision"
fi
dpf_dir=$(cd "$dpf_dir" && pwd -P)

artifact_dir="$plugin_dir/target/macos-$arch"
rust_build_dir="$plugin_dir/target/rust"
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-11.0}
cargo build --release --locked --target "$rust_target" --target-dir "$rust_build_dir"
CXXFLAGS="-arch $arch ${CXXFLAGS:-}" LDFLAGS="-arch $arch ${LDFLAGS:-}" make \
    DPF_PATH="$dpf_dir" \
    DPF_BUILD_DIR="$artifact_dir/obj" \
    DPF_TARGET_DIR="$artifact_dir" \
    RUST_LIBRARY="$rust_build_dir/$rust_target/release/libmpoly_instrument.a"

vst_plist="$artifact_dir/M-poly.vst3/Contents/Info.plist"
au_plist="$artifact_dir/M-poly.component/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier studio.moltipoly.plugin.vst3" "$vst_plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion 0.1.0" "$vst_plist"
if /usr/libexec/PlistBuddy -c "Print :AudioComponents:0:resourceUsage" "$au_plist" >/dev/null 2>&1; then
    /usr/libexec/PlistBuddy -c "Delete :AudioComponents:0:resourceUsage" "$au_plist"
fi
if ! /usr/libexec/PlistBuddy -c "Set :AudioComponents:0:sandboxSafe true" "$au_plist" 2>/dev/null; then
    /usr/libexec/PlistBuddy -c "Add :AudioComponents:0:sandboxSafe bool true" "$au_plist"
fi

for bundle in "$artifact_dir/M-poly.vst3" "$artifact_dir/M-poly.component"; do
    mkdir -p "$bundle/Contents/Resources"
    cp "$dpf_dir/LICENSE" "$bundle/Contents/Resources/DISTRHO-Plugin-Framework-LICENSE.txt"
    codesign --force --sign - --timestamp=none "$bundle"
    codesign --verify --strict "$bundle"
    printf '%s\n' "$bundle"
done
