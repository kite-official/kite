#!/usr/bin/env python3
"""Isolated-desktop smoke test for kite.exe (Kite, CPUI 0.4.2 migration).

What it does
------------
1. ``kite.exe --version`` is run with stdout/stderr redirected to pipes. It must print exactly
   one line containing ``kite <version>``, ``cpui 0.4.2`` and ``plugin-abi 1`` to stdout and
   exit 0 quickly.
2. A private Windows desktop ``KiteTest-<pid>`` is created with ``CreateDesktopW`` and Kite is
   launched on it through ``CreateProcessW`` (``STARTUPINFO.lpDesktop``, ``SW_HIDE``,
   ``CREATE_UNICODE_ENVIRONMENT`` plus an explicit environment block). The first instance is
   started as ``kite.exe --no-hotkey --hidden``: after a settle wait it must still be running
   (resident) and its main window (title ``Kite``) must exist, hidden, never having been
   visible during the wait.
3. A second instance (``kite.exe --no-hotkey --hidden``, same private desktop and isolated
   environment) must exit by itself with code 0 within the timeout. The second launch only
   signals ``Local\\KiteLauncher.Show.v1``; the first instance's listener turns that into an
   ``AppEvent::Toggle``, so the first instance's ``Kite`` window must become visible within
   the timeout.
4. ``<KITE_DATA_DIR>/panic.log`` must not exist at the end of the run (the panic hook writes
   there; the test prints its content when it does exist).
5. Cleanup always runs (also on failure and Ctrl+C): every process started here is terminated
   if still alive, waited for, and checked with ``GetExitCodeProcess``; handles and the private
   desktop are closed; a process snapshot proves no kite.exe launched by this test remains; the
   temp dir is removed unless ``--keep-temp`` (it is kept on failure for inspection).

Isolation
---------
* The private desktop, the windows on it and the data / extensions / plugins directories are
  private to this test. The script never sends input to the interactive desktop, never calls
  SetForegroundWindow / keybd_event / SendInput, never takes screenshots and never shows a test
  window on the user's real desktop.
* ``KITE_DATA_DIR``, ``KITE_EXTENSIONS_DIR`` and ``KITE_PLUGIN_DIR`` point at fresh temp dirs.
  ``KITE_TEST_MODE`` and ``KITE_TEST_HOTKEY`` are removed from the child environment on
  purpose: KITE_TEST_MODE disables the single-instance guard, and the mutex + show-event
  handshake is exactly what this test exercises. The hotkey is turned off with the
  ``--no-hotkey`` CLI flag instead.
* ``--version`` runs on the normal desktop (it exits immediately and creates no window); its
  stdout/stderr are pipes, which is what makes ``println!`` work in a windows-subsystem build.

How windows on the private desktop are observed
-----------------------------------------------
The test process itself stays on the normal desktop. ``EnumDesktopWindows(hdesk, ...)`` works
for any desktop of the same window station, so no helper process is needed (the Lumen
reference smoke script uses the same approach; verified against CPUI 0.4.2 / winit 0.30 here).
Each poll records PID, title, window class and ``IsWindowVisible``. Only windows whose title is
exactly ``Kite`` count as the main window: CPUI/winit always owns a small visible
``Winit Thread Event Target`` helper window (16x16, empty title), so "no visible window for the
PID" cannot be taken literally for every top-level window; those non-main windows are listed
as a note instead.

CLI
---
    python scripts/isolated_run_test.py [--exe PATH] [--timeout SECONDS]
                                        [--keep-temp] [--data-dir DIR]

Exit codes: 0 = all five checks passed (last line is ``PASSED``); 1 = at least one check
failed; 2 = setup problem (arguments, missing kite.exe, another Kite holds the mutex, ...);
130 = interrupted (cleanup still ran).
"""

from __future__ import annotations

import argparse
import ctypes
import ctypes.wintypes as wt
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
from dataclasses import dataclass, field
from typing import Optional

if sys.platform != "win32":
    print("ERROR: isolated_run_test.py uses Win32 APIs (CreateDesktopW, ...) and only runs on Windows.", file=sys.stderr)
    raise SystemExit(2)

try:  # make non-ASCII window titles / paths safe on a legacy console code page
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except (AttributeError, ValueError):  # pragma: no cover - very old / exotic streams
    pass

# --------------------------------------------------------------------------- #
# Constants (names match the Kite CLI contract and the implementation)
# --------------------------------------------------------------------------- #

GENERIC_ALL = 0x10000000
CREATE_UNICODE_ENVIRONMENT = 0x00000400
CREATE_NO_WINDOW = 0x08000000
STARTF_USESHOWWINDOW = 0x00000001
STARTF_USESTDHANDLES = 0x00000100
SW_HIDE = 0
WAIT_OBJECT_0 = 0x00000000
WAIT_TIMEOUT = 0x00000102
WAIT_FAILED = 0xFFFFFFFF
STILL_ACTIVE = 259
SYNCHRONIZE = 0x00100000
EVENT_MODIFY_STATE = 0x0002
TH32CS_SNAPPROCESS = 0x00000002
INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value
ERROR_ACCESS_DENIED = 5

MUTEX_NAME = r"Local\KiteLauncher.SingleInstance.v1"
EVENT_NAME = r"Local\KiteLauncher.Show.v1"
WINDOW_TITLE = "Kite"
CPUI_VERSION = "0.4.2"
PLUGIN_ABI = "1"

VERSION_LIMIT_MAX = 10.0  # seconds: "--version ... exits quickly"
SECOND_EXIT_LIMIT_MAX = 10.0  # seconds: second instance exits by itself
REVEAL_LIMIT_MAX = 10.0  # seconds: first instance's window becomes visible
SETTLE_SECONDS = 3.0  # minimum time the hidden first instance is observed before the second launch
STARTUP_WINDOW_MAX = 8.0  # at most this long to wait for the hidden main window to appear
POLL_SECONDS = 0.05

