"""Build the three backends and the common measurement loop out of tree."""
import json
from pathlib import Path
import shlex
import struct
import subprocess as sp
import sys

root = Path(__file__).resolve().parent
out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=True)
with (out / 'shaders.h').open('w') as gl, (out / 'spirv.h').open('w') as vk:
    for name, shader in [('vertex', 'quad.vert'), ('fragment', 'quad.frag')]:
        source = root / shader
        print(f'static const char *{name}_source = {json.dumps(source.read_text())};', file=gl)
        binary = sp.check_output(['glslc', '--target-env=vulkan1.3', source, '-o', '-'])
        words = ','.join(hex(v) for (v,) in struct.iter_unpack('<I', binary))
        print(f'static const uint32_t {name}_spv[] = {{{words}}};', file=vk)

for backend, libs in [('gl', 'epoxy gbm libdrm egl'), ('vk', 'vulkan libdrm'), ('native', ''), ('loop', '')]:
    flags = sp.check_output(['pkg-config', '--cflags', '--libs', *libs.split()], text=True) if libs else ''
    sp.run(['cc', '-std=gnu11', '-O3', '-fPIC', '-shared', '-Wall', '-Wextra', '-Werror', '-I', out,
            root / (backend + '.c'), '-o', out / (backend + '.so'), *shlex.split(flags)], check=True)
