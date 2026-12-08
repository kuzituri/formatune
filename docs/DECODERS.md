# Formatune — Open-Source Decoder Architecture & Roadmap

Formatune は **Modizer**・**ZXTune**・**Droidsound-E (`droidsounde/plugins`)** の構成を参考に、すべての音源デコーダーを **オープンソースライブラリ** で構成し、Rust コア (`formatune-core`) の共通 `AudioDecoder` trait にプラガブルに統合する設計を採用しています。

## 1. 実装済みデコーダー（7 エンジン統合済み）

| デコーダー | 参照元 | オープンソースライブラリ / ライセンス | 対応フォーマット | チャンネル・DSP 制御 |
|---|---|---|---|---|
| **GME (SPC強化済)** | Modizer / ZXTune / Droidsound-E (`GMEPlugin`) | [libgme / Game_Music_Emu](https://github.com/libgme/game-music-emu) (LGPL-2.1) | `SPC`, `NSF`, `NSFE`, `GBS`, `VGM`, `VGZ` (`flate2` 展開), `HES`, `AY`, `GYM`, `KSS`, `SAP` | チャンネル名取得・個別 Mute/Solo・SNES SPC エコー ON/OFF |
| **VGMStream** | Modizer / Droidsound-E (`VGMStreamPlugin`) | [vgmstream](https://github.com/vgmstream/vgmstream) (MIT/ISC) | `BRSTM`, `BCSTM`, `BFSTM`, `ADX`, `HCA`, `DSP`, `IDSP`, `VAG`, `XA`, `WAV`, `FSB`, `WEM`, `STR`, `AIX`, `GENH`, `HPS`, `AST`, `RSD`, `RWSD` 等 | マルチチャンネル個別 Mute/Solo・自動ループポイント連携・自動リサンプル |
| **sexypsf (内蔵 HLE BIOS)** | Modizer / オープンソース PS1 HLE | [sexypsf](https://github.com/CoreDumpling/sexypsf) (GPL-2.0) + Pure Rust PSF パーサー | `PSF`, `MINIPSF` + `.psflib`（外部 BIOS 不要・内蔵オープンソース HLE PS1 BIOS で即再生） | SPU リバーブ ON/OFF・音程不変テンポ変更・SAF 同一フォルダ `.psflib` 自動解決 |
| **Highly Experimental** | Modizer / Droidsound-E (`HEPlugin`) | [highly_experimental](https://gitlab.com/kode54/highly_experimental) + Pure Rust PSF/PSF2FS パーサー | `PSF`, `MINIPSF`, `PSF2`, `MINIPSF2`（任意設定の `hebios.bin` / PS2 BIOS 使用時） | 24ch SPU 個別 Mute/Solo・SPU リバーブ ON/OFF・音程不変テンポ変更・SAF 同一フォルダ `.psflib`/`.psf2lib` 自動解決 |
| **libxmp** | Modizer / ZXTune / Droidsound-E | [libxmp](https://github.com/libxmp/libxmp) (LGPL-2.1) | `MOD`, `XM`, `S3M`, `IT`, `MED`, `STM`, `MTM`, `ULT`, `669`, `FAR`, `OKT`, `PTM`, `MDL`, `IMF`, `AMF`, `DBM`, `UMX` 等 50+ 形式 | 最大 32ch トラッカー個別 Mute/Solo・音程不変テンポ・ステレオ分離・サブソング対応 |
| **viogsf (GBA)** | Modizer / ZXTune / Droidsound-E | [viogsf](https://github.com/kode54/viogsf) (GPL-2.0) + Pure Rust PSF パーサー | `GSF`, `MINIGSF` + `.gsflib`（SAF 同一フォルダ自動解決、外部 BIOS 不要） | GBA 6ch（Pulse 1/2, Wave, Noise, DirectSound A/B）個別 Mute/Solo |
| **RustySynth (MIDI)** | Modizer / Droidsound-E (`MIDIPlugin`) | [rustysynth](https://crates.io/crates/rustysynth) (MIT, Pure Rust) | `MID`, `MIDI`, `SMF`, `RMI` + SoundFont2 (`.sf2`) | テンポ変更・SoundFont2 切替・ステレオ Mute/Solo |
| **Built-in Demo** | Formatune オリジナル | Pure Rust (`formatune-core`) | 内蔵 4ch 8-bit APU デモ (3トラック) | 4ch 個別 Mute/Solo 対応 |

---

## 2. 拡張デコーダー計画（Droidsound-E / Modizer / ZXTune 準拠）

### Tier 1（最優先で統合予定）
| プラグイン枠 | 参照元 | 採用オープンソースライブラリ | 対応フォーマット |
|---|---|---|---|
| **Tracker Modules** | Modizer / ZXTune / Droidsound-E (`OpenMPTPlugin`) | **libopenmpt** (BSD-3-Clause) | `MOD`, `XM`, `S3M`, `IT`, `MPTM`, `MED`, `STM`, `MTM`, `ULT`, `669`, `FAR` 等 50+ 形式 |
| **Commodore 64 SID** | Modizer / ZXTune / Droidsound-E (`SidplayfpPlugin`) | **libsidplayfp** (GPL-2.0) | `SID`, `PSID`, `RSID` (MOS 6581 / 8580) |
| **Advanced VGM / Arcade** | Modizer / Droidsound-E (`VGMPlugin`) | **libvgm** (GPL-2.0 / BSD) | `VGM`, `VGZ` (YM2151, YM2608, YM2610, YM2612, OPL3, QSound, SegaPCM 等 30+ チップ) |
| **MIDI + SoundFont** | Modizer / Droidsound-E (`MIDIPlugin`) | **RustySynth** (MIT, Pure Rust) / **FluidSynth** (LGPL-2.1) | `MID`, `SMF`, `RMI` + `SF2` SoundFont |

### Tier 2（レトロPC・コンソール特化デコーダー）
| プラグイン枠 | 参照元 | 採用オープンソースライブラリ | 対応フォーマット |
|---|---|---|---|
| **AdLib / OPL FM** | Modizer / Droidsound-E (`AdPlugin`) | **AdPlug** (LGPL-2.1) | `RAD`, `DRO`, `IMF`, `HSC`, `A2M`, `S3M (OPL)` 等 |
| **Atari 8-bit** | Modizer / ZXTune / Droidsound-E (`ASAPPlugin`) | **ASAP** (GPL-2.0) | `SAP`, `CMC`, `MPT`, `RMT`, `TMC`, `TM2` |
| **Atari ST / Amiga** | Modizer / Droidsound-E (`SC68Plugin`, `STSoundPlugin`, `UADEPlugin`, `HivelyPlugin`) | **sc68** / **StSound** / **HivelyTracker** / **UADE** | `SC68`, `SNDH`, `YM`, `AHX`, `HVL`, Amiga 各種 |
| **PC-98 / X68000 / MSX** | Droidsound-E (`PMDPlugin`, `S98Plugin`, `MDX2Plugin`, `KSSPlugin`) | **libkss** / **mdxdrv** / **PMDWin** / **S98** | `KSS`, `MGS`, `MDX`, `PDX`, `M`, `M2`, `S98` |
| **Modern Chiptune Tracker** | Droidsound-E (`FurnacePlugin`) | **Furnace** (GPL-2.0) | `FUR`, `DMF` |

### Tier 3（xSF・ゲーム機ストリーム音声）
| プラグイン枠 | 参照元 | 採用オープンソースライブラリ | 対応フォーマット |
|---|---|---|---|
| **PlayStation / Console xSF** | Modizer / Droidsound-E (`HEPlugin`, `HQPlugin`, `HTPlugin`, `NDSPlugin`, `SNSFPlugin`, `USFPlugin`, `mGBAPlugin`) | **Highly Experimental / Highly Quixotic / Highly Theoretical / vio2sf / lazyusf2 / mGBA** | `PSF`, `PSF2`, `QSF`, `SSF`, `DSF`, `2SF`, `SNSF`, `USF`, `GSF` |
| **Game Stream Audio** | Droidsound-E (`VGMStreamPlugin`) | **vgmstream** (ISC/MIT) | `BRSTM`, `BCSTM`, `ADX`, `HCA`, `FSB`, `WEM` 等 |

---

## 3. Rust コア側の統合ルール
すべてのデコーダーは以下の統一インターフェースで組み込みます：
1. `rust/vendor/<lib>` にオープンソースリポジトリを配置（または Pure Rust クレートを採用）
2. `rust/formatune-<name>-sys` で Android NDK (`x86_64` + `arm64-v8a`) 向け静的ビルドを構成
3. `rust/formatune-core/src/decoder/<name>.rs` で `AudioDecoder` trait を実装
4. 共通の `ChannelMixer`・`PitchResampler`・`LoopFadeController` が全デコーダーで自動的に機能する

---

## 4. PSF / xSF 系デコーダー実装時の既知バグ対策（設計メモ）

既存の Android / iOS レトロ音楽プレーヤー（Droidsound-E / Modizer 等）の PSF プラグイン実装で発生しやすい不具合・落とし穴を踏まえ、Formatune では Rust コア側で以下を根本対策しています。

1. **PSF2 / MINIPSF2 のサンプリングレート不整合**
   - `HEPlugin.load()` が `endsWith(".psf2")` のみ判定しており `.minipsf2` が 44.1kHz 扱いになる問題。
   - **対策**: 拡張子ではなく PSF ヘッダのバージョンバイト（`0x01` = PSF1: 44.1kHz, `0x02` = PSF2: 48kHz）とリサンプラーで統一処理。
2. **無音スキップ (`checkSilence`) のバッファ超過・無限ループ**
   - 出力バッファ長を無視した 44100 サンプル固定 `arraycopy` によるクラッシュ、および完全無音時の無限ループ。
   - **対策**: 上限時間（例: 最大 5 秒）付きで安全にスキップし、出力バッファ長を厳守。
3. **`PSFFile` タグパーサーの UTF-8 / バッファ長 / 時間パースバグ**
   - `utf8=1` 時に `offset/length` を無視して先頭からデコードするバグ、1024 バイト固定バッファによるタグ欠損、`split("=")` の値欠損、`HH:MM:SS.mmm` / 小数秒のパース不良、キー大小文字未正規化。
   - **対策**: Rust で PSF 仕様準拠の可変長タグパーサー（case-insensitive、UTF-8 / Shift-JIS 自動判定、ミリ秒精度、`split_once('=')`）を共通実装し、GSF / PSF / PSF2 / 2SF / USF 等すべてで共用。
4. **`_lib` / `_libN` 依存解決・BIOS パス・`static` 状態汚染**
   - 循環 `_lib` 参照防止、Android SAF 環境でも動く仮想ファイルローダー（同一フォルダ内の `.psflib` / `.gsflib` を URI 経由で解決）、BIOS (`hebios.bin` 等) のアプリ内ストレージ管理、インスタンス単位の完全な状態分離（`static` 排除）。

