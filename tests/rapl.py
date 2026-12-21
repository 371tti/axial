"""Open CPU package counters once, before any benchmark processes start."""

from contextlib import contextmanager
import os
from pathlib import Path
import re
import socket
import subprocess


def packages(root=Path("/sys/class/powercap")):
    # The MSR and MMIO interfaces can both expose the same physical package.
    zones = {}
    for driver in ("intel-rapl", "intel-rapl-mmio"):
        for zone in sorted(root.glob(f"{driver}:*")):
            if not zone.name.removeprefix(driver + ":").isdigit():
                continue
            name = (zone / "name").read_text().strip()
            if re.fullmatch(r"package-\d+(?:-die-\d+)?", name):
                zones.setdefault(name, zone)
    if not zones:
        raise ValueError("no CPU package energy counters under /sys/class/powercap")
    return zones


# The privileged process imports no project code and exits after sending read-only FDs.
_OPEN = r"""
import os, re, socket, sys
fds = []
for zone in sys.argv[1:]:
    if not re.fullmatch(r"intel-rapl(?:-mmio)?:[0-9]+", zone):
        raise SystemExit("invalid RAPL zone")
    fds.append(os.open("/sys/class/powercap/" + zone + "/energy_uj", os.O_RDONLY))
socket.send_fds(socket.socket(fileno=1), [b"R"], fds)
"""


def _sudo_open(zones):
    reader, writer = socket.socketpair()
    with reader:
        with writer:
            command = ["sudo", "--", "/usr/bin/python3", "-IS", "-c", _OPEN,
                       *(zone.name for zone in zones)]
            if subprocess.run(command, stdout=writer).returncode:
                raise PermissionError("could not open RAPL counters with sudo. Run from a terminal")
        _, fds, _, _ = socket.recv_fds(reader, 1, len(zones), socket.MSG_CMSG_CLOEXEC)
    if len(fds) != len(zones):
        for fd in fds:
            os.close(fd)
        raise OSError("sudo did not return every CPU energy counter")
    return fds


@contextmanager
def open_packages(sudo):
    zones = packages()
    fds = []
    try:
        if sudo:
            fds = _sudo_open(zones.values())
        else:
            for zone in zones.values():
                try:
                    fds.append(os.open(zone / "energy_uj", os.O_RDONLY))
                except PermissionError as error:
                    raise PermissionError(f"{error}. Use --energy cpu:sudo to open CPU counters") from error
        meters = {}
        for (name, zone), fd in zip(zones.items(), fds, strict=True):
            limit = int((zone / "max_energy_range_uj").read_text())
            if limit <= 0:
                raise ValueError(f"{zone}: invalid RAPL counter range")
            meters[f"cpu:{name} ({zone.name})"] = {
                "fd": fd, "path": str((zone / "energy_uj").resolve()), "max_energy_range_uj": limit,
            }
        yield meters
    finally:
        for fd in fds:
            os.close(fd)
