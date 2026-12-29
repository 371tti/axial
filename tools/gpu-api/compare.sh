#!/bin/bash
# Run from a private tmpfs directory, first check and only then measure.
set -euo pipefail
lab=$(dirname "$(realpath "$0")")
node=/dev/dri/renderD129
[[ $(stat -f -c %T .) == tmpfs ]] || { echo "Run from a RAM disk" >&2; exit 1; }
export HOME="$PWD/home" TMPDIR="$PWD/tmp" XDG_RUNTIME_DIR="$PWD/xdg" XDG_CACHE_HOME="$PWD/cache"
export XDG_CONFIG_HOME="$HOME/config" PYTHONNOUSERSITE=1 __GL_SHADER_DISK_CACHE_PATH="$XDG_CACHE_HOME"
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/nvidia_icd.json
export __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/10_nvidia.json
export DEV=NVK+NV:PTX PROFILE=0 DEBUG=0 CACHELEVEL=0 PYTHONPATH="$PWD/native/pkg"
unset LD_LIBRARY_PATH VK_INSTANCE_LAYERS
manifest() {
    (cd "$lab" && sha256sum *.c *.py quad.* compare.sh)
    sha256sum bin/*.so bin/kernels/*.cubin
    find native/pkg -type f -name '*.py' -print0 | sort -z | xargs -0 sha256sum
}
case "$1" in
    check)
        mkdir -p -m700 home tmp xdg cache native
        if [[ ! -d native/pkg ]]; then (cd native && python3 -B "$lab/prepare.py"); fi
        mkdir bin
        python3 -B "$lab/build.py" bin
        (cd bin
         LD_LIBRARY_PATH="$PWD/../native/lib" python3 -Bu "$lab/run.py" "$node" bake
         VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LAYER_VALIDATE_SYNC=1 \
             python3 -Bu "$lab/run.py" "$node" check
        ) 2>&1 | tee check.log
        if grep -Eq 'VUID-|Validation Error|ERROR / SPEC|SYNC-HAZARD' check.log; then exit 1; fi
        manifest > inputs.sha256
        ;;
    measure)
        test ! -e samples.jsonl
        manifest | cmp inputs.sha256 -
        (cd bin && python3 -Bu "$lab/run.py" "$node" measure) > samples.partial
        manifest | cmp inputs.sha256 -
        python3 -B "$lab/report.py" < samples.partial > trials.csv
        mv samples.partial samples.jsonl
        ;;
    *) echo 'expected check or measure' >&2; exit 1 ;;
esac
