# Formatune

Android 向けの多フォーマット・レトロゲーム音楽プレーヤー（Modizer / ZXTune / Droidsound-E インスパイア）。
**Rust コア音源エンジン** + **Kotlin / Jetpack Compose (Material 3 / Material You)** で構築しています。

## 主な特徴
- **オープンソース音源デコーダー 6 エンジン統合**（[docs/DECODERS.md](docs/DECODERS.md)）
  - **Game_Music_Emu (`libgme`)**: `SPC` (SNES 8ch DSP + ハードウェアエコー切替), `NSF`, `NSFE`, `GBS`, `VGM`, `VGZ`, `HES`, `AY`, `GYM`, `KSS`, `SAP`
  - **VGMStream (`vgmstream`)**: `BRSTM`, `BCSTM`, `BFSTM`, `ADX`, `HCA`, `DSP`, `IDSP`, `VAG`, `XA`, `WAV`, `FSB`, `WEM`, `STR` 等（インメモリ `libstreamfile_t`、自動ループ連携、マルチチャンネルミュート）
  - **Highly Experimental (`highly_experimental`) + Pure Rust PSF/PSF2FS パーサー**: `PSF`, `MINIPSF`, `PSF2`, `MINIPSF2`（24ch SPU 個別ミュート、SPU リバーブ、音程不変テンポ、SAF 同一フォルダ内 `.psflib`/`.psf2lib` 自動解決、`hebios.bin` / PS2 BIOS 対応）
  - **libxmp (`libxmp`)**: `MOD`, `XM`, `S3M`, `IT`, `MED`, `STM`, `MTM`, `ULT`, `669`, `FAR` 等 50+ トラッカー形式（最大 32ch 個別ミュート、音程不変テンポ、サブソング）
  - **viogsf (`viogsf`)**: GBA `GSF`, `MINIGSF` + `.gsflib`（6ch 個別ミュート、外部 BIOS 不要）
  - **RustySynth (`rustysynth`)**: `MID`, `MIDI`, `SMF`, `RMI` + SoundFont2 (`.sf2`)
  - **内蔵デモ音源 (Pure Rust)**: 4ch 8-bit チップチューン（3サブトラック）
- **チャンネル別 Mute / Solo ミキサー**
- **テンポ (0.25x〜2.00x) & ピッチ (-12〜+12 半音) 独立／連動制御**
- **ループ回数・無限ループ (∞)・サンプル精度フェードアウト制御**
- **Material 3 / Material You UI**（Android 12+ Dynamic Color、デュアルビジュアライザー 波形⇄24バンドスペクトラム、検索・お気に入り、トラック詳細シート、SAF フォルダ永続化、バックグラウンド再生）

## ビルド方法

```bash
# 1. サブモジュール込みでクローン
git clone --recursive https://github.com/kuzituri/formatune.git
cd formatune

# 2. Rust コアのユニットテスト
cargo test --manifest-path rust/Cargo.toml -p formatune-core

# 3. Android ネイティブライブラリ (.so) をビルド
cd rust
cargo ndk -P 26 -t x86_64 -t arm64-v8a -o ../android/app/src/main/jniLibs build -p formatune-android --release

# 4. Android デバッグ APK をビルド
cd ../android
./gradlew assembleDebug
```
