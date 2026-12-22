<div align="center">
  <img src="android/app/src/main/res/mipmap-xxxhdpi/ic_launcher.webp" width="96" height="96" alt="Formatune Icon" />
  <h1>Formatune</h1>
  <p><strong>A modern, open-source multi-format retro game &amp; tracker music player for Android &amp; Windows (Qt 6)</strong></p>

  <p>
    <a href="https://github.com/kuzituri/formatune/releases/latest">
      <img src="https://img.shields.io/github/v/release/kuzituri/formatune?style=flat-square&color=2656FF" alt="Latest Release" />
    </a>
    <a href="https://github.com/kuzituri/formatune/actions/workflows/ci.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/kuzituri/formatune/ci.yml?branch=main&style=flat-square" alt="CI Status" />
    </a>
    <a href="LICENSE">
      <img src="https://img.shields.io/badge/license-GPL--3.0-FF5738?style=flat-square" alt="License: GPL-3.0" />
    </a>
    <img src="https://img.shields.io/badge/Android-8.0%2B%20(API%2026%2B)-3DDC84?style=flat-square&logo=android&logoColor=white" alt="Android 8.0+" />
  </p>

  <p>
    <strong>English</strong> &nbsp;|&nbsp; <a href="README.ja.md">日本語</a>
  </p>
</div>

---

**Formatune** is an open-source multi-format retro game music, chiptune, and tracker player for **Android** and **Windows (Qt 6)**, inspired by **Modizer**, **ZXTune**, and **Droidsound-E**.

It combines a platform-independent **Rust audio engine & DSP core** (`formatune-core` + statically linked open-source C/C++ decoders) with a native **Kotlin + Jetpack Compose (Material 3 / Material You)** app on Android (via JNI) and a **Python + PySide6 (Qt 6)** desktop app on Windows (via `formatune-ffi`).

---

## Download

