"""List the HID++ 2.0 features of a Logitech G815 (046D:C33F) on Windows.

Read-only: Keyboard.call() refuses anything outside READ_ONLY, so this script
cannot change settings, write profiles or enter firmware-update mode.
It opens only vendor-defined collections, so it never sees keystrokes.
Standard library only. Usage: python hidpp_features.py
"""
import ctypes as C
import queue
import sys
import threading
import time
from ctypes import wintypes as W

VID, PID = 0x046D, 0xC33F
DEVICE_INDEX = 0xFF  # a directly wired device
SOFTWARE_ID = 0x0A   # echoed in replies, tells ours apart from other software's

ROOT, FEATURE_SET, FW_INFO, DEVICE_NAME = 0x0000, 0x0001, 0x0003, 0x0005
READ_ONLY = {
    (ROOT, 0), (ROOT, 1),                # getFeature, ping / protocol version
    (FEATURE_SET, 0), (FEATURE_SET, 1),  # getCount, getFeatureID
    (FW_INFO, 0), (FW_INFO, 1),          # getEntityCount, getFwInfo
    (DEVICE_NAME, 0), (DEVICE_NAME, 1),  # getNameLength, getName
}

# Community-documented names. Anything missing prints as "unknown".
NAMES = {
    0x0000: "Root", 0x0001: "Feature set", 0x0002: "Feature info",
    0x0003: "Firmware info", 0x0005: "Device name and type",
    0x0007: "Device friendly name", 0x0008: "Keep alive",
    0x0020: "Config change", 0x0021: "Unique ID",
    0x00C0: "DFU control", 0x00C1: "DFU control", 0x00C2: "DFU control (signed)",
    0x00C3: "DFU control", 0x00D0: "DFU",
    0x1000: "Battery status", 0x1802: "Device reset",
    0x1B04: "Reprogrammable controls v4", 0x1E00: "Enable hidden features",
    0x40A0: "Fn inversion", 0x4100: "Encryption", 0x4220: "Lock key state",
    0x4521: "Disable keys", 0x4522: "Disable keys by usage",
    0x4540: "Keyboard layout",
    0x8010: "G-keys", 0x8020: "M-keys", 0x8030: "MR key",
    0x8040: "Brightness control", 0x8060: "Report rate",
    0x8070: "Color LED effects", 0x8071: "RGB effects",
    0x8080: "Per-key lighting v1", 0x8081: "Per-key lighting v2",
    0x8100: "Onboard profiles",
}
FLAGS = ((0x80, "obsolete"), (0x40, "hidden"), (0x20, "engineering"))

ERRORS = {1: "unknown", 2: "invalid argument", 3: "out of range",
          4: "hardware error", 5: "not allowed / internal",
          6: "invalid feature index", 7: "invalid function",
          8: "busy", 9: "unsupported"}


class HidppError(Exception):
    pass


# --- Windows HID plumbing -------------------------------------------------

class GUID(C.Structure):
    _fields_ = [("a", W.DWORD), ("b", W.WORD), ("c", W.WORD), ("d", C.c_ubyte * 8)]


class InterfaceData(C.Structure):
    _fields_ = [("cbSize", W.DWORD), ("guid", GUID), ("flags", W.DWORD),
                ("reserved", C.c_size_t)]


class Attributes(C.Structure):
    _fields_ = [("Size", W.ULONG), ("VendorID", W.USHORT),
                ("ProductID", W.USHORT), ("Version", W.USHORT)]


class Caps(C.Structure):
    _fields_ = [("Usage", W.USHORT), ("UsagePage", W.USHORT),
                ("InputLen", W.USHORT), ("OutputLen", W.USHORT),
                ("FeatureLen", W.USHORT), ("rest", W.USHORT * 27)]


k32 = C.WinDLL("kernel32", use_last_error=True)
hid = C.WinDLL("hid", use_last_error=True)
setup = C.WinDLL("setupapi", use_last_error=True)
INVALID = C.c_void_p(-1).value
GENERIC_READ, GENERIC_WRITE = 0x80000000, 0x40000000


def declare(fn, restype, *argtypes):
    fn.restype, fn.argtypes = restype, argtypes


declare(k32.CreateFileW, C.c_void_p, W.LPCWSTR, W.DWORD, W.DWORD, C.c_void_p,
        W.DWORD, W.DWORD, C.c_void_p)
declare(k32.CloseHandle, W.BOOL, C.c_void_p)
declare(k32.CancelIoEx, W.BOOL, C.c_void_p, C.c_void_p)
declare(k32.ReadFile, W.BOOL, C.c_void_p, C.c_void_p, W.DWORD,
        C.POINTER(W.DWORD), C.c_void_p)
