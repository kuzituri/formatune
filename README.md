# Formatune

**Formatune** is a modern, open-source multi-format retro game & tracker music player for Android, inspired by **Modizer**, **ZXTune**, and **Droidsound-E**.

Built with a **Rust audio core** (`formatune-core` + C/C++ open-source decoders via JNI) and a native **Kotlin + Jetpack Compose (Material 3 / Material You)** interface.

---

## Features

- **6 Open-Source Audio Engines** (details in [docs/DECODERS.md](docs/DECODERS.md)):
  - **Game_Music_Emu (`libgme`)**: `SPC` (SNES 8ch S-DSP + hardware echo toggle), `NSF`, `NSFE`, `GBS`, `VGM`, `VGZ`, `HES`, `AY`, `GYM`, `KSS`, `SAP`
  - **vgmstream**: `BRSTM`, `BCSTM`, `BFSTM`, `ADX`, `HCA`, `DSP`, `IDSP`, `VAG`, `XA`, `WAV`, `FSB`, `WEM`, `STR`, `AIX`, `GENH`, `HPS`, `AST`, `RSD`, `RWSD` (in-memory `libstreamfile_t`, automatic loop points & multi-channel mute)
  - **Highly Experimental + Pure-Rust PSF/PSF2FS Parser**: `PSF`, `MINIPSF`, `PSF2`, `MINIPSF2` (24ch SPU mute/solo, reverb toggle, pitch-preserving tempo, automatic `.psflib`/`.psf2lib` resolution in SAF folders)
  - **libxmp**: `MOD`, `XM`, `S3M`, `IT`, `MED`, `STM`, `MTM`, `ULT`, `669`, `FAR`, `OKT`, `PTM`, `MDL`, `IMF`, `AMF`, `DBM`, `UMX` (50+ tracker formats, up to 32ch mute/solo, subsongs)
  - **viogsf**: `GSF`, `MINIGSF` + `.gsflib` (Game Boy Advance 6ch mute/solo, no external BIOS required)
  - **RustySynth**: `MID`, `MIDI`, `SMF`, `RMI` + SoundFont2 (`.sf2`)
  - **Built-in Demo**: 4-channel Pure-Rust 8-bit chiptune showcase + bundled sample tracks
- **Per-Channel Mixer**: Real-time **Mute (M)** / **Solo (S)** per sound chip voice or stream channel
- **Tempo & Pitch Control**: Independent or tape-linked Tempo (`0.25x`–`2.00x`) and Pitch (`-12` to `+12` semitones) + Stereo Separation + Hardware Echo / Reverb toggle
- **Loop & Fade Control**: Finite loop count + sample-accurate quadratic fade-out, or **Infinite Loop (`∞`)**
- **Material 3 / Material You UI**: Dynamic Color (Android 12+), tap-to-switch **Oscilloscope / 24-band Spectrum Analyzer**, Track Details sheet, Library search & Favorites, persistent SAF folders, background playback

---

## Architecture

```text
formatune/
├── rust/
│   ├── formatune-core/           # Platform-independent Rust audio engine & DSP
│   ├── formatune-android/        # Android JNI cdylib (libformatune.so)
│   ├── formatune-*-sys/          # Static C/C++ FFI crates (gme, vgmstream, he, xmp, gsf)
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

> **Note**: For `PSF`/`PSF2` playback, load your own `hebios.bin` (or PS2 BIOS) via **Library → Set PSF BIOS**. For `MIDI` playback, load a `.sf2` SoundFont via **Library → Set SF2 (MIDI)**. No copyrighted BIOS or SoundFont files are included in this repository.

---

## License

Formatune is licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).
Third-party decoder licenses and attributions are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
