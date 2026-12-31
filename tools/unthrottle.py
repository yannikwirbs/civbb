"""Lets the builds and tests of this repo run at full speed, behind the owner's programs (ADR 0326).

    python tools/unthrottle.py <seconds>   # what `context.py awake` does beside keeping the PC awake

Five times a second it looks for new processes whose program lies in the repo, its `target`, cargo's, rustup's or MSVC's
folder, opts them out of Windows' power throttling and lowers their priority class from normal to below normal. Cargo,
the client, the node and the hub keep theirs: what cargo starts inherits it, and `cargo run` may be the owner's.
"""
import ctypes
import os
import re
import sys
import time
from ctypes import wintypes as w

SET_INFORMATION, QUERY_LIMITED = 0x0200, 0x1000
POWER_THROTTLING = 4
NORMAL, BELOW_NORMAL = 0x20, 0x4000
KEEPS_CLASS = re.compile(r"^(cargo|civbb-(client|node|hub))\.exe$")


class State(ctypes.Structure):
    _fields_ = [("version", w.ULONG), ("control", w.ULONG), ("state", w.ULONG)]


def kernel32():
    k = ctypes.WinDLL("kernel32")
    for name, result, arguments in (
        ("K32EnumProcesses", w.BOOL, [ctypes.POINTER(w.DWORD), w.DWORD, ctypes.POINTER(w.DWORD)]),
        ("OpenProcess", w.HANDLE, [w.DWORD, w.BOOL, w.DWORD]),
        ("QueryFullProcessImageNameW", w.BOOL, [w.HANDLE, w.DWORD, w.LPWSTR, ctypes.POINTER(w.DWORD)]),
        ("SetProcessInformation", w.BOOL, [w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD]),
        ("GetPriorityClass", w.DWORD, [w.HANDLE]),
        ("SetPriorityClass", w.BOOL, [w.HANDLE, w.DWORD]),
        ("CloseHandle", w.BOOL, [w.HANDLE]),
    ):
        function = getattr(k, name)
        function.restype, function.argtypes = result, arguments
    return k


def folder(path):
    """As the system reports the path of a program in it: links resolved, lower case, a trailing backslash."""
    return os.path.join(os.path.realpath(path), "").lower()


def our_folders():
    repo = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
    home = os.path.expanduser("~")
    cargo = os.environ.get("CARGO_HOME") or os.path.join(home, ".cargo")
    rustup = os.environ.get("RUSTUP_HOME") or os.path.join(home, ".rustup")
    # `target` may be a link to where the worktrees' targets lie too.
    target = os.path.dirname(os.path.realpath(os.path.join(repo, "target")))
    return [folder(p) for p in (repo, target, os.path.join(cargo, "bin"), os.path.join(rustup, "toolchains"))]


def processes(k):
    ids, used = (w.DWORD * 8192)(), w.DWORD()
    if not k.K32EnumProcesses(ids, ctypes.sizeof(ids), ctypes.byref(used)):
        return set()
    return set(ids[: used.value // ctypes.sizeof(w.DWORD)])


def release(k, pid, folders):
    handle = k.OpenProcess(SET_INFORMATION | QUERY_LIMITED, False, pid)
    if not handle:
        return  # gone, or not ours to touch
    try:
        path, length = ctypes.create_unicode_buffer(1024), w.DWORD(1024)
        if not k.QueryFullProcessImageNameW(handle, 0, path, ctypes.byref(length)):
            return
        exe = path.value.lower()
        if not (exe.startswith(folders) or "\\vc\\tools\\msvc\\" in exe):
            return
        state = State(1, 1, 0)
        k.SetProcessInformation(handle, POWER_THROTTLING, ctypes.byref(state), ctypes.sizeof(state))
        if k.GetPriorityClass(handle) == NORMAL and not KEEPS_CLASS.match(os.path.basename(exe)):
            k.SetPriorityClass(handle, BELOW_NORMAL)
    finally:
        k.CloseHandle(handle)


def watch(end, folders=None):
    """Until `end` (`time.time()`), releases every new process of a program below one of `folders`, ours by default."""
    if sys.platform != "win32":
        return
    k, folders, seen = kernel32(), tuple(map(folder, folders) if folders else our_folders()), set()
    while time.time() < end:
        now = processes(k)
        for pid in now - seen:
            release(k, pid, folders)
        seen = now
        time.sleep(0.2)


if __name__ == "__main__":
    watch(time.time() + float(sys.argv[1]))
