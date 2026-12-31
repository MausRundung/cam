<div align="center">
  <img src="crates/brand/assets/logo.png" width="96" alt="Cam | JD logo">
  <h1>Cam | JD</h1>
  <p><strong>Turn a Canon EOS camera into a clean, upscaled virtual webcam on Windows.</strong></p>
  <p>
    <a href="https://github.com/MausRundung/cam/releases/latest"><img src="https://img.shields.io/github/v/release/MausRundung/cam?label=download&logo=windows" alt="Latest Windows release"></a>
  </p>
</div>

Cam | JD is a native Windows desktop app that publishes a Canon EOS live view as a regular camera device for apps such as Teams, Zoom, Discord, OBS or any browser. It is a clean-room Rust rewrite of the EOS Webcam Utility: no Canon EDSDK, no Electron, no webview.

Everything runs locally on the PC: the camera is read over USB PTP, frames are denoised and upscaled in real time on the GPU, and the result is exposed through a pure-Rust DirectShow source filter called **CamCam**.

## Screenshots

| Preview | Processing |
| --- | --- |
| ![Preview](docs/screenshots/preview.png) | ![Processing](docs/screenshots/processing.png) |
| **Camera** | **Output** |
| ![Camera](docs/screenshots/camera.png) | ![Output](docs/screenshots/output.png) |

| Settings | Installer |
| --- | --- |
| ![Settings](docs/screenshots/settings.png) | ![Installer](docs/screenshots/setup.png) |

The screenshots above are taken from the running release build with no camera attached, so the preview shows its offline state.

## Features

- **Live view over USB** — reads Canon EOS live view through WPD/MTP vendor opcodes, so the camera keeps its stock Windows driver and the EOS Webcam Utility entry stays intact. (Canon EOS 1300D, `04A9:32B4`, is the target camera.)
- **Real-time denoise and upscaling** — temporal accumulation denoise, edge-aware spatial denoise, unsharp mask and Lanczos3 upscaling, run as `wgpu` compute passes on the GPU (DX12/Vulkan) with an automatic CPU fallback.
- **Presets and framing** — one-click *Bypass*, *Balanced* and *Quality* presets, target width 1280 / 1920 / 2560 px, horizontal mirror and vertical flip.
- **Compare view** — split slider in the preview that shows the raw camera frame next to the processed output.
- **Virtual camera** — a pure-Rust DirectShow source filter that any video app sees as a normal camera named **CamCam** (NV12 / YUY2 / I420, up to 1920 × 1080 at 30 fps, video only).
- **Screen + camera layout** — optionally captures a display or a single window and places the processed camera feed in a corner over it, at a size of your choice.
- **Snapshots** — saves the full-resolution processed frame as PNG to `Pictures\CamCam`.
- **Live with Windows** — tray icon, close-to-tray, optional autostart, single-instance behavior and a global `Ctrl + Alt + P` pause hotkey.
- **Per-user installer** — installs into `%LOCALAPPDATA%\Programs\CamCam` without administrator rights, registers the virtual camera and adds an uninstall entry to *Apps & features*.

## Installation

