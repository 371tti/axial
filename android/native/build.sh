#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/../.."
export ANDROID_NDK_ROOT=$1
bin="$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/bin"
for pair in aarch64:arm64-v8a x86_64:x86_64; do
    target=${pair%:*}-linux-android
    abi=${pair#*:}
    suffix=${target//-/_}
    cc="$bin/${target}29-clang"
    export "CC_$suffix=$cc" "CXX_$suffix=$cc++" "AR_$suffix=$bin/llvm-ar"
    export "CARGO_TARGET_${suffix^^}_LINKER=$cc"
    cargo rustc --locked --release --target "$target" -p axial-rd-android -- -C link-arg=-Wl,-z,max-page-size=16384
    install -Dm755 "${CARGO_TARGET_DIR:-target}/$target/release/libaxial_rd_android.so" "$2/$abi/libaxial_rd_android.so"
done