CHECK_TITLES = {
    1: "--version prints the expected version line and exits 0",
    2: "first instance is resident and its main window starts hidden",
    3: "second instance exits 0 by itself and wakes the first instance's main window",
    4: "no panic.log was written",
    5: "cleanup: processes terminated, handles and desktop closed, no kite.exe left",
}

# --------------------------------------------------------------------------- #
# Win32 structures and prototypes (all 64-bit safe via explicit argtypes/restype)
# --------------------------------------------------------------------------- #


class STARTUPINFOW(ctypes.Structure):
    _fields_ = [
        ("cb", wt.DWORD),
        ("lpReserved", wt.LPWSTR),
        ("lpDesktop", wt.LPWSTR),
        ("lpTitle", wt.LPWSTR),
        ("dwX", wt.DWORD),
        ("dwY", wt.DWORD),
        ("dwXSize", wt.DWORD),
        ("dwYSize", wt.DWORD),
        ("dwXCountChars", wt.DWORD),
        ("dwYCountChars", wt.DWORD),
        ("dwFillAttribute", wt.DWORD),
        ("dwFlags", wt.DWORD),
        ("wShowWindow", wt.WORD),
        ("cbReserved2", wt.WORD),
        ("lpReserved2", ctypes.c_void_p),
        ("hStdInput", wt.HANDLE),
        ("hStdOutput", wt.HANDLE),
        ("hStdError", wt.HANDLE),
    ]


class PROCESS_INFORMATION(ctypes.Structure):
    _fields_ = [
        ("hProcess", wt.HANDLE),
        ("hThread", wt.HANDLE),
        ("dwProcessId", wt.DWORD),
        ("dwThreadId", wt.DWORD),
    ]


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [
        ("dwSize", wt.DWORD),
        ("cntUsage", wt.DWORD),
        ("th32ProcessID", wt.DWORD),
        ("th32DefaultHeapID", ctypes.c_size_t),
        ("th32ModuleID", wt.DWORD),
        ("cntThreads", wt.DWORD),
        ("th32ParentProcessID", wt.DWORD),
        ("pcPriClassBase", ctypes.c_long),
        ("dwFlags", wt.DWORD),
        ("szExeFile", wt.WCHAR * 260),
    ]


EnumDesktopProc = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)