declare(k32.WriteFile, W.BOOL, C.c_void_p, C.c_void_p, W.DWORD,
        C.POINTER(W.DWORD), C.c_void_p)
declare(hid.HidD_GetHidGuid, None, C.POINTER(GUID))
declare(hid.HidD_GetAttributes, C.c_ubyte, C.c_void_p, C.POINTER(Attributes))
declare(hid.HidD_GetPreparsedData, C.c_ubyte, C.c_void_p, C.POINTER(C.c_void_p))
declare(hid.HidD_FreePreparsedData, C.c_ubyte, C.c_void_p)
declare(hid.HidP_GetCaps, C.c_long, C.c_void_p, C.POINTER(Caps))
declare(setup.SetupDiGetClassDevsW, C.c_void_p, C.POINTER(GUID), W.LPCWSTR,
        W.HWND, W.DWORD)
declare(setup.SetupDiEnumDeviceInterfaces, W.BOOL, C.c_void_p, C.c_void_p,
        C.POINTER(GUID), W.DWORD, C.POINTER(InterfaceData))
declare(setup.SetupDiGetDeviceInterfaceDetailW, W.BOOL, C.c_void_p,
        C.POINTER(InterfaceData), C.c_void_p, W.DWORD, C.POINTER(W.DWORD),
        C.c_void_p)
declare(setup.SetupDiDestroyDeviceInfoList, W.BOOL, C.c_void_p)


def hid_paths():
    guid = GUID()
    hid.HidD_GetHidGuid(C.byref(guid))
    devs = setup.SetupDiGetClassDevsW(C.byref(guid), None, None, 0x12)
    if devs == INVALID:
        raise C.WinError(C.get_last_error())
    try:
        index = 0
        while True:
            item = InterfaceData(cbSize=C.sizeof(InterfaceData))
            if not setup.SetupDiEnumDeviceInterfaces(
                    devs, None, C.byref(guid), index, C.byref(item)):
                return
            index += 1
            need = W.DWORD()
            setup.SetupDiGetDeviceInterfaceDetailW(
                devs, C.byref(item), None, 0, C.byref(need), None)
            if not need.value:
                continue
            buf = C.create_string_buffer(need.value)
            C.cast(buf, C.POINTER(W.DWORD))[0] = 8 if C.sizeof(C.c_void_p) == 8 else 6
            if setup.SetupDiGetDeviceInterfaceDetailW(
                    devs, C.byref(item), buf, need, None, None):
                yield C.wstring_at(C.addressof(buf) + 4)
    finally:
        setup.SetupDiDestroyDeviceInfoList(devs)


def open_path(path, access):
    handle = k32.CreateFileW(path, access, 3, None, 3, 0, None)
    return None if handle in (None, INVALID) else handle


def find_collections():
    """Return [(path, Caps)] for the keyboard's vendor-defined collections."""
    found = []
    for path in hid_paths():
        handle = open_path(path, 0)  # no access rights: metadata only
        if handle is None:
            continue
        try:
            attrs = Attributes(Size=C.sizeof(Attributes))
            if not hid.HidD_GetAttributes(handle, C.byref(attrs)):
                continue
            if (attrs.VendorID, attrs.ProductID) != (VID, PID):
                continue
            parsed = C.c_void_p()
            if not hid.HidD_GetPreparsedData(handle, C.byref(parsed)):
                continue
            caps = Caps()
            hid.HidP_GetCaps(parsed, C.byref(caps))
            hid.HidD_FreePreparsedData(parsed)
            if caps.UsagePage >= 0xFF00:
                found.append((path, caps))
        finally:
            k32.CloseHandle(handle)
    return found


# --- HID++ ----------------------------------------------------------------

