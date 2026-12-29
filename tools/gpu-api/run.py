"""Run from the RAM-backed build directory, one GPU worker at a time."""
from contextlib import contextmanager
import ctypes as ct
import json
import os
from pathlib import Path
import socket
import subprocess
import sys

from nv_drm import allocate, drm, FLAGS, W, H

HZ = 165
TRIALS = 3
CASES = ['gl', 'vk', 'native', 'vk-record', 'native-4', 'native-sleep']
PROFILES = ['gl', 'vk', 'native', 'native-4']
CHECKS = [(0, 1, 0), (0, 0, 1), (1, 1, 2), (0, 1, 1), (1, 0, 3)]


def prepare(gl, w, h):
    import numpy as np

    rng = np.random.default_rng(20261229)
    bg0, bg1, fg = rng.integers(256, size=(3, w * h, 4), dtype=np.uint8)
    bg0[:, 3] = bg1[:, 3] = 255
    fg[:, :3] = (fg[:, :3].astype(np.uint16) * fg[:, 3:] + 127) // 255
    for i, pixels in enumerate((bg0, bg1, fg)):
        if gl.upload(i, pixels.tobytes()):
            raise RuntimeError('input upload failed')

    def blend(bg):
        back = (bg.astype(np.uint16) * (255 - fg[:, 3:]) + 127) // 255
        return (fg + back).astype(np.uint8).tobytes()

    guard = bytes([0x53]) * (w * h * 4)
    start = (h // 2 - 16) * w * 4
    end = start + 32 * w * 4
    a, b = blend(bg0), blend(bg1)
    return guard, [guard[:start] + a[start:end] + guard[end:],
                   a, a[:start] + b[start:end] + a[end:], b]


def verify(channel, index):
    channel.sendall(bytes([index]))
    if channel.recv(1) != b'+':
        raise RuntimeError('producer did not verify the image')


@contextmanager
def setup(api, node, fds, profile=False, bake=False):
    lib = ct.CDLL('./' + api.split('-')[0] + '.so')
    lib.gpu_ns.restype = ct.c_int64
    if api.startswith('native'):
        os.environ['PARALLEL'] = '0'  # Resolve offline kernels in this process.
        import native
        with native.setup(lib, node, fds, bake, profile, api):
            yield lib
    else:
        lib.teardown.restype = None
        if lib.setup(os.fsencode(node), W, H, (ct.c_int * 4)(*fds), profile, api == 'vk-record'):
            raise RuntimeError(f'{api} setup failed')
        try:
            yield lib
        finally:
            lib.teardown()


def frame(lib, bg, strip, profile):
    if lib.submit(bg, strip) or lib.wait_done():
        raise RuntimeError(f'frame failed {bg=} {strip=}')
    if profile and lib.gpu_ns() <= 0:
        raise RuntimeError('GPU timer failed')


def collect(api, trial, strip, profile, lib):
    # An odd frame count leaves background 1 visible, different from the warmup.
    count = HZ | 1
    samples = ((ct.c_int64 * 6) * count)()
    loop = ct.CDLL('./loop.so')
    loop.measure.argtypes = [ct.c_void_p] * 3 + [ct.c_int] * 3 + [ct.c_void_p]
    loop.measure.restype = ct.c_int64
    submit, wait = (lib.submit, lib.wait_done) if lib else (loop.no_submit, loop.no_wait)
    cpu = loop.measure(submit, wait, lib.gpu_ns if profile else None, strip, HZ, count, samples)
    if cpu < 0:
        raise RuntimeError('timed submission, wait or GPU timer failed')
    return dict(api=api, trial=trial, width=W, height=H, hz=HZ, strip=strip,
                profile=profile, cpu=cpu, samples=list(map(list, samples)))


def worker(node, mode, api, trial, profile, fds, channel):
    with setup(api, node, fds, profile, mode == 'bake') as lib:
        for bg, strip, expected in CHECKS:
            frame(lib, bg, strip, profile)
            verify(channel, expected)
        if mode == 'measure':
            for strip in (trial % 2, 1 - trial % 2):
                frame(lib, 0, 0, profile)
                result = collect(api, trial, strip, profile, lib)
                verify(channel, 2 if strip else 3)
                print(json.dumps(result), flush=True)


def trial_run(gl, node, mode, api, trial, profile, fds, guard, reference):
    print(mode, trial, api, 'gpu' if profile else 'cpu', file=sys.stderr, flush=True)
    if gl.upload(3, guard):
        raise RuntimeError('initialization failed')
    actual = ct.create_string_buffer(len(guard))
    parent, child = socket.socketpair()
    with parent, child:
        parent.settimeout(30)
        args = [sys.executable, '-Bu', __file__, node, mode, api, trial, int(profile), *fds, child.fileno()]
        with subprocess.Popen(list(map(str, args)), pass_fds=[*fds, child.fileno()]) as proc:
            child.close()
            try:
                for _ in range(len(CHECKS) + (2 if mode == 'measure' else 0)):
                    message = parent.recv(1)
                    if not message:
                        raise RuntimeError('worker exited before verification')
                    if gl.download(3, actual) or actual.raw != reference[message[0]]:
                        raise RuntimeError(f'image {message[0]} mismatch')
                    parent.sendall(b'+')
                if proc.wait(timeout=10):
                    raise RuntimeError('worker failed')
            except BaseException:
                proc.kill()
                raise
    if mode != 'measure':
        print(f'{mode} {api} {profile=} {W}x{H} passed')


def run(node, mode):
    owner = os.open(node, FLAGS)
    caps = drm(owner, 0x43, '9I', *([0] * 9))
    assert caps[3:7] == (1, 6, 2, 1)
    fds = [allocate(owner) for _ in range(4)]
    with setup('gl', node, fds) as gl:
        guard, reference = prepare(gl, W, H)
        for profile, cases in [(False, CASES), (True, PROFILES)]:
            for trial in range(TRIALS if mode == 'measure' else 1):
                if not profile and mode == 'measure':
                    print(json.dumps(collect('empty', trial, 0, False, None)), flush=True)
                offset = trial * len(cases) // TRIALS
                order = ['native', 'native-4'] if mode == 'bake' else cases[offset:] + cases[:offset]
                for api in order:
                    trial_run(gl, node, mode, api, trial, profile, fds, guard, reference)
    for fd in [*fds, owner]:
        os.close(fd)


if __name__ == '__main__':
    if not __debug__ or len(sys.argv) not in (3, 11) or sys.argv[2] not in ('bake', 'check', 'measure'):
        raise SystemExit('python3 -Bu run.py /dev/dri/renderD129 bake|check|measure')
    node = Path(sys.argv[1]).resolve(strict=True)
    sysdev = Path('/sys/class/drm') / node.name / 'device'
    assert node.parent == Path('/dev/dri') and node.name.startswith('renderD')
    assert (sysdev / 'vendor').read_text().strip() == '0x10de'
    assert (sysdev / 'driver/module/version').read_text().strip() == '620.85.02'
    assert os.uname().machine == 'x86_64'
    if len(sys.argv) == 3:
        run(node, sys.argv[2])
    else:
        trial, profile, *fds = map(int, sys.argv[4:10])
        assert sys.argv[3] in (PROFILES if profile else CASES)
        worker(node, sys.argv[2], sys.argv[3], trial, bool(profile), fds, socket.socket(fileno=int(sys.argv[10])))
