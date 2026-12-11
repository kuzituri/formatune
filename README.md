# Formatune

**Formatune** is a modern, open-source multi-format retro game & tracker music player for Android, inspired by **Modizer**, **ZXTune**, and **Droidsound-E**.

Built with a **Rust audio core** (`formatune-core` + C/C++ open-source decoders via JNI) and a native **Kotlin + Jetpack Compose (Material 3 / Material You)** interface.

---

## Features

- **12 Open-Source Audio Engines** (details in [docs/DECODERS.md](docs/DECODERS.md)):
  - **Game_Music_Emu (`libgme`)**: `SPC` (SNES 8ch S-DSP + hardware echo toggle), `NSF`, `NSFE`, `GBS`, `VGM`, `VGZ`, `HES`, `AY`, `GYM`, `KSS`, `SAP`
  - **vgmstream + libvorbis + FFmpeg (Audio-Full)**: `FSB` (FSB4/FSB5 MP3/Vorbis/ADPCM/XMA/Opus), `SVS`, `PSH`, `BRSTM`, `BCSTM`, `BFSTM`, `ADX`, `HCA`, `DSP`, `IDSP`, `VAG`, `XA`, `WAV`, `OGG`, `WEM`, `SCD`, `AWB`, `MSF`, `STR`, `AIX`, `GENH`, `HPS`, `AST`, `RSD`, `RWSD`, `ATRAC3/3+`, `XMA`, plus standalone `FLAC`, `MP3`, `M4A` (`AAC`/`ALAC`), `Opus`, `WMA`, `AIFF`, `CAF`, `APE`, `WavPack`, `TTA`, `TAK` (in-memory `AVIOContext` / `libstreamfile_t`, full metadata tags, automatic loop points & multi-channel mute)
  - **sexypsf (Built-in HLE PS1 BIOS)** + **aopsf (Built-in HLE PS2)** + **Highly Experimental**: `PSF`, `MINIPSF`, `PSF2`, `MINIPSF2` play out-of-the-box without external BIOS files (`sexypsf` + `aopsf`); optional custom `hebios.bin` enables Highly Experimental for 24ch SPU mute/solo (automatic `.psflib`/`.psf2lib` resolution in SAF folders)
  - **libxmp & libopenmpt**: `MPTM` (OpenMPT extended modules, Ogg/MP3/FLAC samples, subsongs), `MOD`, `XM`, `S3M`, `IT`, `MED`, `STM`, `MTM`, `ULT`, `669`, `FAR`, `OKT`, `PTM`, `MDL`, `IMF`, `AMF`, `DBM`, `UMX` (50+ tracker formats, up to 32ch mute/solo, subsongs)
  - **viogsf, vio2sf & lazyusf2**: `GSF`/`MINIGSF` (GBA 6ch), `2SF`/`MINI2SF` (Nintendo DS 16ch), and `USF`/`MINIUSF` + `.usflib` (Nintendo 64, HLE/LLE RSP audio toggle)
  - **famitracker-cx**: `FTM`, `0CC`, `DNM` (FamiTracker, 0CC-FamiTracker & Dn-FamiTracker 2A03 + VRC6/VRC7/FDS/MMC5/N106, multi-track & per-channel mute/solo)
  - **RustySynth**: `MID`, `MIDI`, `SMF`, `RMI` + SoundFont2 (`.sf2`)
  - **Built-in Demo**: 4-channel Pure-Rust 8-bit chiptune showcase + bundled sample tracks
- **Per-Channel Mixer**: Real-time **Mute (M)** / **Solo (S)** per sound chip voice or stream channel
- **Tempo & Pitch Control**: Independent or tape-linked Tempo (`0.25x`–`2.00x`) and Pitch (`-12` to `+12` semitones) + Stereo Separation + Hardware Echo / Reverb toggle
- **Loop & Fade Control**: Finite loop count + sample-accurate quadratic fade-out, or **Infinite Loop (`∞`)**
- **Material 3 / Material You UI**: Dynamic Color (Android 12+), tap-to-switch **Oscilloscope / 24-band Spectrum Analyzer**, Track Details sheet, **Real Folder Browser** with breadcrumbs & Favorites, per-decoder **Engine Settings** sheet, background playback

---

## Architecture

```text
formatune/
├── rust/
│   ├── formatune-core/           # Platform-independent Rust audio engine & DSP
│   ├── formatune-android/        # Android JNI cdylib (libformatune.so)
│   ├── formatune-*-sys/          # Static C/C++ FFI crates (gme, vgmstream, he, sexypsf, aopsf, xmp, gsf, 2sf, usf, ftm, openmpt)
│   └── vendor/                   # Git submodules for upstream open-source decoders
└── android/                      # Kotlin + Jetpack Compose (Material 3) Android app
```

---

## Building from Source

### Prerequisites
- Rust toolchain (`rustup`) with Android targets:
  ```bash
  rustup target add aarch64-linux-android x86_64-linux-android
  cargo install cargo-ndk
  ```
- Android SDK (API 36) & Android NDK (r29+), JDK 17 or 21

### Build Steps
```bash
# 1. Clone with submodules
git clone --recursive https://github.com/kuzituri/formatune.git
cd formatune

# 2. Run Rust core unit tests
cargo test --manifest-path rust/Cargo.toml -p formatune-core

# 3. Cross-compile native libraries for Android (arm64-v8a & x86_64)
cd rust
cargo ndk -P 26 -t arm64-v8a -t x86_64 -o ../android/app/src/main/jniLibs build -p formatune-android --release

# 4. Build Android debug APK
cd ../android
./gradlew assembleDebug
```

> **Note**: PlayStation 1 (`PSF`/`MINIPSF`) and PlayStation 2 (`PSF2`/`MINIPSF2`) playback works out-of-the-box with the built-in open-source HLE engines (`sexypsf` and `aopsf`). Optional custom `hebios.bin` (for Highly Experimental) and `.sf2` SoundFonts (for `MIDI`) can be configured under **Engine Settings (gear icon)**. No copyrighted BIOS or SoundFont files are included in this repository.

---

## License

Formatune is licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).
Third-party decoder licenses and attributions are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