Pre-built signed APKs are available on the [**GitHub Releases**](https://github.com/kuzituri/formatune/releases/latest) page:

- **`Formatune-vX.Y.Z-arm64-v8a.apk` (Android Recommended)**: Lightweight build optimized for modern 64-bit ARM Android devices.
- **`Formatune-vX.Y.Z-universal.apk`**: Universal Android build including all supported ABIs (`arm64-v8a` + `x86_64`).
- **`Formatune-vX.Y.Z-windows-x64.zip` (Windows Desktop)**: Portable PyInstaller bundle for Windows x64 including the Qt 6 UI, `formatune_ffi.dll`, and required FFmpeg DLLs.
- **`SHA256SUMS.txt`**: Checksums for verifying Android APK and Windows ZIP integrity.

**Requirements**:
- **Android**: Android 8.0 (API 26) or higher (Material You Dynamic Color on Android 12+).
- **Windows**: Windows 10 / 11 (x64). No separate Python or FFmpeg installation required.

---

## Features

### Real-Time Visualizers & Piano Roll
- **Falling Lookahead Piano Roll**: Smooth top-to-bottom falling notes for `MIDI`, `2SF`, and `FTM` with VSYNC-PLL visual clocking, automatic 2SF audio-onset alignment, and real-time `AudioTimestamp` hardware output latency compensation.
- **Direct Hardware-Register / Voice Piano Roll (`PIANO • SEQ`)**: Live per-channel note visualization driven directly by sound chip registers and sequence engines for `SPC` (S-DSP + BRR base-pitch calibration), `PSF`/`PSF2` (SPU VAG calibration), `GSF` (MP2K 12ch + GBA PSG), `VGM`/`VGZ`/`GYM` (YM2612 + SN76489 PSG), `NSF`/`NSFe` (2A03 + VRC6 + DMC), `GBS` (GB APU), and tracker formats (`MOD`, `XM`, `S3M`, `IT`, `MPTM`, etc.).
- **9-Octave Horizontal Scroll (C0–C9)**: Drag horizontally across the full 109-key range in both inline and fullscreen views.
- **Per-Channel Oscilloscope & 24-Band Spectrum Analyzer**: Up to **48 channels** with auto-gain scaling; tap to switch modes or expand to a dedicated fullscreen oscilloscope / piano roll view.

### Per-Channel Mixer, Volume & DSP
- **Per-Channel Mute (M) / Solo (S)**: Real-time voice/channel control for sound chips, trackers, and multi-channel game streams (up to 48 channels on SPU/oscilloscope).
- **Per-Plugin & Per-Format Volume (0–200%)**: Independent gain scaling per decoder plugin and per file format, layered cleanly onto the master volume.
- **10-Band Graphic Equalizer**: 32Hz–16kHz vertical fader EQ with 5 built-in presets (*Flat*, *Bass Boost*, *Vocal/Mid*, *Treble Boost*, *V-Shape*) and bit-exact bypass when disabled.
- **Tempo & Pitch Control**: Independent (WSOLA time-stretch) or tape-linked **Tempo (`0.25x`–`2.00x`)** and **Pitch (`-12` to `+12` semitones)**.
- **Stereo & Hardware Effects**: Stereo separation control plus independent toggles for **SNES SPC700 Echo** and **PS1/PS2 SPU Reverb**.
- **Loop, Fade & Seek Bar Wrapping**: Configurable finite loop count with sample-accurate quadratic fade-out, or **Infinite Loop (`∞`)** with continuous seek bar wrapping at the loop boundary on both Android and Windows.

### Modern Android Experience
- **Material 3 / Material You UI**: Dynamic Color (Android 12+), dark/light theme support, and in-app **English / Japanese** language switcher.
- **Real Folder Browser (SAF)**: Breadcrumb navigation, Favorites, Playlists, track long-press menu, and automatic resolution of `.psflib`, `.psf2lib`, `.2sflib`, `.gsflib`, `.usflib`, `.m3u`, `.txth`, and same-stem companion files in the same folder.
- **Audio Export & Clipboard Copy**: Render tracks offline to **MP3 / WAV / OGG / FLAC** and save directly to storage or copy exported audio to the clipboard cache.
- **Searchable Per-Plugin Settings**: Full-screen plugin settings grouped by decoder, plus Track Details sheet.
- **Side-by-Side Builds & Background Playback**: Install Release, **Beta**, and **Debug** builds side-by-side; dynamic foreground/background `AudioTrack` buffering and continuous `MediaSession` notification seek bar sync across infinite loop wraps.

### Windows Desktop Experience (Qt 6)
- **Shared Rust Engine via `formatune-ffi`**: Native Windows audio playback (`cpal` / WASAPI) with the same DSP, EQ, WSOLA, sequence parsers, and dynamic **717 vgmstream extensions** loaded directly at startup.
- **Full Visualizer & DSP Panel**: Inline piano roll, oscilloscope, spectrum analyzer, per-channel Mute/Solo, modular DSP panel, and infinite loop seek bar wrapping matching Android.
- **Portable Release Bundle**: Packaged via PyInstaller (`--onedir --windowed`) with `formatune_ffi.dll` and FFmpeg shared DLLs included in the ZIP.

---

## Supported Formats & Audio Engines

Formatune integrates **12 open-source audio engines** (see [docs/DECODERS.md](docs/DECODERS.md) for architecture details):

| Engine | Formats | Highlights |
|---|---|---|
| **Game_Music_Emu (`libgme`)** | `SPC`, `NSF`, `NSFE`, `GBS`, `VGM`, `VGZ`, `HES`, `AY`, `GYM`, `KSS`, `SAP` | Per-channel Mute/Solo, SPC700 hardware echo toggle, live hardware-register piano roll (SPC/VGM/NSF+VRC6/GBS), M3U / Shift-JIS / NSF2 metadata |
| **vgmstream + libvorbis + FFmpeg 7.1.1 (Audio-Full)** | **All 717 vgmstream extensions** (via `vgmstream_get_formats()` / `VgmstreamExtensions.kt`), including `FSB`, `SVS`, `PSH`, `BRSTM`, `BCSTM`, `BFSTM`, `ADX`, `HCA`, `DSP`, `IDSP`, `VAG`, `XA`, `WEM`, `SCD`, `ACB`/`AWB`, `MSF`, `STR`, `AIX`, `GENH`, `HPS`, `AST`, `RSD`, `RWSD`, `ATRAC3/3+`, `XMA`, plus standalone `FLAC`, `MP3`, `M4A` (`AAC`/`ALAC`), `Opus`, `OGG`, `WAV`, `WMA`, `AIFF`, `CAF`, `APE`, `WavPack`, `TTA`, `TAK` | In-memory `AVIOContext` / `libstreamfile_t`, `.txth` & same-stem companion file resolution (e.g. `.acb`+`.awb`, `.mih`+`.mib`, `.xwb`+`.xsb`), full metadata & loop tags, multi-channel mute, automatic MP4/M4A `stco` repair |
| **sexypsf** & **aopsf** | `PSF`, `MINIPSF`, `PSF2`, `MINIPSF2` (+ `.psflib` / `.psf2lib`) | Built-in open-source HLE PS1/PS2 engines — plays out-of-the-box without external BIOS files; live SPU VAG piano roll |
| **Highly Experimental** | `PSF`, `MINIPSF`, `PSF2`, `MINIPSF2` | Optional custom `hebios.bin` unlocks 24ch/48ch SPU Mute/Solo, SPU reverb toggle, and live SPU piano roll |
| **libopenmpt** & **libxmp** | `MPTM`, `MOD`, `XM`, `S3M`, `IT`, `MED`, `STM`, `MTM`, `ULT`, `669`, `FAR`, `OKT`, `PTM`, `MDL`, `IMF`, `AMF`, `DBM`, `UMX` (50+ tracker formats) | Up to 32ch Mute/Solo, subsongs, Ogg/MP3/FLAC samples, direct tracker note piano roll |
| **viogsf** | `GSF`, `MINIGSF` (+ `.gsflib`) | GBA 6ch Mute/Solo, DirectSound interpolation/declicking/filtering options, live MP2K 12ch + PSG piano roll |
| **vio2sf** | `2SF`, `MINI2SF` (+ `.2sflib`) | Nintendo DS 16ch Mute/Solo, Nitro SSEQ falling lookahead piano roll |
| **lazyusf2** | `USF`, `MINIUSF` (+ `.usflib`) | Nintendo 64 audio with HLE/LLE RSP audio toggle |
| **famitracker-cx** | `FTM`, `0CC`, `DNM` | FamiTracker / 0CC / Dn-FamiTracker (2A03 + VRC6/VRC7/FDS/MMC5/N106/S5B), multi-track, falling piano roll |
| **RustySynth** | `MID`, `MIDI`, `SMF`, `RMI` (+ `.sf2` SoundFont2) | Pure-Rust SoundFont2 synthesizer with falling lookahead piano roll |
| **Built-in Demo** | Bundled Pure-Rust 4ch 8-bit chiptune tracks | Instant playback showcase with per-channel Mute/Solo |

---

## Architecture

``text
formatune/
├── rust/
│   ├── formatune-core/           # Platform-independent Rust audio engine, DSP, EQ, WSOLA & sequence parsers
│   │   └── src/
│   │       ├── decoder/          # Modular decoders + gme_meta.rs & loader.rs
│   │       └── dsp/sequence/     # Modular sequence parsers (mod, smf, nspc, sseq)
│   ├── formatune-android/        # Android JNI cdylib (libformatune.so)
│   ├── formatune-ffi/            # Shared C ABI cdylib (formatune_ffi.dll: audio_out, inspect, export)
│   ├── formatune-*-sys/          # Static C/C++ FFI crates (gme, vgmstream, he, sexypsf, aopsf, xmp, gsf, 2sf, usf, ftm, openmpt)
│   └── vendor/                   # Git submodules for upstream open-source decoders
├── android/                      # Kotlin + Jetpack Compose (Material 3) Android app
├── qt/                           # Python + PySide6 (Qt 6) Windows desktop app (config, library, dsp_panel, ffi)
├── scripts/                      # FFmpeg 7.1.1 static build scripts (Android NDK & Linux host)
└── docs/                         # Technical documentation (DECODERS.md)
``

---

## Building from Source

### Prerequisites
- **Rust toolchain** (`rustup`) with Android targets and `cargo-ndk`:
  ``bash
  rustup target add aarch64-linux-android x86_64-linux-android
  cargo install cargo-ndk
  ``
- **Android SDK (API 36)** & **Android NDK (r27+)**
- **JDK 17** or **21**
- **`nasm`** & standard POSIX build tools (for building static FFmpeg 7.1.1)

### Build Steps
``bash
# 1. Clone with all submodules
git clone --recursive https://github.com/kuzituri/formatune.git
cd formatune

# 2. Build static FFmpeg 7.1.1 (audio-full) for Android NDK
bash scripts/build-ffmpeg-android.sh

# 3. (Optional) Build static FFmpeg for Linux host & run Rust core unit tests
bash scripts/build-ffmpeg-linux.sh
cargo test --manifest-path rust/Cargo.toml -p formatune-core

# 4. Cross-compile native JNI libraries (arm64-v8a & x86_64)
cd rust
cargo ndk -P 26 -t arm64-v8a -t x86_64 -o ../android/app/src/main/jniLibs build --release -p formatune-android

# 5. Build Android APK
cd ../android
./gradlew assembleDebug
``

### Windows Desktop (Qt 6) Build & Packaging
``powershell
# 1. Install shared FFmpeg DLLs (if not already installed)
winget install --id Gyan.FFmpeg.Shared -e

# 2. Build the Rust C ABI library (formatune_ffi.dll)
cd rust
cargo build --release -p formatune-ffi

# 3. Install Python dependencies and run from source
cd ..
pip install -r qt/requirements.txt
python qt/main.py

# 4. (Optional) Create a portable PyInstaller bundle
pip install pyinstaller
pyinstaller --noconfirm --onedir --windowed --name Formatune `
  --add-data "android/app/src/main/res/mipmap-xxxhdpi/ic_launcher.webp;." `
  --add-binary "rust/target/release/formatune_ffi.dll;." `
  qt/main.py
``

> **Note**: PlayStation 1 (`PSF`/`MINIPSF`) and PlayStation 2 (`PSF2`/`MINIPSF2`) playback works out-of-the-box using the built-in open-source HLE engines (`sexypsf` and `aopsf`). Optional custom `hebios.bin` (for Highly Experimental) and `.sf2` SoundFonts (for `MIDI`) can be configured under **Engine Settings**. No copyrighted BIOS or SoundFont files are included in this repository.

---

## License

Formatune is licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).  
Third-party decoder licenses and attributions are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).