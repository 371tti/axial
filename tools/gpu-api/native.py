"""Record one host launch per (background, damage) with tinygrad 0.15.0."""
from contextlib import contextmanager
import ctypes as ct
from hashlib import sha256
import os
from pathlib import Path

from tinygrad import Device, Tensor, dtypes
from tinygrad.codegen.compile import compile_linear
from tinygrad.dtype import AddrSpace
from tinygrad.engine.realize import _buffer, get_runtime
from tinygrad.runtime import ops_nv
from nv_drm import drm, FLAGS, SIZE, W, H


def import_image(client, dmafd, dev):
    from tinygrad.runtime.ops_nv import nv_gpu as nv

    handle = drm(client, 0x2e, 'IIi', 0, 0, dmafd)[0]
    kind = drm(client, 0x4e, 'II', handle, 0)[1]
    assert kind == 0, 'requires an NVKMS object'
    control = os.open('/dev/nvidiactl', FLAGS)
    try:
        # Export this GEM handle into an empty RM fd, then import it into our device.
        private = ct.c_int(control)
        drm(client, 0x49, 'IIQQ', handle, 0, ct.addressof(private), ct.sizeof(private))
        params = nv.NV0000_CTRL_OS_UNIX_IMPORT_OBJECT_FROM_FD_PARAMS(fd=control)
        params.object.type = nv.NV0000_CTRL_OS_UNIX_EXPORT_OBJECT_TYPE_RM
        params.object.data.rmObject.hDevice = dev.nvdevice
        params.object.data.rmObject.hParent = dev.nvdevice
        iface = dev.iface
        iface.rm_control(iface.root, nv.NV0000_CTRL_CMD_OS_UNIX_IMPORT_OBJECT_FROM_FD, params)
        memory = params.object.data.rmObject.hObject
        assert memory
    finally:
        os.close(control)
    return iface._gpu_uvm_map(iface._alloc_gpu_vaddr(SIZE, alignment=SIZE), SIZE, memory)


def kernels(bake):
    # The second process uses an existing cubin for the exact same PTX and architecture.
    from tinygrad.runtime.support.compiler_cuda import NVPTXCompiler, PTXCompiler
    compile_ptx = NVPTXCompiler.compile

    def load(self, source):
        key = sha256(PTXCompiler.compile(self, source)).hexdigest()
        path = Path('kernels') / (key + '.cubin')
        if bake:
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(compile_ptx(self, source))
        return path.read_bytes()

    if not bake:
        NVPTXCompiler.__init__ = PTXCompiler.__init__
    NVPTXCompiler.compile = load


def record(images, region, profile, split):
    bg, fg = images[0][region], images[2][region]
    inv = 255 - (fg >> 24)
    result = 0
    for shift in (0, 8, 16, 24):
        front = (fg >> shift) & 255
        back = (bg >> shift) & 255
        channel = (front + (back * inv + 127) // 255) << shift
        if split:
            result |= channel  # The previous experiment materialized each intermediate Tensor.
        else:
            result = result | channel
    fn, externs = images[3][region].assign(result).export()
    program = compile_linear(fn, profile=profile)
    base = images[0].uop.storage_base
    assert base in externs
    for image in images[:2]:
        inputs = tuple(image.uop.storage_base if value is base else value for value in externs)
        link = Tensor.link(program, inputs)
        entry, = link.src
        call = entry.without_after
        runtime = get_runtime('CPU', call.body)
        assert not runtime.lvp and runtime.emulator is None and call.arg.hcq
        values = [call.scalar_arg(p).val if p.addrspace is AddrSpace.ALU else
                  _buffer(call.src[1 + p.arg.slot], inputs).ensure_allocated().get_buf('CPU')
                  for p in call.body.kernel_params]
        args = ct.create_string_buffer(len(values) * 8)
        runtime.packer.pack_into(args, 0, *values)
        stamps = (None, None)
        kernels = call.arg.hcq.kernels
        assert len(kernels) == (4 if split else 1)
        if profile:
            # Same slot layout and timestamp units as tinygrad.engine.realize.exec_hcq.
            indices = kernels[0][3][0], kernels[-1][3][1]
            slots = call.src[1].buffer.ensure_allocated().host
            stamps = tuple(slots.addr + i * 8 for i in indices)
        yield link, runtime, args, stamps


@contextmanager
def setup(lib, node, fds, bake, profile, api):
    assert 'NV2080_CTRL_CMD_PERF_BOOST' not in Path(ops_nv.__file__).read_text()
    assert ops_nv.NVDevice.ifaces == [ops_nv.NVKIface]
    kernels(bake)
    dev = Device['NV']
    assert type(dev.iface) is ops_nv.NVKIface and dev.arch == 'sm_89'
    assert dev.timestamp_divider == 1000
    pci = (Path('/sys/class/drm') / node.name / 'device').resolve().name
    card = Path('/proc/driver/nvidia/gpus') / pci / 'information'
    info = dict(line.split(':', 1) for line in card.read_text().splitlines() if ':' in line)
    assert int(info['Device Minor']) == dev.iface.gpu_minor
    client = os.open(node, FLAGS)
    storage = [import_image(client, fd, dev) for fd in fds]
    images = []
    for obj in storage:
        image = Tensor.empty(W * H, device='NV', dtype=dtypes.uint32).realize()
        image.uop.buffer.allocate(opaque=obj, external_ptr=obj.buf)
        images.append(image)
    lib.bind_command.argtypes = [ct.c_int] * 2 + [ct.c_void_p] * 4
    lib.bind_command.restype = lib.bind_sync.restype = None
    lib.bind_sync.argtypes = [ct.c_void_p] * 3 + [ct.c_int]
    # A full-width strip aligned to 8 rows is contiguous in the chosen block layout.
    start = (H // 2 - 16) * W
    keep = []
    for strip, region in enumerate([slice(None), slice(start, start + 32 * W)]):
        for which, (link, runtime, args, stamps) in enumerate(record(images, region, profile, api == 'native-4')):
            keep.append((link, runtime, args))
            lib.bind_command(which, strip, runtime.fxn, args, *stamps)
    dev.synchronize()
    put = dev.fifos['COMPUTE:0'].put_value.ensure_allocated()
    lib.bind_sync(dev.timeline.host.addr, put._buf, dev.error_state.host.addr, api == 'native-sleep')
    yield
    dev.synchronize()
    if not bake:
        maps = Path('/proc/self/maps').read_text()
        assert not any(lib in maps for lib in ('/libcuda', '/libnv', '/libvulkan', '/libEGL', '/libGL.'))
    for obj in storage:
        dev.iface.free(obj)
    os.close(client)
