"""Sample the compositor process clock and optional energy counters without polling."""

from contextlib import ExitStack, contextmanager
import ctypes as c
import os
from pathlib import Path
import re
import time


@contextmanager
def meter(source):
    if source.startswith("nvidia:"):
        index = int(source.removeprefix("nvidia:"))
        if not 0 <= index < 2**32:
            raise ValueError("invalid NVIDIA GPU index")
        nvml = c.CDLL("libnvidia-ml.so.1")

        def check(status):
            if status:
                nvml.nvmlErrorString.restype = c.c_char_p
                raise RuntimeError(f"{source}: {nvml.nvmlErrorString(status).decode()}")

        check(nvml.nvmlInit_v2())
        try:
            device = c.c_void_p()
            check(nvml.nvmlDeviceGetHandleByIndex_v2(c.c_uint(index), c.byref(device)))
            uuid = c.create_string_buffer(96)
            check(nvml.nvmlDeviceGetUUID(device, uuid, len(uuid)))

            def read():
                value = c.c_ulonglong()
                check(nvml.nvmlDeviceGetTotalEnergyConsumption(device, c.byref(value)))
                return value.value * 1000

            yield uuid.value.decode(), read
        finally:
            check(nvml.nvmlShutdown())
        return

    path = Path(source)
    if path.name == "energy_now":
        def discharge():
            if path.with_name("status").read_text().strip() != "Discharging":
                raise ValueError(f"{path}: battery must be discharging")
            # Remaining µWh decreases. Express consumption in µJ.
            return -int(path.read_text()) * 3600

        yield str(path.resolve()), discharge
    elif path.name == "energy_uj" or re.fullmatch(r"energy[0-9]+_input", path.name):
        yield str(path.resolve()), lambda: int(path.read_text())
    else:
        raise ValueError("expected nvidia:INDEX or path to energy_uj, energyN_input or energy_now")


def _energy(read):
    start = time.monotonic_ns()
    value = read()
    return {"at_ns": (start + time.monotonic_ns()) // 2, "uj": value}


def process_clock(pid):
    # clock_getcpuclockid returns an errno directly. The child stays alive for both reads.
    clock = c.c_int()
    error = c.CDLL(None).clock_getcpuclockid(pid, c.byref(clock))
    if error:
        raise OSError(error, os.strerror(error))
    return clock.value


@contextmanager
def interval(pid, sources, packages=None):
    with ExitStack() as stack:
        readers = {}
        for request in sources:
            source, read = stack.enter_context(meter(request))
            if source in readers:
                raise ValueError(f"duplicate meter: {source}")
            readers[source] = read
        for name, package in (packages or {}).items():
            if package["path"] in readers:
                raise ValueError(f"duplicate meter: {name}")
            readers[name] = lambda fd=package["fd"]: int(os.pread(fd, 64, 0))
        clock = process_clock(pid)
        counters = {name: {"start": _energy(read)} for name, read in readers.items()}
        cpu = time.clock_gettime_ns(clock)
        data = {"start_ns": time.monotonic_ns()}
        yield data
        data["end_ns"] = time.monotonic_ns()
        data["cpu_ns"] = time.clock_gettime_ns(clock) - cpu
        for name, read in readers.items():
            counters[name]["end"] = _energy(read)
        for name, package in (packages or {}).items():
            counters[name].update(path=package["path"], max_energy_range_uj=package["max_energy_range_uj"])
        data["energy"] = counters
