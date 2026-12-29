"""NVIDIA 620.85.02, x86-64. Private uncompressed block-linear DMA-BUFs."""
from fcntl import ioctl
import os
import struct

W, H = 3840, 2160
SIZE = 1 << (4 * W * H - 1).bit_length()
FLAGS = os.O_RDWR | os.O_CLOEXEC


def drm(fd, number, layout, *args):
    # DRM_IOWR. Linux drm.h and NVIDIA 620.85.02 nv_drm_common_ioctl.h.
    buf = bytearray(struct.pack('=' + layout, *args))
    ioctl(fd, 0xc0006400 | (len(buf) << 16) | number, buf)
    return struct.unpack('=' + layout, buf)


def allocate(owner):
    # NVKMS, NO_SCANOUT. Pass only the PRIME fd.
    handle, tiled, compressed, _, size, _, _ = drm(owner, 0x4b, 'IBBHQII', 0, 1, 0, 0, SIZE, 1, 0)
    assert tiled and not compressed and size == SIZE
    return drm(owner, 0x2d, 'IIi', handle, FLAGS, -1)[2]
