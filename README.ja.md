<div align="center">
  <img src="android/app/src/main/res/mipmap-xxxhdpi/ic_launcher.webp" width="96" height="96" alt="Formatune アイコン" />
  <h1>Formatune</h1>
  <p><strong>Android &amp; Windows (Qt 6) 向けオープンソース・マルチフォーマット レトロゲーム音楽＆トラッカープレイヤー</strong></p>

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
    <a href="README.md">English</a> &nbsp;|&nbsp; <strong>日本語</strong>
  </p>
</div>

---

**Formatune** は、**Modizer**・**ZXTune**・**Droidsound-E** に着想を得た、**Android** および **Windows（Qt 6）** 向けのモダンなオープンソース・マルチフォーマット レトロゲーム音楽／チップチューン／トラッカープレイヤーです。

プラットフォーム非依存の **Rust オーディオエンジン＆DSP コア**（`formatune-core` ＋ 静的リンクされたオープンソース C/C++ デコーダー群）を中核に、Android 版はネイティブ **Kotlin + Jetpack Compose（Material 3 / Material You）**（JNI 経由）、Windows 版は **Python + PySide6（Qt 6）**（`formatune-ffi` 経由）で構築されています。

---

## ダウンロード

署名済み APK は [**GitHub Releases**](https://github.com/kuzituri/formatune/releases/latest) からダウンロードできます。

- **`Formatune-vX.Y.Z-arm64-v8a.apk`（Android 推奨）**: 現行の多くの 64bit ARM Android 端末向けに最適化された軽量ビルド。
- **`Formatune-vX.Y.Z-universal.apk`**: 対応全アーキテクチャ（`arm64-v8a` / `x86_64`）を含む Android ユニバーサルビルド。
- **`Formatune-vX.Y.Z-windows-x64.zip`（Windows デスクトップ）**: Qt 6 UI・`formatune_ffi.dll`・必要な FFmpeg DLL を同梱したポータブル PyInstaller バンドル。
- **`SHA256SUMS.txt`**: Android APK および Windows ZIP の整合性検証用チェックサム。

**動作要件**:
- **Android**: Android 8.0（API 26）以上（Material You 動的カラーは Android 12 以上に対応）。
- **Windows**: Windows 10 / 11（x64）。Python や FFmpeg の個別インストールは不要です。

---

## 主な機能

### リアルタイム・ビジュアライザー＆ピアノロール
- **落下式ピアノロール（Falling Lookahead）**: `MIDI`・`2SF`・`FTM` に対応。VSYNC-PLL 視覚クロック・2SF の無音リードイン自動検出・`AudioTimestamp` による実測ハードウェア出力遅延補正により、音に合わせて滑らかに鍵盤へ着地します。
- **ハードウェアレジスタ／ボイス直結ピアノロール（`PIANO • SEQ`）**: 音源チップのレジスタやシーケンスデータから各チャンネルの音程を直接取得して描画します（`SPC` S-DSP＋BRR 基準音程キャリブレーション、`PSF`/`PSF2` SPU VAG キャリブレーション、`GSF` MP2K 12ch ＋ GBA PSG、`VGM`/`VGZ`/`GYM` YM2612 ＋ SN76489 PSG、`NSF`/`NSFe` 2A03 ＋ VRC6 ＋ DMC、`GBS` GB APU、`MOD`/`XM`/`S3M`/`IT`/`MPTM` ほか）。
- **全 9 オクターブ（C0〜C9）横スクロール**: インライン表示・フルスクリーン表示のどちらでも、109 鍵の全音域を左右ドラッグで自由にスクロールできます。
- **チャンネル別オシロスコープ＆24 バンド・スペクトラムアナライザー**: 最大 **48 チャンネル**＆オートゲイン対応。タップで表示モードを切替可能で、フルスクリーン専用画面も搭載しています。

### チャンネル別ミキサー・音量＆DSP
- **チャンネル別 Mute (M) / Solo (S)**: 音源チップの各ボイス・トラッカーチャンネル・マルチチャンネルストリームをリアルタイムに個別制御（SPU / オシロスコープは最大 48 チャンネル）。
- **プラグイン別・フォーマット別音量（0〜200%）**: デコーダーごと・拡張子ごとの独立したゲイン調整に対応。
- **10 バンド・グラフィックイコライザー**: 32Hz〜16kHz の縦型フェーダー EQ。5 種類のプリセット（*Flat* / *Bass Boost* / *Vocal/Mid* / *Treble Boost* / *V-Shape*）を搭載し、無効時はビット完全透過で動作します。
- **テンポ＆ピッチ制御**: WSOLA タイムストレッチによる独立調整、またはテープ連動での **テンポ（`0.25x`〜`2.00x`）**・**ピッチ（`-12`〜`+12` 半音）** 変更に対応。
- **ステレオ分離＆ハードウェアエフェクト**: ステレオ幅の調整に加え、**SNES SPC700 エコー**と **PS1/PS2 SPU リバーブ**を個別に ON/OFF 可能。
- **ループ・フェード＆シークバー折り返し**: ループ回数指定＋サンプル精度の二次曲線フェードアウト、または **無限ループ（`∞`）** に対応。Android / Windows 双方でループ境界のシークバー折り返しに同期します。

### 快適な Android プレイヤー体験
- **Material 3 / Material You UI**: Android 12+ の Dynamic Color、ダーク／ライトテーマ、アプリ内での **日本語 / 英語** 言語切替に対応。
- **リアルフォルダブラウザ（SAF）**: パンくずリスト・お気に入り・プレイリスト機能・トラック長押しメニューに加え、同一フォルダ内の `.psflib` / `.psf2lib` / `.2sflib` / `.gsflib` / `.usflib` / `.m3u` / `.txth` および同名コンパニオンファイルを自動解決します。
- **音声エクスポート＆クリップボードコピー**: **MP3 / WAV / OGG / FLAC** へのオフライン書き出し（ストレージ保存およびクリップボードコピー）に対応。
- **検索可能なプラグイン別設定画面**: デコーダーごとに整理されたフルスクリーン設定画面とトラック詳細シートを搭載。
- **共存インストール＆バックグラウンド再生**: Release・**Beta**・**Debug** 版の同時インストールに対応。動的 `AudioTrack` バッファ制御と無限ループ折り返しに同期した `MediaSession` 通知シークバーを備えています。

### Windows デスクトップ版（Qt 6）
- **`formatune-ffi` 経由の共通 Rust エンジン**: WASAPI（`cpal`）によるネイティブ再生で、Android 版と同一の DSP・EQ・WSOLA・シーケンスパーサーおよび起動時動的ロードの **vgmstream 全 717 拡張子**を共有。
- **フルビジュアライザー＆DSP パネル**: ピアノロール・オシロスコープ・スペクトラム・チャンネル別 Mute/Solo・分割済み DSP パネル・無限ループシークバー折り返しを搭載。
- **ポータブル配布パッケージ**: PyInstaller（`--onedir --windowed`）で `formatune_ffi.dll` と FFmpeg 共有 DLL を同梱した ZIP としてリリース。

---

## 対応フォーマット＆音源エンジン

**12 種類のオープンソース音源エンジン**を統合しています（設計詳細は [docs/DECODERS.md](docs/DECODERS.md) を参照）。

| エンジン | 対応フォーマット | 主な特徴 |
|---|---|---|
| **Game_Music_Emu (`libgme`)** | `SPC`, `NSF`, `NSFE`, `GBS`, `VGM`, `VGZ`, `HES`, `AY`, `GYM`, `KSS`, `SAP` | チャンネル別 Mute/Solo、SPC700 ハードウェアエコー切替、ハードウェアレジスタ直結ピアノロール（SPC / VGM / NSF+VRC6 / GBS）、M3U / Shift-JIS / NSF2 メタデータ対応 |
| **vgmstream + libvorbis + FFmpeg 7.1.1 (Audio-Full)** | **vgmstream 全 717 拡張子**（`vgmstream_get_formats()` / `VgmstreamExtensions.kt` 準拠）：`FSB`, `SVS`, `PSH`, `BRSTM`, `BCSTM`, `BFSTM`, `ADX`, `HCA`, `DSP`, `IDSP`, `VAG`, `XA`, `WEM`, `SCD`, `ACB`/`AWB`, `MSF`, `STR`, `AIX`, `GENH`, `HPS`, `AST`, `RSD`, `RWSD`, `ATRAC3/3+`, `XMA` ほか、および汎用 `FLAC`, `MP3`, `M4A` (`AAC`/`ALAC`), `Opus`, `OGG`, `WAV`, `WMA`, `AIFF`, `CAF`, `APE`, `WavPack`, `TTA`, `TAK` | メモリ内 `AVIOContext` / `libstreamfile_t`、`.txth` および同名コンパニオンファイル解決（`.acb`+`.awb` / `.mih`+`.mib` / `.xwb`+`.xsb` 等）、メタデータ＆ループタグ完全対応、マルチチャンネルミュート、MP4/M4A `stco` 自動修復 |
| **sexypsf** & **aopsf** | `PSF`, `MINIPSF`, `PSF2`, `MINIPSF2`（+ `.psflib` / `.psf2lib`） | オープンソース HLE PS1/PS2 エンジン内蔵（外部 BIOS 不要で即再生）、SPU VAG ライブピアノロール対応 |
| **Highly Experimental** | `PSF`, `MINIPSF`, `PSF2`, `MINIPSF2` | 任意の `hebios.bin` を設定すると 24ch/48ch SPU 個別 Mute/Solo・SPU リバーブ・ライブピアノロールが利用可能 |
| **libopenmpt** & **libxmp** | `MPTM`, `MOD`, `XM`, `S3M`, `IT`, `MED`, `STM`, `MTM`, `ULT`, `669`, `FAR`, `OKT`, `PTM`, `MDL`, `IMF`, `AMF`, `DBM`, `UMX` など 50 形式以上 | 最大 32ch Mute/Solo、サブソング、Ogg/MP3/FLAC サンプル、トラッカー直接ピアノロール対応 |
| **viogsf** | `GSF`, `MINIGSF`（+ `.gsflib`） | GBA 6ch Mute/Solo、DirectSound 補間／デクリック／フィルタ設定、MP2K 12ch ＋ PSG ライブピアノロール対応 |
| **vio2sf** | `2SF`, `MINI2SF`（+ `.2sflib`） | Nintendo DS 16ch Mute/Solo、Nitro SSEQ 落下式ピアノロール対応 |
| **lazyusf2** | `USF`, `MINIUSF`（+ `.usflib`） | Nintendo 64 音源再生、HLE/LLE RSP オーディオ切替 |
| **famitracker-cx** | `FTM`, `0CC`, `DNM` | FamiTracker / 0CC / Dn-FamiTracker（2A03 + VRC6/VRC7/FDS/MMC5/N106/S5B）、マルチトラック、落下式ピアノロール対応 |
| **RustySynth** | `MID`, `MIDI`, `SMF`, `RMI`（+ `.sf2` SoundFont2） | Pure Rust 製 SoundFont2 シンセサイザー、落下式ピアノロール対応 |
| **Built-in Demo** | 内蔵 Pure Rust 4ch 8-bit チップチューンデモ | インストール直後にチャンネル別 Mute/Solo を試せるデモ音源 |

---

## アーキテクチャ

``text
formatune/
├── rust/
│   ├── formatune-core/           # プラットフォーム非依存の Rust オーディオエンジン・DSP・EQ・WSOLA・シーケンスパーサー
│   │   └── src/
│   │       ├── decoder/          # モジュール化デコーダー＋ gme_meta.rs / loader.rs
│   │       └── dsp/sequence/     # モジュール化シーケンスパーサー (mod, smf, nspc, sseq)
│   ├── formatune-android/        # Android JNI 共有ライブラリ (libformatune.so)
│   ├── formatune-ffi/            # 共通 C ABI 共有ライブラリ (formatune_ffi.dll: audio_out, inspect, export)
│   ├── formatune-*-sys/          # 静的 C/C++ FFI クレート (gme, vgmstream, he, sexypsf, aopsf, xmp, gsf, 2sf, usf, ftm, openmpt)
│   └── vendor/                   # 外部オープンソースデコーダーの Git サブモジュール
├── android/                      # Kotlin + Jetpack Compose (Material 3) Android アプリ
├── qt/                           # Python + PySide6 (Qt 6) Windows デスクトップアプリ (config, library, dsp_panel, ffi)
├── scripts/                      # FFmpeg 7.1.1 静的ビルドスクリプト (Android NDK / Linux ホスト)
└── docs/                         # 技術ドキュメント (DECODERS.md)
``

---

## ソースからのビルド

### 前提条件
- **Rust ツールチェーン**（`rustup`）および Android ターゲット、`cargo-ndk`:
  ``bash
  rustup target add aarch64-linux-android x86_64-linux-android
  cargo install cargo-ndk
  ``
- **Android SDK（API 36）** および **Android NDK（r27 以上）**
- **JDK 17** または **21**
- **`nasm`** および標準の POSIX ビルドツール（FFmpeg 7.1.1 の静的ビルドに必要）

### ビルド手順
``bash
# 1. サブモジュールを含めてクローン
git clone --recursive https://github.com/kuzituri/formatune.git
cd formatune

# 2. Android NDK 向け静的 FFmpeg 7.1.1（audio-full）をビルド
bash scripts/build-ffmpeg-android.sh

# 3. （任意）Linux ホスト向け FFmpeg をビルドして Rust コアの単体テストを実行
bash scripts/build-ffmpeg-linux.sh
cargo test --manifest-path rust/Cargo.toml -p formatune-core

# 4. Android 向けネイティブ JNI ライブラリをクロスコンパイル (arm64-v8a & x86_64)
cd rust
cargo ndk -P 26 -t arm64-v8a -t x86_64 -o ../android/app/src/main/jniLibs build --release -p formatune-android

# 5. Android APK をビルド
cd ../android
./gradlew assembleDebug
``

### Windows デスクトップ版（Qt 6）のビルド＆パッケージング
``powershell
# 1. 共有 FFmpeg DLL を導入（未インストールの場合）
winget install --id Gyan.FFmpeg.Shared -e

# 2. Rust C ABI ライブラリ（formatune_ffi.dll）をビルド
cd rust
cargo build --release -p formatune-ffi

# 3. Python 依存関係を導入してソースから起動
cd ..
pip install -r qt/requirements.txt
python qt/main.py

# 4. （任意）PyInstaller でポータブルバンドルを作成
pip install pyinstaller
pyinstaller --noconfirm --onedir --windowed --name Formatune `
  --add-data "android/app/src/main/res/mipmap-xxxhdpi/ic_launcher.webp;." `
  --add-binary "rust/target/release/formatune_ffi.dll;." `
  qt/main.py
``

> **補足**: PlayStation 1（`PSF`/`MINIPSF`）および PlayStation 2（`PSF2`/`MINIPSF2`）の再生は、内蔵のオープンソース HLE エンジン（`sexypsf` / `aopsf`）により外部 BIOS なしでそのまま動作します。任意の `hebios.bin`（Highly Experimental 用）や `.sf2` SoundFont（`MIDI` 用）は **エンジン設定** から指定できます。本リポジトリには著作権で保護された BIOS や SoundFont ファイルは含まれていません。

---

## ライセンス

Formatune は **GNU General Public License v3.0** のもとで公開されています — 詳細は [LICENSE](LICENSE) をご覧ください。  
サードパーティ製デコーダーのライセンスおよび帰属表示は [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) に記載しています。