class Keyboard:
    REPORT_IDS = {7: 0x10, 20: 0x11}  # output length -> HID++ report ID
    allowed = READ_ONLY

    def __init__(self, collections):
        self.replies = queue.Queue()
        self.events = queue.Queue()  # key notices, other programs' replies, None = unplugged
        self.readers = []
        self.index = {ROOT: 0}
        self.writer = None
        # Prefer 20-byte long reports.
        for path, caps in sorted(collections, key=lambda c: c[1].OutputLen != 20):
            if self.writer is None and caps.OutputLen in self.REPORT_IDS:
                self.writer = open_path(path, GENERIC_WRITE)
                self.out_len = caps.OutputLen
            if caps.InputLen:
                # Separate handle: a blocked read would stall writes on a shared one.
                reader = open_path(path, GENERIC_READ)
                if reader is not None:
                    self.readers.append(reader)
                    threading.Thread(target=self._read, args=(reader, caps.InputLen),
                                     daemon=True).start()
        if self.writer is None:
            raise HidppError("no writable HID++ collection (7- or 20-byte reports)")

    def _read(self, handle, length):
        buf, got = C.create_string_buffer(length), W.DWORD()
        while k32.ReadFile(handle, buf, length, C.byref(got), None):
            r = buf.raw[:got.value]
            if len(r) < 7 or r[0] not in (0x10, 0x11, 0x12) or r[1] != DEVICE_INDEX:
                continue
            tag = r[4] if r[2] in (0x8F, 0xFF) else r[3]  # errors echo the tag one byte later
            (self.replies if tag & 0x0F == SOFTWARE_ID else self.events).put(r)
        self.events.put(None)

    def close(self):
        for handle in self.readers:
            k32.CancelIoEx(handle, None)
            k32.CloseHandle(handle)
        if self.writer is not None:
            k32.CloseHandle(self.writer)
        self.readers, self.writer = [], None

    def call(self, feature, function, *params, timeout=1.0):
        if (feature, function) not in self.allowed:
            raise PermissionError(f"0x{feature:04X} fn {function} is not allowlisted")
        feature_index = self.index[feature]
        tag = function << 4 | SOFTWARE_ID
        packet = bytes([self.REPORT_IDS[self.out_len], DEVICE_INDEX,
                        feature_index, tag, *params]).ljust(self.out_len, b"\0")
        while not self.replies.empty():
            self.replies.get_nowait()
        wrote = W.DWORD()
        if not k32.WriteFile(self.writer, packet, len(packet), C.byref(wrote), None):
            raise C.WinError(C.get_last_error())
        deadline = time.monotonic() + timeout
        while (left := deadline - time.monotonic()) > 0:
            try:
                r = self.replies.get(timeout=left)
            except queue.Empty:
                break
            if r[2] == feature_index and r[3] == tag:
                return r[4:]
            if r[2] in (0x8F, 0xFF) and r[3] == feature_index and r[4] == tag:
                raise HidppError(f"device error {r[5]} ({ERRORS.get(r[5], '?')})")
        raise HidppError("no reply (timeout)")

    def locate(self, feature):
        """Look up a feature's index; False if the device lacks it."""
        reply = self.call(ROOT, 0, feature >> 8, feature & 0xFF)
        if reply[0]:
            self.index[feature] = reply[0]
        return bool(reply[0])


def print_identity(kb):
    if kb.locate(DEVICE_NAME):
        length, name = kb.call(DEVICE_NAME, 0)[0], b""
        while len(name) < length:
            chunk = kb.call(DEVICE_NAME, 1, len(name))[:length - len(name)]
            if not chunk:
                break
            name += chunk
        print("Name:    ", name.decode("ascii", "replace").rstrip("\0"))
    if kb.locate(FW_INFO):
        for entity in range(kb.call(FW_INFO, 0)[0]):
            r = kb.call(FW_INFO, 1, entity)
            kind = {0: "firmware", 1: "bootloader", 2: "hardware"}.get(r[0] & 0xF, "other")
            prefix = r[1:4].decode("ascii", "replace").strip("\0 ")
            print(f"Entity {entity}:  {kind:<10} {prefix} {r[4]:02X}.{r[5]:02X} "
                  f"build {r[6]:02X}{r[7]:02X}")


def main():
    collections = find_collections()
    if not collections:
        sys.exit("G815 vendor collections not found. Is the keyboard plugged in?")
    for _, caps in collections:
        print(f"Collection: usage {caps.UsagePage:04X}:{caps.Usage:04X}, "
              f"in {caps.InputLen}, out {caps.OutputLen}, feature {caps.FeatureLen}")
    kb = Keyboard(collections)
    major, minor, echo = kb.call(ROOT, 1, 0, 0, 0x5A)[:3]
    if echo != 0x5A:
        raise HidppError("ping was not echoed")
    print(f"HID++:    {major}.{minor}")
    print_identity(kb)

    if not kb.locate(FEATURE_SET):
        raise HidppError("device has no feature-set feature")
    count = kb.call(FEATURE_SET, 0)[0]  # excludes Root
    print(f"\n{count + 1} features\n{'Idx':<5}{'ID':<8}{'Ver':<5}{'Name':<30}Flags")
    for i in range(count + 1):
        try:
            r = kb.call(FEATURE_SET, 1, i)
        except HidppError as e:
            print(f"{i:<5}{e}")
            continue
        fid = r[0] << 8 | r[1]
        flags = ", ".join(name for bit, name in FLAGS if r[2] & bit)
        print(f"{i:<5}0x{fid:04X}  {r[3]:<5}{NAMES.get(fid, 'unknown'):<30}{flags}")


if __name__ == "__main__":
    try:
        main()
    except (HidppError, OSError) as e:
        sys.exit(f"Error: {e}")
