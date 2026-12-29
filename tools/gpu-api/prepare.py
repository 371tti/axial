"""Unpack the two pinned wheels into an empty trial directory. No system install."""
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from urllib.request import urlopen
from zipfile import ZipFile


def wheel(path, digest):
    with urlopen('https://files.pythonhosted.org/packages/' + path, timeout=60) as response:
        data = response.read()
    if sha256(data).hexdigest() != digest:
        raise ValueError('unexpected wheel contents')
    return ZipFile(BytesIO(data))


package = Path('pkg')
package.mkdir()
with wheel('f2/98/6211a86d938585a2f60c53f605915e2c47dee2d27241d7fb80850273c1e2/'
           'tinygrad-0.15.0-py3-none-any.whl',
           '5b6052fe66c86ecbbcdc1ab8a38e3b7f71dbb8f38f598e5e1016f0523c3ec8c3') as archive:
    archive.extractall(package)
# Restrict the private copy to the installed kernel interface and ordinary power policy.
path = package / 'tinygrad/runtime/ops_nv.py'
source = path.read_text()
start = source.index("    self.iface.rm_control(self.subdevice, nv_gpu.NV2080_CTRL_CMD_PERF_BOOST")
end = source.index("    vaspace_params =", start)
source = source[:start] + source[end:]
path.write_text(source.replace("ifaces = [NVKIface, PCIIface, MOCKIface]", "ifaces = [NVKIface]"))

lib = Path('lib')
lib.mkdir()
with wheel('46/0c/c75bbfb967457a0b7670b8ad267bfc4fffdf341c074e0a80db06c24ccfd4/'
           'nvidia_nvjitlink_cu12-12.9.86-py3-none-manylinux2010_x86_64.manylinux_2_12_x86_64.whl',
           'e3f1171dbdc83c5932a45f0f4c99180a70de9bd2718c1ab77d14104f6d7147f9') as archive:
    archive.extractall(lib)
name, = lib.rglob('libnvJitLink.so.12')
(lib / 'libnvJitLink.so').symlink_to(name.relative_to(lib))