user32 = ctypes.WinDLL("user32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

user32.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
user32.CreateDesktopW.restype = wt.HANDLE
user32.CloseDesktop.argtypes = [wt.HANDLE]
user32.CloseDesktop.restype = wt.BOOL
user32.EnumDesktopWindows.argtypes = [wt.HANDLE, EnumDesktopProc, wt.LPARAM]
user32.EnumDesktopWindows.restype = wt.BOOL
user32.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
user32.GetWindowThreadProcessId.restype = wt.DWORD
user32.GetWindowTextW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
user32.GetWindowTextW.restype = ctypes.c_int
user32.GetClassNameW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
user32.GetClassNameW.restype = ctypes.c_int
user32.IsWindowVisible.argtypes = [wt.HWND]
user32.IsWindowVisible.restype = wt.BOOL

kernel32.CreateProcessW.argtypes = [
    wt.LPCWSTR,
    wt.LPWSTR,
    ctypes.c_void_p,
    ctypes.c_void_p,
    wt.BOOL,
    wt.DWORD,
    ctypes.c_void_p,
    wt.LPCWSTR,
    ctypes.POINTER(STARTUPINFOW),
    ctypes.POINTER(PROCESS_INFORMATION),
]
kernel32.CreateProcessW.restype = wt.BOOL
kernel32.TerminateProcess.argtypes = [wt.HANDLE, wt.UINT]
kernel32.TerminateProcess.restype = wt.BOOL
kernel32.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
kernel32.WaitForSingleObject.restype = wt.DWORD
kernel32.GetExitCodeProcess.argtypes = [wt.HANDLE, ctypes.POINTER(wt.DWORD)]
kernel32.GetExitCodeProcess.restype = wt.BOOL
kernel32.CloseHandle.argtypes = [wt.HANDLE]
kernel32.CloseHandle.restype = wt.BOOL
kernel32.OpenMutexW.argtypes = [wt.DWORD, wt.BOOL, wt.LPCWSTR]
kernel32.OpenMutexW.restype = wt.HANDLE
kernel32.CreateToolhelp32Snapshot.argtypes = [wt.DWORD, wt.DWORD]
kernel32.CreateToolhelp32Snapshot.restype = wt.HANDLE
kernel32.Process32FirstW.argtypes = [wt.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
kernel32.Process32FirstW.restype = wt.BOOL
kernel32.Process32NextW.argtypes = [wt.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
kernel32.Process32NextW.restype = wt.BOOL

# --------------------------------------------------------------------------- #
# Small Win32 helpers
# --------------------------------------------------------------------------- #


def win_error(code: Optional[int] = None) -> str:
    """Format a Win32 error code (default: the calling thread's last error)."""
    if code is None:
        code = ctypes.get_last_error()
    try:
        text = ctypes.FormatError(code).strip()
    except Exception:  # pragma: no cover - FormatError is unavailable on some builds
        text = ""
    return f"{text} (error {code})" if text else f"error {code}"


def get_exit_code(hprocess) -> Optional[int]:
    code = wt.DWORD()
    if not kernel32.GetExitCodeProcess(hprocess, ctypes.byref(code)):
        return None
    return int(code.value)


def process_snapshot() -> dict[int, str]:
    """Return {pid: executable basename} for all processes (Toolhelp32)."""
    snap = kernel32.CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
    if not snap or snap == INVALID_HANDLE_VALUE:
        return {}
    result: dict[int, str] = {}
    try:
        entry = PROCESSENTRY32W()
        entry.dwSize = ctypes.sizeof(PROCESSENTRY32W)
        if kernel32.Process32FirstW(snap, ctypes.byref(entry)):
            while True:
                result[int(entry.th32ProcessID)] = str(entry.szExeFile)
                if not kernel32.Process32NextW(snap, ctypes.byref(entry)):
                    break
    finally:
        kernel32.CloseHandle(snap)
    return result


def pids_of(exe_name: str) -> set[int]:
    wanted = exe_name.lower()
    return {pid for pid, name in process_snapshot().items() if name.lower() == wanted}


def named_mutex_exists(name: str) -> bool:
    """Whether some process (normally a running Kite) already holds the single-instance mutex."""
    handle = kernel32.OpenMutexW(SYNCHRONIZE, False, name)
    if handle:
        kernel32.CloseHandle(handle)
        return True
    # Access denied means the object exists but belongs to another user/elevation level.
    return ctypes.get_last_error() == ERROR_ACCESS_DENIED


def build_env_block(env: dict[str, str]):
    """Build a CREATE_UNICODE_ENVIRONMENT block: sorted ``KEY=VALUE`` entries, double-NUL end."""
    entries = []
    for key, value in env.items():
        if not key or "=" in key or "\0" in key or "\0" in value:
            continue
        entries.append(f"{key}={value}")
    entries.sort(key=lambda item: item.split("=", 1)[0].upper())
    block = "\0".join(entries) + "\0"
    # create_unicode_buffer appends one more NUL -> the block ends with the required double NUL.
    return ctypes.create_unicode_buffer(block)


@dataclass(frozen=True)
class WindowInfo:
    hwnd: int
    pid: int
    title: str
    cls: str
    visible: bool


def windows_for_pid(hdesk, pid: int) -> list[WindowInfo]:
    """Enumerate top-level windows of one PID on the private desktop (cross-desktop EnumDesktopWindows)."""
    found: list[WindowInfo] = []

    @EnumDesktopProc
    def callback(hwnd, lparam):
        owner_pid = wt.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner_pid))
        if owner_pid.value == pid:
            title = ctypes.create_unicode_buffer(512)
            user32.GetWindowTextW(hwnd, title, len(title))
            cls = ctypes.create_unicode_buffer(256)
            user32.GetClassNameW(hwnd, cls, len(cls))
            found.append(
                WindowInfo(
                    hwnd=int(hwnd or 0),
                    pid=pid,
                    title=title.value,
                    cls=cls.value,
                    visible=bool(user32.IsWindowVisible(hwnd)),
                )
            )
        return True

    user32.EnumDesktopWindows(hdesk, callback, 0)
    return found


def main_windows(windows: list[WindowInfo]) -> list[WindowInfo]:
    """The CPUI main window is the top-level window titled exactly ``Kite``."""
    return [w for w in windows if w.title == WINDOW_TITLE]


def describe_windows(windows: list[WindowInfo], limit: int = 8) -> str:
    if not windows:
        return "none"
    parts = [f"title={w.title!r} class={w.cls!r} visible={w.visible}" for w in windows[:limit]]
    if len(windows) > limit:
        parts.append(f"... +{len(windows) - limit} more")
    return "; ".join(parts)


def helper_window_note(windows: list[WindowInfo]) -> str:
    """Describe visible windows that are not the main window (CPUI/winit helper windows)."""
    names = sorted({w.cls or w.title or "<untitled>" for w in windows if w.visible and w.title != WINDOW_TITLE})
    if not names:
        return ""
    return " [ignored visible non-main helper window(s): " + ", ".join(names) + "]"


# --------------------------------------------------------------------------- #
# Launching inside the private desktop
# --------------------------------------------------------------------------- #


@dataclass
class Launched:
    label: str
    args: list[str]
    pi: PROCESS_INFORMATION
    pid: int
    stdout_path: str
    stderr_path: str


def launch_on_desktop(
    exe: str,
    args: list[str],
    desktop_name: str,
    env_block,
    logs_dir: str,
    label: str,
    cwd: str,
) -> Launched:
    """Start *exe* on the private desktop, hidden, with an explicit environment block.

    stdout/stderr go to per-process log files in the temp dir so a failed start can be
    diagnosed; stdin is the NUL device. ``SW_HIDE`` is also mirrored by ``--hidden`` for Kite.
    """
    import msvcrt  # Windows-only; imported lazily so the module still parses on other OSes

    command_line = subprocess.list2cmdline([exe, *args])
    cmd_buf = ctypes.create_unicode_buffer(command_line)
    stdout_path = os.path.join(logs_dir, f"{label}.stdout.log")
    stderr_path = os.path.join(logs_dir, f"{label}.stderr.log")

    si = STARTUPINFOW()
    si.cb = ctypes.sizeof(STARTUPINFOW)
    si.lpDesktop = desktop_name
    si.dwFlags = STARTF_USESHOWWINDOW | STARTF_USESTDHANDLES
    si.wShowWindow = SW_HIDE

    fds: list[int] = []
    try:
        out_fd = os.open(stdout_path, os.O_CREAT | os.O_WRONLY | os.O_TRUNC, 0o644)
        fds.append(out_fd)
        err_fd = os.open(stderr_path, os.O_CREAT | os.O_WRONLY | os.O_TRUNC, 0o644)
        fds.append(err_fd)
        in_fd = os.open(os.devnull, os.O_RDONLY)
        fds.append(in_fd)
        for fd in fds:
            os.set_inheritable(fd, True)  # fd (not OS handle): the child may inherit the std handles
        si.hStdInput = msvcrt.get_osfhandle(in_fd)
        si.hStdOutput = msvcrt.get_osfhandle(out_fd)
        si.hStdError = msvcrt.get_osfhandle(err_fd)

        pi = PROCESS_INFORMATION()
        ok = kernel32.CreateProcessW(
            exe,
            cmd_buf,
            None,
            None,
            True,  # inherit only our explicitly inheritable std handles
            CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            ctypes.cast(env_block, ctypes.c_void_p),
            cwd,
            ctypes.byref(si),
            ctypes.byref(pi),
        )
        if not ok:
            raise OSError(f"CreateProcessW failed: {win_error()}")
    finally:
        for fd in fds:
            try:
                os.close(fd)
            except OSError:
                pass

    return Launched(label=label, args=list(args), pi=pi, pid=int(pi.dwProcessId), stdout_path=stdout_path, stderr_path=stderr_path)


def terminate_and_wait(pi: PROCESS_INFORMATION, wait_ms: int) -> tuple[bool, bool, Optional[int], Optional[str]]:
    """If *pi* is still alive, TerminateProcess it and wait. Returns (ok, was_running, exit_code, problem)."""
    rc = kernel32.WaitForSingleObject(pi.hProcess, 0)
    if rc == WAIT_OBJECT_0:
        return True, False, get_exit_code(pi.hProcess), None
    if rc == WAIT_FAILED:
        return False, False, get_exit_code(pi.hProcess), f"WaitForSingleObject failed: {win_error()}"

    was_running = True
    if not kernel32.TerminateProcess(pi.hProcess, 1):
        # The process may have exited between the two calls; that is fine if it is signalled now.
        if kernel32.WaitForSingleObject(pi.hProcess, 0) != WAIT_OBJECT_0:
            return False, was_running, get_exit_code(pi.hProcess), f"TerminateProcess failed: {win_error()}"
        was_running = False
    if was_running:
        waited = kernel32.WaitForSingleObject(pi.hProcess, wait_ms)
        if waited != WAIT_OBJECT_0:
            return False, was_running, get_exit_code(pi.hProcess), f"process not signalled {wait_ms} ms after TerminateProcess (wait result {waited})"
    return True, was_running, get_exit_code(pi.hProcess), None


# --------------------------------------------------------------------------- #
# Cleanup (always runs; produces evidence for check 5 and supplies panic.log for check 4)
# --------------------------------------------------------------------------- #


@dataclass
class CleanupResult:
    ok: bool
    detail: str
    panic_exists: bool
    panic_text: str
    panic_size: int = 0
    logs: dict[str, str] = field(default_factory=dict)
    temp_kept: bool = False
    temp_path: Optional[str] = None


def read_text_tail(path: str, limit: int = 8000) -> str:
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as handle:
            text = handle.read()
    except OSError as exc:
        return f"<could not read {path}: {exc}>"
    if len(text) > limit:
        return text[:limit] + f"\n... <truncated, {len(text)} chars total>"
    return text


def do_cleanup(
    launched: list[Launched],
    hdesk,
    temp_root: Optional[str],
    data_dir: Optional[str],
    exe_name: str,
    preexisting_pids: set[int],
    keep_temp: bool,
    timeout: float,
) -> CleanupResult:
    problems: list[str] = []
    parts: list[str] = []
    logs: dict[str, str] = {}
    wait_ms = max(1000, int(min(timeout, 5.0) * 1000))
    launched_pids = {item.pid for item in launched}

    # Capture stdout/stderr of every launched process first (they are still on disk), then stop
    # processes in reverse launch order (second instance first).
    for item in launched:
        for path in (item.stdout_path, item.stderr_path):
            if os.path.isfile(path):
                text = read_text_tail(path)
                if text.strip():
                    logs[os.path.basename(path)] = text

    per_label: dict[str, str] = {}
    for item in reversed(launched):
        ok, was_running, exit_code, problem = terminate_and_wait(item.pi, wait_ms)
        if not ok:
            problems.append(f"{item.label} instance (pid {item.pid}): {problem}")
        else:
            state = "terminated by test" if was_running else "had already exited on its own"
            per_label[item.label] = f"{item.label} pid {item.pid} {state} (exit code {exit_code})"
            if exit_code == STILL_ACTIVE and kernel32.WaitForSingleObject(item.pi.hProcess, 0) == WAIT_TIMEOUT:
                problems.append(f"{item.label} instance (pid {item.pid}) is still STILL_ACTIVE after cleanup")
        for field_name in ("hProcess", "hThread"):
            handle = getattr(item.pi, field_name)
            if handle and not kernel32.CloseHandle(handle):
                problems.append(f"CloseHandle({item.label}.{field_name}) failed: {win_error()}")
    for item in launched:  # report in launch order
        if item.label in per_label:
            parts.append(per_label[item.label])

    # Close the private desktop (retry briefly: window teardown and handle release can lag).
    if hdesk:
        desktop_closed = False
        last_error = 0
        deadline = time.monotonic() + max(1.0, min(timeout, 3.0))
        while True:
            if user32.CloseDesktop(hdesk):
                desktop_closed = True
                break
            last_error = ctypes.get_last_error()
            if time.monotonic() >= deadline:
                break
            time.sleep(0.1)
        if desktop_closed:
            parts.append("private desktop closed")
        else:
            problems.append(f"CloseDesktop failed: {win_error(last_error)}")

    # Prove no kite.exe launched by this test remains: poll the process list briefly.
    deadline = time.monotonic() + max(1.0, min(timeout, 3.0))
    leftovers: set[int] = set()
    while True:
        current = pids_of(exe_name)
        leftovers = (current - preexisting_pids) | (current & launched_pids)
        if not leftovers or time.monotonic() >= deadline:
            break
        time.sleep(0.1)
    if leftovers:
        problems.append(
            "process(es) launched by this test are still running: "
            + ", ".join(f"{exe_name} pid {pid}" for pid in sorted(leftovers))
        )
    else:
        parts.append(f"no {exe_name} process launched by the test remains")

    # panic.log is checked before the temp dir (which may hold KITE_DATA_DIR) is deleted.
    panic_exists = False
    panic_text = ""
    panic_size = 0
    if data_dir:
        panic_path = os.path.join(data_dir, "panic.log")
        if os.path.exists(panic_path):
            panic_exists = True
            panic_text = read_text_tail(panic_path, 16000)
            try:
                panic_size = os.path.getsize(panic_path)
            except OSError:
                panic_size = len(panic_text)

    # Remove the temp dir unless asked to keep it (also kept when a check failed; the caller
    # decides that by passing keep_temp=True).
    temp_kept = False
    if temp_root and os.path.isdir(temp_root):
        if keep_temp:
            temp_kept = True
            parts.append(f"temp dir kept at {temp_root}")
        else:
            for _ in range(20):
                shutil.rmtree(temp_root, ignore_errors=True)
                if not os.path.exists(temp_root):
                    break
                time.sleep(0.1)
            if os.path.exists(temp_root):
                temp_kept = True
                parts.append(f"temp dir could not be fully removed; kept at {temp_root}")
            else:
                parts.append("temp dir removed")

    detail = "; ".join(parts) if parts else "nothing to clean up"
    if problems:
        detail += " | PROBLEMS: " + "; ".join(problems)
    return CleanupResult(
        ok=not problems,
        detail=detail,
        panic_exists=panic_exists,
        panic_text=panic_text,
        panic_size=panic_size,
        logs=logs,
        temp_kept=temp_kept,
        temp_path=temp_root if temp_kept else None,
    )


# --------------------------------------------------------------------------- #
# Check 1: --version
# --------------------------------------------------------------------------- #


def check_version(exe: str, env: dict[str, str], limit: float, cwd: str) -> tuple[bool, str]:
    """Run `kite.exe --version` with piped stdout and validate the one-line banner."""
    started = time.monotonic()
    try:
        proc = subprocess.run(
            [exe, "--version"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=limit,
            env=env,
            cwd=cwd,
            creationflags=CREATE_NO_WINDOW,
        )
    except subprocess.TimeoutExpired as exc:
        partial = (exc.stdout or b"").decode("utf-8", "replace").strip()
        return False, f"timed out after {limit:.1f}s without exiting (stdout so far: {partial[:300]!r})"
    except OSError as exc:
        return False, f"could not start 'kite.exe --version': {exc}"
    elapsed = time.monotonic() - started
    stdout = proc.stdout.decode("utf-8", "replace")
    stderr = proc.stderr.decode("utf-8", "replace")
    lines = [line.strip() for line in stdout.splitlines() if line.strip()]
    line = lines[0] if lines else ""

    problems: list[str] = []
    if proc.returncode != 0:
        problems.append(f"exit code {proc.returncode} (expected 0)")
    if not lines:
        problems.append("stdout was empty")
    elif len(lines) != 1:
        problems.append(f"stdout had {len(lines)} non-empty lines, expected exactly 1: {lines!r}")
    if line:
        kite_match = re.search(r"(?i)\bkite\b(?:\s+version)?\s+v?(\d+\.\d+(?:\.\d+)?(?:[-+][0-9A-Za-z.-]+)?)", line)
        if not kite_match:
            problems.append("the line does not contain 'kite <version>'")
        if not re.search(r"(?i)\bcpui\s+" + re.escape(CPUI_VERSION) + r"\b", line):
            problems.append(f"the line does not contain 'cpui {CPUI_VERSION}'")
        if not re.search(r"(?i)\bplugin-abi\s+" + re.escape(PLUGIN_ABI) + r"\b", line):
            problems.append(f"the line does not contain 'plugin-abi {PLUGIN_ABI}'")
    if problems:
        detail = "; ".join(problems)
        detail += f" | exit={proc.returncode} elapsed={elapsed:.2f}s stdout={stdout!r}"
        if stderr.strip():
            detail += f" stderr={stderr.strip()[:400]!r}"
        return False, detail

    kite_version = kite_match.group(1) if kite_match else "?"
    detail = f"stdout {line!r} (kite {kite_version}, cpui {CPUI_VERSION}, plugin-abi {PLUGIN_ABI}); exit 0 in {elapsed:.2f}s"
    if stderr.strip():
        detail += f"; stderr={stderr.strip()[:200]!r}"
    return True, detail


# --------------------------------------------------------------------------- #
# CLI and main run
# --------------------------------------------------------------------------- #


def parse_args(argv: Optional[list[str]]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="isolated_run_test.py",
        description="Isolated-desktop smoke test for kite.exe (Kite, CPUI 0.4.2).",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog=(
            "examples:\n"
            "  python scripts/isolated_run_test.py\n"
            "  python scripts/isolated_run_test.py --exe dist\\kite.exe --timeout 30 --keep-temp\n"
            "  python -X utf8 scripts/isolated_run_test.py --data-dir D:\\tmp\\kite-smoke-data\n\n"
            "The script only drives a private, non-interactive Windows desktop: it never sends\n"
            "input to, captures, or shows windows on the interactive desktop. The private desktop\n"
            "is created as KiteTest-<pid>."
        ),
    )
    parser.add_argument(
        "--exe",
        metavar="PATH",
        default=None,
        help="kite.exe to test (default: $KITE_EXE, else <repo>/dist/kite.exe if present, else <repo>/target/release/kite.exe)",
    )
    parser.add_argument(
        "--timeout",
        metavar="SECONDS",
        type=float,
        default=20.0,
        help="wait budget per step in seconds (default: 20)",
    )
    parser.add_argument(
        "--keep-temp",
        action="store_true",
        help="keep the temporary data / extensions / logs directory after the run",
    )
    parser.add_argument(
        "--data-dir",
        metavar="DIR",
        default=None,
        help="use this existing directory as KITE_DATA_DIR (never deleted; must not already contain panic.log)",
    )
    args = parser.parse_args(argv)
    if not (args.timeout > 0):
        parser.error("--timeout must be a positive number of seconds")
    return args


def resolve_exe(exe_arg: Optional[str], repo_root: str) -> tuple[str, str]:
    """Return (candidate path, source description); the file may not exist yet."""
    dist = os.path.join(repo_root, "dist", "kite.exe")
    release = os.path.join(repo_root, "target", "release", "kite.exe")
    if exe_arg:
        return os.path.abspath(exe_arg), "--exe"
    env_exe = os.environ.get("KITE_EXE")
    if env_exe:
        return os.path.abspath(env_exe), "KITE_EXE"
    if os.path.isfile(dist):
        return dist, "default (dist/kite.exe)"
    return release, "default (target/release/kite.exe)"


def main(argv: Optional[list[str]] = None) -> int:
    args = parse_args(argv)
    script_path = os.path.abspath(__file__)
    repo_root = os.path.dirname(os.path.dirname(script_path))

    exe, exe_source = resolve_exe(args.exe, repo_root)
    if not os.path.isfile(exe):
        dist = os.path.join(repo_root, "dist", "kite.exe")
        release = os.path.join(repo_root, "target", "release", "kite.exe")
        print(f"ERROR: kite executable not found: {exe}  [{exe_source}]", file=sys.stderr)
        if exe_source.startswith("default"):
            print("  checked:", file=sys.stderr)
            print(f"    - {dist}  ({'exists' if os.path.isfile(dist) else 'missing'})", file=sys.stderr)
            print(f"    - {release}  ({'exists' if os.path.isfile(release) else 'missing'})", file=sys.stderr)
            print(f"  Build it first, e.g.:  cargo build --release --workspace   (repo: {repo_root})", file=sys.stderr)
        else:
            print(f"  The path came from {exe_source}; check it or pass --exe <path-to-kite.exe>.", file=sys.stderr)
        print("  If a GUI-subsystem release build is not available, pass --exe pointing at a debug build.", file=sys.stderr)
        return 2

    exe_name = os.path.basename(exe)

    # --- preflight: --data-dir and single-instance mutex ----------------------
    data_dir_arg: Optional[str] = None
    if args.data_dir is not None:
        data_dir_arg = os.path.abspath(args.data_dir)
        if not os.path.isdir(data_dir_arg):
            print(f"ERROR: --data-dir is not an existing directory: {data_dir_arg}", file=sys.stderr)
            return 2
        stale_panic = os.path.join(data_dir_arg, "panic.log")
        if os.path.exists(stale_panic):
            print(f"ERROR: --data-dir already contains {stale_panic};", file=sys.stderr)
            print("       remove it first, or use another --data-dir, so check 4 can only see this run's panics.", file=sys.stderr)
            return 2

    # Per-run instance suffix: kite.exe appends `-<KITE_INSTANCE_SUFFIX>` to
    # both the mutex and the show-event name, so this test exercises the real
    # single-instance handshake without touching a Kite the user already runs.
    instance_suffix = f"kite-test-{os.getpid()}"
    mutex_name = f"{MUTEX_NAME}-{instance_suffix}"
    if named_mutex_exists(mutex_name):
        print(f"ERROR: another process already holds the single-instance mutex '{mutex_name}'.", file=sys.stderr)
        print("       A previous test run may still be alive; the test never terminates processes it did not start.", file=sys.stderr)
        return 2

    # --- temp dirs and isolated environment ----------------------------------
    temp_root: Optional[str] = None
    try:
        temp_root = tempfile.mkdtemp(prefix="kite-smoke-")
        logs_dir = os.path.join(temp_root, "logs")
        extensions_dir = os.path.join(temp_root, "extensions")
        plugins_dir = os.path.join(temp_root, "plugins")
        for directory in (logs_dir, extensions_dir, plugins_dir):
            os.makedirs(directory, exist_ok=True)
        if data_dir_arg is not None:
            data_dir = data_dir_arg
        else:
            data_dir = os.path.join(temp_root, "data")
            os.makedirs(data_dir, exist_ok=True)
    except OSError as exc:
        print(f"ERROR: could not prepare the temporary directories: {exc}", file=sys.stderr)
        if temp_root and os.path.isdir(temp_root):
            shutil.rmtree(temp_root, ignore_errors=True)
        return 2

    env = os.environ.copy()
    inherited_test_vars = [key for key in ("KITE_TEST_MODE", "KITE_TEST_HOTKEY") if key in env]
    for key in ("KITE_TEST_MODE", "KITE_TEST_HOTKEY", "KITE_DATA_DIR", "KITE_EXTENSIONS_DIR", "KITE_PLUGIN_DIR", "KITE_INSTANCE_SUFFIX"):
        env.pop(key, None)
    env["KITE_DATA_DIR"] = data_dir
    env["KITE_EXTENSIONS_DIR"] = extensions_dir
    env["KITE_PLUGIN_DIR"] = plugins_dir
    env["KITE_INSTANCE_SUFFIX"] = instance_suffix
    env_block = build_env_block(env)

    print("Kite isolated-desktop smoke test (CPUI 0.4.2)")
    print(f"  exe:            {exe}  [{exe_source}]")
    print(f"  repo root:      {repo_root}")
    print(f"  data dir:       {data_dir}" + ("  (existing --data-dir; not deleted)" if data_dir_arg else ""))
    print(f"  extensions dir: {extensions_dir}")
    print(f"  plugins dir:    {plugins_dir}")
    print(f"  temp root:      {temp_root}")
    print(
        f"  timeout:        {args.timeout:g}s (settle {min(SETTLE_SECONDS, args.timeout):.2f}s, "
        f"second-instance/reveal caps {min(SECOND_EXIT_LIMIT_MAX, args.timeout):g}s)"
    )
    print("  env:            KITE_DATA_DIR / KITE_EXTENSIONS_DIR / KITE_PLUGIN_DIR / KITE_INSTANCE_SUFFIX isolated; KITE_TEST_MODE unset (real single-instance guard)")
    print(f"  instance:       mutex '{mutex_name}' + matching show event (does not touch a Kite running elsewhere)")
    if inherited_test_vars:
        print(f"  note:           ignored inherited {', '.join(inherited_test_vars)} so the real mutex handshake is exercised")
    print()

    checks: dict[int, tuple[bool, str]] = {}
    launched: list[Launched] = []
    preexisting_pids: set[int] = set()
    hdesk = None
    desktop_name = f"KiteTest-{os.getpid()}"
    fatal: Optional[str] = None
    interrupted = False
    cleanup: Optional[CleanupResult] = None
    first_exited_early = False
    first_exit_code: Optional[int] = None

    try:
        # --- check 1: --version ---------------------------------------------
        version_limit = min(args.timeout, VERSION_LIMIT_MAX)
        print(f"... [1/5] running: \"{exe}\" --version  (piped stdout, limit {version_limit:g}s)", flush=True)
        checks[1] = check_version(exe, env, version_limit, repo_root)
        print(f"          -> {'PASS' if checks[1][0] else 'FAIL'}: {checks[1][1]}", flush=True)

        # --- private desktop --------------------------------------------------
        print(f"... creating private desktop {desktop_name}", flush=True)
        hdesk = user32.CreateDesktopW(desktop_name, None, None, 0, GENERIC_ALL, None)
        if not hdesk:
            raise RuntimeError(
                f"CreateDesktopW('{desktop_name}') failed: {win_error()}. Run this test from an interactive "
                "desktop session (a locked-down service window station may not allow private desktops)."
            )
        print(f"          private desktop created (handle {hdesk})", flush=True)

        preexisting_pids = pids_of(exe_name)
        if preexisting_pids:
            print(f"  note: pre-existing {exe_name} pid(s) not started by this test: {sorted(preexisting_pids)} (left alone)", flush=True)

        # --- check 2: launch first instance hidden, observe it ----------------
        settle = min(SETTLE_SECONDS, args.timeout)
        first_args = ["--no-hotkey", "--no-tray", "--hidden"]
        print(f"... [2/5] launching first instance: {exe_name} {' '.join(first_args)}  (private desktop, SW_HIDE, hidden)", flush=True)
        first: Optional[Launched] = None
        try:
            first = launch_on_desktop(exe, first_args, desktop_name, env_block, logs_dir, "first", repo_root)
            launched.append(first)
        except OSError as exc:
            checks[2] = (False, f"could not launch the first instance: {exc}")
            checks[3] = (False, "not reached: the first instance could not be launched")

        if first is not None:
            # Residency is observed for at least `settle` seconds; if the hidden window takes longer
            # to appear (fonts, settings, tray init on the private desktop, debug build) keep watching
            # up to STARTUP_WINDOW_MAX, but never past the user's --timeout.
            window_wait = min(max(settle, STARTUP_WINDOW_MAX), args.timeout)
            print(f"          first instance pid {first.pid}; observing residency for {settle:.2f}s (hidden window wait up to {window_wait:.2f}s)", flush=True)
            launch_time = time.monotonic()
            settle_deadline = launch_time + settle
            window_deadline = launch_time + window_wait
            hidden_seen_at: Optional[float] = None
            visible_t: Optional[float] = None
            windows_seen: dict[tuple[int, str, str], WindowInfo] = {}
            last_windows: list[WindowInfo] = []
            while True:
                now = time.monotonic()
                rc = kernel32.WaitForSingleObject(first.pi.hProcess, 0)
                if rc == WAIT_OBJECT_0:
                    first_exited_early = True
                    first_exit_code = get_exit_code(first.pi.hProcess)
                    break
                last_windows = windows_for_pid(hdesk, first.pid)
                for window in last_windows:
                    windows_seen[(window.hwnd, window.title, window.cls)] = window
                for window in main_windows(last_windows):
                    if window.visible:
                        if visible_t is None:
                            visible_t = now - launch_time
                    elif hidden_seen_at is None:
                        hidden_seen_at = now - launch_time
                if hidden_seen_at is not None and now >= settle_deadline:
                    break
                if now >= window_deadline:
                    break
                next_deadline = settle_deadline if hidden_seen_at is not None else window_deadline
                time.sleep(min(POLL_SECONDS, max(0.0, next_deadline - time.monotonic())))
            observed_for = time.monotonic() - launch_time

            if first_exited_early and first_exit_code is None and kernel32.WaitForSingleObject(first.pi.hProcess, 0) == WAIT_OBJECT_0:
                first_exit_code = get_exit_code(first.pi.hProcess)
            alive_at_end = (not first_exited_early) and kernel32.WaitForSingleObject(first.pi.hProcess, 0) == WAIT_TIMEOUT
            reasons: list[str] = []
            if first_exited_early:
                reasons.append(f"first instance exited on its own {observed_for:.2f}s after launch (exit code {first_exit_code})")
            elif not alive_at_end:
                reasons.append(f"first instance is not running at the end of the {observed_for:.2f}s observation wait")
            if visible_t is not None:
                reasons.append(f"main window '{WINDOW_TITLE}' became visible {visible_t:.2f}s after launch although --hidden was passed")
            if hidden_seen_at is None:
                reasons.append(
                    f"no main window titled '{WINDOW_TITLE}' was found within {window_wait:.2f}s "
                    f"(windows seen for pid {first.pid}: {describe_windows(list(windows_seen.values()))})"
                )
            note = helper_window_note(list(windows_seen.values()))
            if reasons:
                checks[2] = (False, "; ".join(reasons) + note)
            else:
                checks[2] = (
                    True,
                    f"pid {first.pid} still running after {observed_for:.2f}s; main window '{WINDOW_TITLE}' present and hidden "
                    f"(hidden from {hidden_seen_at:.2f}s); no visible '{WINDOW_TITLE}' window observed" + note,
                )
            print(f"          -> {'PASS' if checks[2][0] else 'FAIL'}: {checks[2][1]}", flush=True)

            # --- check 3: second instance exits and toggles the first window ---
            if first_exited_early or not alive_at_end:
                checks[3] = (False, "not attempted: the first instance was not running after the settle wait")
            else:
                second_args = ["--no-hotkey", "--no-tray", "--hidden"]
                limit = min(SECOND_EXIT_LIMIT_MAX, args.timeout)
                print(f"... [3/5] launching second instance: {exe_name} {' '.join(second_args)}  (same private desktop/env; waiting up to {limit:g}s)", flush=True)
                second_launch_at = time.monotonic()
                second: Optional[Launched] = None
                try:
                    second = launch_on_desktop(exe, second_args, desktop_name, env_block, logs_dir, "second", repo_root)
                    launched.append(second)
                except OSError as exc:
                    checks[3] = (False, f"could not launch the second instance: {exc}")

                if second is not None:
                    second_deadline = second_launch_at + limit
                    second_exited = False
                    second_exited_at: Optional[float] = None
                    wait_failed = False
                    while True:
                        wr = kernel32.WaitForSingleObject(second.pi.hProcess, 0)
                        if wr == WAIT_OBJECT_0:
                            second_exited = True
                            second_exited_at = time.monotonic()
                            break
                        if wr == WAIT_FAILED:
                            wait_failed = True
                            break
                        if time.monotonic() >= second_deadline:
                            break
                        time.sleep(0.03)
                    second_elapsed = time.monotonic() - second_launch_at
                    second_exit_code = get_exit_code(second.pi.hProcess) if second_exited else None

                    # The window of the FIRST instance must become visible (the second instance only
                    # signals the show event and exits; it never creates a window when the mutex works).
                    # The reveal budget starts when the second instance exits; if it never exits, do
                    # a single check and report the failure without waiting another full limit.
                    reveal_limit = min(REVEAL_LIMIT_MAX, args.timeout)
                    if second_exited and second_exited_at is not None:
                        reveal_deadline = second_exited_at + reveal_limit
                    else:
                        reveal_deadline = time.monotonic()
                    revealed_at: Optional[float] = None
                    first_gone = False
                    last_windows: list[WindowInfo] = []
                    while True:
                        now = time.monotonic()
                        last_windows = windows_for_pid(hdesk, first.pid)
                        if any(w.visible for w in main_windows(last_windows)):
                            revealed_at = now
                            break
                        if kernel32.WaitForSingleObject(first.pi.hProcess, 0) == WAIT_OBJECT_0:
                            first_gone = True
                            break
                        if now >= reveal_deadline:
                            break
                        time.sleep(POLL_SECONDS)
                    reveal_elapsed = (revealed_at - second_launch_at) if revealed_at is not None else None

                    reasons = []
                    if wait_failed:
                        reasons.append("WaitForSingleObject on the second instance failed: " + win_error())
                    elif not second_exited:
                        reasons.append(f"second instance did not exit by itself within {limit:g}s")
                    elif second_exit_code != 0:
                        reasons.append(f"second instance exited with code {second_exit_code} (expected 0)")
                    if first_gone:
                        reasons.append("first instance exited during the wake-up (it must stay resident)")
                    if revealed_at is None:
                        visible_now = [w for w in last_windows if w.visible]
                        if second_exited:
                            when = f"within {reveal_limit:g}s after the second instance exited"
                        else:
                            when = "after the second launch (the second instance never exited, so there was no hand-over)"
                        reasons.append(
                            f"first instance's '{WINDOW_TITLE}' window did not become visible {when} "
                            f"(windows of pid {first.pid} now: {describe_windows(last_windows)}; "
                            f"visible: {describe_windows(visible_now)})"
                        )
                    if reasons:
                        checks[3] = (False, "; ".join(reasons))
                    else:
                        checks[3] = (
                            True,
                            f"second pid {second.pid} exited 0 by itself in {second_elapsed:.2f}s; first instance's "
                            f"'{WINDOW_TITLE}' window became visible {reveal_elapsed:.2f}s after the second launch "
                            f"(pid {first.pid} still running)",
                        )
                    print(f"          -> {'PASS' if checks[3][0] else 'FAIL'}: {checks[3][1]}", flush=True)

    except KeyboardInterrupt:
        interrupted = True
        print("\n... interrupted by user; cleaning up ...", flush=True)
    except Exception as exc:  # unexpected failure: still clean up and report the missing checks as FAIL
        fatal = f"{type(exc).__name__}: {exc}"
        traceback.print_exc()
    finally:
        # Keep the temp dir when asked to, when the run failed, or when an instance may have
        # panicked (so logs / panic.log can be inspected).
        failed_so_far = any(not ok for ok, _ in checks.values()) or fatal is not None or interrupted
        panic_path = os.path.join(data_dir, "panic.log")
        keep_temp_for_run = bool(args.keep_temp) or failed_so_far or os.path.exists(panic_path)
        try:
            cleanup = do_cleanup(
                launched=launched,
                hdesk=hdesk,
                temp_root=temp_root,
                data_dir=data_dir,
                exe_name=exe_name,
                preexisting_pids=preexisting_pids,
                keep_temp=keep_temp_for_run,
                timeout=args.timeout,
            )
        except Exception as exc:  # cleanup must not mask the original failure
            temp_left = bool(temp_root and os.path.isdir(temp_root))
            cleanup = CleanupResult(
                ok=False,
                detail=f"cleanup raised {type(exc).__name__}: {exc}" + (f"; temp dir still at {temp_root}" if temp_left else ""),
                panic_exists=os.path.exists(panic_path),
                panic_text="",
                temp_kept=temp_left,
                temp_path=temp_root if temp_left else None,
            )
            traceback.print_exc()

    # --- assemble all five verdicts ------------------------------------------
    assert cleanup is not None
    checks[5] = (cleanup.ok, cleanup.detail)
    if cleanup.panic_exists:
        checks[4] = (
            False,
            f"panic.log exists under the data dir ({cleanup.panic_size} bytes): {os.path.join(data_dir, 'panic.log')}",
        )
    else:
        checks[4] = (True, f"panic.log does not exist at {os.path.join(data_dir, 'panic.log')}")

    print("\n== results ==")
    passed = 0
    for number in range(1, 6):
        ok, detail = checks.get(number, (False, f"not reached: {fatal or ('interrupted' if interrupted else 'unknown error')}"))
        if ok:
            passed += 1
        print(f"[{'PASS' if ok else 'FAIL'}] {number}. {CHECK_TITLES[number]}: {detail}")

    print(f"\n== summary: {passed}/5 checks passed, {5 - passed} failed ==")

    if passed == 5:
        if cleanup.temp_kept:
            print(f"   (temp dir kept at {cleanup.temp_path})")
        print("PASSED")
        return 0

    # Diagnostics for failures: panic.log content, captured stdout/stderr and the kept temp dir.
    if cleanup.panic_exists:
        print("\n--- panic.log ---")
        print(cleanup.panic_text.rstrip() or "<empty>")
    if cleanup.logs:
        for name, text in cleanup.logs.items():
            print(f"\n--- {name} ---")
            print(text.rstrip())
    if cleanup.temp_kept:
        print(f"\nTemp dir kept for inspection: {cleanup.temp_path}")
    print("FAILED")
    return 130 if interrupted else 1


if __name__ == "__main__":
    sys.exit(main())
