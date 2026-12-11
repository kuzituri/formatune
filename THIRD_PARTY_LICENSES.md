# Third-Party Licenses & Acknowledgements

Formatune is built upon the following open-source libraries and projects. We are grateful to their authors and maintainers.

| Library / Project | License | Source Repository | Usage in Formatune |
|---|---|---|---|
| **Game_Music_Emu (`libgme`)** | LGPL-2.1 | https://github.com/libgme/game-music-emu | SPC, NSF, NSFE, GBS, VGM, VGZ, HES, AY, GYM, KSS, SAP decoding |
| **vgmstream** | MIT / ISC | https://github.com/vgmstream/vgmstream | Console stream audio (FSB, SVS, PSH, BRSTM, BCSTM, BFSTM, ADX, HCA, DSP, VAG, XA, WAV, WEM, etc.) |
| **libogg & libvorbis** | BSD-3-Clause | https://github.com/xiph/vorbis | Ogg Vorbis & custom Vorbis decoding for vgmstream (FSB5 Vorbis, WEM, OGG) |
| **FFmpeg (`libavformat`, `libavcodec`, `libswresample`, `libavutil`)** | LGPL-2.1-or-later | https://ffmpeg.org/ | Audio-full standalone audio decoding (FLAC, MP3, M4A/AAC/ALAC, Opus, WMA, AIFF, CAF, APE, WavPack, etc.) and vgmstream FFmpeg/MPEG backend |
| **Highly Experimental** | GPL-3.0 | https://gitlab.com/kode54/highly_experimental | PlayStation 1 & 2 (PSF / PSF2) emulation (with optional custom `hebios.bin`) |
| **sexypsf** | GPL-2.0 | https://github.com/CoreDumpling/sexypsf | Built-in open-source HLE PS1 BIOS for zero-setup PSF1 / MINIPSF playback |
| **aopsf** | BSD-3-Clause | https://github.com/derselbst/aopsf | Built-in open-source HLE PS2 IOP/SPU2 engine for zero-setup PSF2 / MINIPSF2 playback |
| **psflib** | MIT | https://gitlab.com/kode54/psflib | PSF specification reference |
| **libxmp** | LGPL-2.1 | https://github.com/libxmp/libxmp | Tracker module decoding (MOD, XM, S3M, IT, MED, STM, MTM, ULT, 669, FAR, etc.) |
| **libopenmpt** | BSD-3-Clause | https://github.com/OpenMPT/openmpt | OpenMPT extended tracker module decoding (MPTM, subsongs, compressed/Ogg/MP3 samples, IT/XM fallback) |
| **viogsf** | GPL-2.0 | https://github.com/kode54/viogsf | Game Boy Advance (GSF / MINIGSF) emulation |
| **vio2sf** | GPL-2.0 | https://gitlab.com/kode54/vio2sf | Nintendo DS (2SF / MINI2SF) emulation |
| **lazyusf2** | GPL-2.0 | https://gitlab.com/kode54/lazyusf2 | Nintendo 64 (USF / MINIUSF) emulation |
| **famitracker-cx** | GPL-2.0 | https://github.com/nukep/famitracker-cx | NES FamiTracker (.ftm / .0cc / .dnm) playback (2A03 + VRC6/VRC7/FDS/MMC5/N106) |
| **RustySynth** | MIT | https://crates.io/crates/rustysynth | Pure-Rust MIDI (.mid/.smf) + SoundFont2 (.sf2) synthesis |
| **flate2 / serde / jni** | MIT / Apache-2.0 | https://crates.io | Rust compression, serialization, and JNI bindings |
| **AndroidX / Jetpack Compose / Material 3** | Apache-2.0 | https://developer.android.com/jetpack | Android Material You user interface |

Formatune as a combined work is distributed under the **GNU General Public License v3.0** (see [LICENSE](LICENSE)).

> **Note on BIOS & SoundFonts**: Formatune includes open-source HLE engines (`sexypsf` for PS1 and `aopsf` for PS2) so `.psf`/`.minipsf` and `.psf2`/`.minipsf2` tracks play out-of-the-box without external files. Formatune does **not** bundle any proprietary console BIOS images (`hebios.bin`) or copyrighted SoundFont (`.sf2`) files; optional custom BIOS (for Highly Experimental) and SoundFonts can be loaded via **Settings (gear icon)**.
