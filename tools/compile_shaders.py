"""Compile GPUI's D3D11 HLSL shaders using the system d3dcompiler_47.dll.

Used when the Windows SDK (fxc.exe) is unavailable. Outputs .cso files that
GPUI consumes via the GPUI_SHADERS_DIR environment variable.
"""
import ctypes
import glob
import os
import sys

MODULES = ["quad", "opaque_quad", "shadow", "path_tile", "underline",
           "monochrome_sprite", "subpixel_sprite", "polychrome_sprite"]
STAGES = [("vertex", "vs"), ("fragment", "ps")]

class D3D_SHADER_MACRO(ctypes.Structure):
    _fields_ = [("Name", ctypes.c_char_p), ("Definition", ctypes.c_char_p)]

def main():
    out_dir = sys.argv[1] if len(sys.argv) > 1 else "assets/shaders"
    hlsl = sys.argv[2] if len(sys.argv) > 2 else None
    if not hlsl:
        cands = glob.glob(os.path.expandvars(r"D:/.cargo/registry/src/*/gpui_renderer_d3d11-0.3.0/src/shaders.hlsl"))
        cands += glob.glob(os.path.expanduser(r"~/.cargo/registry/src/*/gpui_renderer_d3d11-0.3.0/src/shaders.hlsl"))
        hlsl = cands[0]
    os.makedirs(out_dir, exist_ok=True)
    src = open(hlsl, "rb").read()
    d3d = ctypes.WinDLL("d3dcompiler_47.dll")
    D3DCompile = d3d.D3DCompile
    D3DCompile.restype = ctypes.c_long
    D3DCompile.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_char_p,
                           ctypes.c_void_p, ctypes.c_void_p, ctypes.c_char_p,
                           ctypes.c_char_p, ctypes.c_uint, ctypes.c_uint,
                           ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_void_p)]
    class Blob(ctypes.Structure):
        _fields_ = [("lpVtbl", ctypes.POINTER(ctypes.c_void_p))]
    # IUnknown + ID3DBlob vtable: QueryInterface, AddRef, Release, GetBufferPointer, GetBufferSize
    def blob_bytes(ptr):
        vtbl = ctypes.cast(ptr, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
        GetBufferPointer = ctypes.WINFUNCTYPE(ctypes.c_void_p, ctypes.c_void_p)(vtbl[3])
        GetBufferSize = ctypes.WINFUNCTYPE(ctypes.c_size_t, ctypes.c_void_p)(vtbl[4])
        Release = ctypes.WINFUNCTYPE(ctypes.c_ulong, ctypes.c_void_p)(vtbl[2])
        data = ctypes.string_at(GetBufferPointer(ptr), GetBufferSize(ptr))
        Release(ptr)
        return data
    # D3DCOMPILE_OPTIMIZATION_LEVEL3
    flags = 1 << 15
    for module in MODULES:
        for entry_suffix, file_suffix in STAGES:
            entry = f"{module}_{entry_suffix}".encode()
            target = f"{file_suffix}_4_1".encode()
            code = ctypes.c_void_p()
            errors = ctypes.c_void_p()
            hr = D3DCompile(src, len(src), hlsl.encode(), None, None, entry, target, flags, 0,
                            ctypes.byref(code), ctypes.byref(errors))
            if hr != 0:
                msg = blob_bytes(errors) if errors.value else b""
                raise SystemExit(f"compile {entry.decode()} failed: 0x{hr & 0xffffffff:08x}\n{msg.decode(errors='replace')}")
            if errors.value:
                blob_bytes(errors)
            data = blob_bytes(code)
            path = os.path.join(out_dir, f"{module}_{file_suffix}.cso")
            open(path, "wb").write(data)
            print(f"{os.path.basename(path)}: {len(data)} bytes")

if __name__ == "__main__":
    main()
