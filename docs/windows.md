# Build on Windows x64 with a HackRF One

Use Rust 1.95 or later (the x86_64-pc-windows-msvc toolchain), Visual Studio C++ build tools
with a Windows SDK, and the [MSYS2 UCRT64](https://www.msys2.org/) HackRF package.
In the UCRT64 terminal, install the package and its dependencies with

```sh
pacman -S mingw-w64-ucrt-x86_64-hackrf
```

From the repository root in **Developer PowerShell for VS**, run

```powershell
.\scripts\build-windows.ps1 -Bin C:\msys64\ucrt64\bin
.\target\release\kat-gui.exe
```

Adjust the path to the UCRT64 bin directory if needed. Close a running copy before rebuilding.
The script makes an MSVC import library from the exports of libhackrf.dll, builds with the
default features and copies the three required DLLs beside the executable. It does not change
PATH or install drivers. Keep these files together for local use.

For a receive-only check, run `C:\msys64\ucrt64\bin\hackrf_info.exe` first. If it cannot
open the radio, check the USB connection, the WinUSB driver and whether another application
has the radio open. In KAT-GUI, select the HackRF on Live, tune to a local FM broadcast
frequency, press Start and check for a changing level and spectrum on Live and Waterfall.
Press Stop before using the radio in another application.

Tested with Rust 1.95.0, libhackrf 2026.01.3 and libusb 1.0.30 on Windows x64.
This check covers reception only.
