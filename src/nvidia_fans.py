"""Embedded NVML bridge for static Linux builds, executed by isolated Python."""
import ctypes as c


class Fan(c.Structure):
    _fields_ = [("version", c.c_uint), ("index", c.c_uint), ("rpm", c.c_uint)]


# The application cannot dlopen the driver's glibc ABI from a static musl ELF.
# Emit only numeric indices and successful readings. The Rattle collector
# validates these independently and joins them to nvidia-smi by device index.
nv = c.CDLL("libnvidia-ml.so.1")
get_rpm = nv.nvmlDeviceGetFanSpeedRPM
get_rpm.argtypes = [c.c_void_p, c.POINTER(Fan)]
if nv.nvmlInit_v2() == 0:
    try:
        count = c.c_uint()
        if nv.nvmlDeviceGetCount_v2(c.byref(count)) == 0:
            for index in range(min(count.value, 8)):
                device = c.c_void_p()
                if nv.nvmlDeviceGetHandleByIndex_v2(index, c.byref(device)):
                    continue
                fans = c.c_uint()
                if nv.nvmlDeviceGetNumFans(device, c.byref(fans)):
                    continue
                for slot in range(min(fans.value, 16)):
                    info = Fan(c.sizeof(Fan) | (1 << 24), slot, 0)
                    if get_rpm(device, c.byref(info)) == 0:
                        print(index, slot, info.rpm)
    finally:
        nv.nvmlShutdown()