1. Download **`CamCamSetup.exe`** from the [latest release](https://github.com/MausRundung/cam/releases/latest).
2. Run the installer. It installs Cam | JD for the current user — no administrator rights are needed.
   - "Start Cam | JD with Windows" and the desktop shortcut can be unchecked in the installer.
3. Start Cam | JD from the Start menu or desktop shortcut. The app registers the **CamCam** virtual camera automatically.
4. In your video app, pick **CamCam** as the camera. Apps that were already open before installation may need a restart before CamCam appears in their camera list.

To remove the app, use *Apps & features* in Windows Settings (entry **Cam | JD**) or run the uninstaller from the install folder. Your pipeline settings in `%APPDATA%\CamCam\settings.json` are kept.

### Requirements

- Windows 10 or 11, 64-bit
- A GPU with DirectX 12 or Vulkan support for the fast path (the CPU pipeline is used automatically otherwise)
- Canon EOS 1300D connected over USB for the live camera feed; the rest of the app (virtual camera, screen layout, settings) runs without a camera

## Using Cam | JD

| Page | What it does |
| --- | --- |
| **Preview** | Live preview of the processed feed with *Pause*, *Compare* (split raw/processed view) and cards for frame rate, frame time, sensor feed and output resolution. |
| **Processing** | Presets plus full control over temporal and spatial denoise, unsharp mask, Lanczos3 upscale target width, mirror and vertical flip. |
| **Camera** | USB status of the EOS 1300D, live-view state and the transport details. |
| **Output** | Registers / unregisters the **CamCam** virtual camera, toggles publishing, configures the *Screen + camera* overlay, and saves PNG snapshots. |
| **Settings** | Launch defaults, *Start with Windows*, *Start minimized to tray*, *Close to tray*, *Keep camera registered*, diagnostics and *About*. |

Notes:

- Closing the window keeps Cam | JD in the notification area while the virtual camera stays available; left-click the tray icon to reopen, right-click for the menu.
- `Ctrl + Alt + P` pauses and resumes the camera from anywhere, even while the window sits in the tray.
- Settings are stored in `%APPDATA%\CamCam\settings.json`.

## How it works

```
Canon EOS 1300D ──USB PTP──▶ capture ──▶ pipeline (GPU / CPU) ──▶ shared memory ──▶ CamCam DirectShow filter ──▶ video apps
                                             ▲
                      screen / window capture (optional overlay)
```

| Path | Role |
| --- | --- |
| `apps/camcam` | egui/eframe desktop app: UI, tray, hotkey, worker thread, settings |
| `apps/setup` | Per-user installer and uninstaller (embeds the app and filter DLL) |
| `crates/capture` | EOS live view over WPD/MTP and Windows Graphics Capture for screens/windows |
| `crates/core` | Shared frame and pipeline configuration types |
| `crates/pipeline` | Fixed-point CPU pipeline (reference and GPU fallback) |
| `crates/gpu` | `wgpu` compute pipeline and WGSL shaders |
| `crates/vcam-shm` | Shared-memory frame transport and NV12 pixel conversion |
| `crates/vcam-dshow` | DirectShow source filter DLL for the virtual camera |
| `crates/brand` | App mark raster and icon bytes shared by app and installer |

## Building from source

Requirements: Rust 1.85 or newer (edition 2024), the MSVC C++ build tools and the Windows SDK.

```powershell
# 1. Build the app and the virtual camera filter first — the installer embeds both.
cargo build --release -p camcam -p camcam-vcam-dshow

# 2. Build the installer, which embeds the freshly built camcam.exe and camcam_vcam_dshow.dll.
cargo build --release -p camcam-setup
```

- The installer is written to `target\release\camcam-setup.exe` (copy it to `dist\CamCamSetup.exe` to match the release asset name).
- To run without installing, start `target\release\camcam.exe` — keep `camcam_vcam_dshow.dll` in the same folder.
- `.cargo/config.toml` builds with `-C target-cpu=native` for local development. For a redistributable build that runs on any 64-bit PC, override it, e.g. `RUSTFLAGS="-C target-cpu=x86-64-v2" cargo build --release ...`. The bundled release workflow does this automatically.

### Releases

Pushing a version tag (for example `v0.1.0`) runs the [Windows release workflow](.github/workflows/release.yml), which builds the app, filter and installer on a clean Windows runner and attaches `CamCamSetup.exe` to the GitHub release.

## License

Cam | JD is **proprietary software**. Copyright (c) 2026 Jansky Design. All rights reserved. See [LICENSE](LICENSE) for the full terms — no copying, modification, redistribution or derivative use is permitted without written permission, beyond viewing the source and using the unmodified released binaries.

Third-party components remain under their own licenses; the MIT-licensed parts adapted from [Gimbly](https://github.com/auuruum/Gimbly) (`crates/vcam-shm`, `crates/vcam-dshow`), Phosphor Icons and `windows-capture` are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
