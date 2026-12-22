"""ctypes FFI bindings for Formatune's native Rust audio engine (formatune_ffi.dll)."""

from __future__ import annotations

import ctypes
import json
import os
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any

CHANNEL_WAVE_SAMPLES = 64
MAX_SCOPE_CHANNELS = 48
EQ_BAND_COUNT = 10
EQ_FREQUENCIES_HZ = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]

SUPPORTED_EXTENSIONS: set[str] = {
    # Chiptune / Console (libgme, PSF/PSF2, GSF/2SF/USF, FamiTracker, etc.)
    "spc", "nsf", "nsfe", "gbs", "hes", "kss", "sap", "ay", "gym",
    "vgm", "vgz", "psf", "minipsf", "psf2", "minipsf2",
    "2sf", "mini2sf", "gsf", "minigsf", "usf", "miniusf",
    "s98", "mdx", "sid", "psid", "rsid", "ftm", "0cc", "dnm",
    # MIDI (RustySynth)
    "mid", "midi", "rmi", "smf",
    # Tracker (libxmp / libopenmpt)
    "mod", "xm", "it", "s3m", "mptm", "mtm", "669", "amf", "ams",
    "dbm", "dmf", "dsm", "far", "gdm", "imf", "j2b", "mdl", "med",
    "mo3", "mt2", "okt", "plm", "psm", "ptm", "stm", "ult", "umx",
    "sfx", "m15", "digi",
    # Standard & Lossless Audio (FFmpeg / libvorbis / vgmstream)
    "mp3", "mp2", "mp1", "flac", "fla", "m4a", "m4b", "mp4", "aac", "alac",
    "opus", "oga", "spx", "ogg", "logg", "wav", "lwav", "wma",
    "aiff", "aif", "aifc", "caf", "ape", "wv", "tta", "tak", "mpc",
    "mka", "webm", "ac3", "eac3", "dts",
    # VGMStream core fallback set (augmented at runtime with all 700+ libvgmstream formats)
    "fsb", "wem", "svs", "psh", "vsv", "scd", "awb", "acb", "adx", "hca", "aix",
    "brstm", "bcstm", "bfstm", "bfwav", "bcwav", "brwav", "bwav", "dsp", "idsp",
    "vag", "svag", "xa", "str", "msf", "ss2", "ads", "genh", "txth", "hps", "ast",
    "rsd", "rwsd", "rws", "snd", "xwb", "xma", "at3", "aa3", "oma", "bnsf", "bns",
    "ktss", "bgw", "sfd", "thp", "baf", "asf", "ckd", "csb", "eaac", "g1l", "ikm",
    "isd", "mus", "nxa", "p3d", "sab", "sad", "sd9", "sgb", "sgd", "smh", "sng",
    "sps", "stma", "swav", "vgs", "vs", "mib", "mih", "int", "raw", "pcm", "adp",
    "bnk", "txtp", "vgmstream",
}

MULTITRACK_EXTENSIONS: frozenset[str] = frozenset({
    "gbs", "nsf", "nsfe", "hes", "ay", "kss", "sap",
    "ftm", "0cc", "dnm", "mptm", "sid", "psid", "rsid",
    "fsb", "awb", "acb", "xwb", "xsb", "rwsd", "sab", "bnk",
    "afs2", "2dx", "2dx9", "abk", "acx", "akb", "baf", "bns",
    "csb", "g1l", "p3d", "scd", "sgb", "sps", "vgs", "xwc", "txtp",
})


def is_supported_audio(path: Path) -> bool:
    return path.suffix.lstrip(".").lower() in SUPPORTED_EXTENSIONS


def format_badge(path_or_name: str) -> str:
    ext = Path(path_or_name).suffix.lstrip(".").upper()
    return ext if ext else "AUDIO"


def _find_dll_dir() -> Path:
    """Locate formatune_ffi.dll in frozen PyInstaller bundle or dev repo layout."""
    candidates: list[Path] = []
    if getattr(sys, "frozen", False):
        candidates.append(Path(sys.executable).resolve().parent)
        meipass = getattr(sys, "_MEIPASS", None)
        if meipass:
            candidates.append(Path(meipass))
    here = Path(__file__).resolve()
    repo_root = here.parents[2]
    candidates.extend([
        repo_root / "rust" / "target" / "release",
        repo_root / "rust" / "target" / "debug",
        repo_root / "qt",
    ])
    for d in candidates:
        if (d / "formatune_ffi.dll").is_file():
            return d
    raise FileNotFoundError(
        "formatune_ffi.dll not found. Build it with: cargo build --release -p formatune-ffi"
    )


@dataclass
class VizFrame:
    position_ms: int
    is_playing: bool
    is_fading: bool
    waveform: list[float]
    spectrum: list[float]
    channel_count: int
    channel_waveforms: list[float]
    note_channel_count: int
    channel_notes: list[float]
    falling_supported: bool
    falling_note_count: int
    falling_notes: list[float]


class FormatuneEngineFFI:
    """Thread-safe high-level Python wrapper over formatune_ffi.dll."""

    def __init__(self) -> None:
        dll_dir = _find_dll_dir()
        if os.name == "nt":
            # Ensure FFmpeg DLLs colocated in rust/target/release resolve cleanly.
            self._dll_dir_handle = os.add_dll_directory(str(dll_dir))
        self._lib = ctypes.CDLL(str(dll_dir / "formatune_ffi.dll"))
        self._bind_signatures()
        self._sync_vgmstream_extensions()
        self._handle = self._lib.formatune_create()
        if not self._handle:
            raise RuntimeError("formatune_create() returned null handle")

        # Preallocated scratch buffers for zero-allocation 60fps viz polling
        self._wave_buf = (ctypes.c_float * 512)()
        self._spec_buf = (ctypes.c_float * 64)()
        self._ch_wave_buf = (ctypes.c_float * (MAX_SCOPE_CHANNELS * CHANNEL_WAVE_SAMPLES))()
        self._ch_note_buf = (ctypes.c_float * (MAX_SCOPE_CHANNELS * 3))()
        self._falling_buf = (ctypes.c_float * (512 * 5))()

        self._c_pos_ms = ctypes.c_uint64(0)
        self._c_playing = ctypes.c_int32(0)
        self._c_fading = ctypes.c_int32(0)
        self._c_ch_count = ctypes.c_uint32(0)
        self._c_note_ch = ctypes.c_uint32(0)
        self._c_fall_sup = ctypes.c_int32(0)
        self._c_fall_cnt = ctypes.c_uint32(0)

    def _bind_signatures(self) -> None:
        lib = self._lib
        c_void_p = ctypes.c_void_p
        c_char_p = ctypes.c_char_p
        c_int32 = ctypes.c_int32
        c_uint32 = ctypes.c_uint32
        c_uint64 = ctypes.c_uint64
        c_float = ctypes.c_float
        c_double = ctypes.c_double
        c_float_p = ctypes.POINTER(ctypes.c_float)

        lib.formatune_create.argtypes = []
        lib.formatune_create.restype = c_void_p

        lib.formatune_destroy.argtypes = [c_void_p]
        lib.formatune_destroy.restype = None

        lib.formatune_free_string.argtypes = [c_void_p]
        lib.formatune_free_string.restype = None

        lib.formatune_sample_rate.argtypes = [c_void_p]
        lib.formatune_sample_rate.restype = c_uint32

        lib.formatune_load_file.argtypes = [c_void_p, c_char_p]
        lib.formatune_load_file.restype = c_void_p

        lib.formatune_load_file_track.argtypes = [c_void_p, c_char_p, c_uint32]
        lib.formatune_load_file_track.restype = c_void_p

        lib.formatune_inspect_subtracks.argtypes = [c_char_p]
        lib.formatune_inspect_subtracks.restype = c_void_p

        lib.formatune_inspect_file_meta.argtypes = [c_char_p]
        lib.formatune_inspect_file_meta.restype = c_void_p

        if hasattr(lib, "formatune_vgmstream_extensions_json"):
            lib.formatune_vgmstream_extensions_json.argtypes = []
            lib.formatune_vgmstream_extensions_json.restype = c_void_p

        lib.formatune_load_demo.argtypes = [c_void_p]
        lib.formatune_load_demo.restype = c_void_p

        lib.formatune_select_track.argtypes = [c_void_p, c_uint32]
        lib.formatune_select_track.restype = c_void_p

        lib.formatune_snapshot_json.argtypes = [c_void_p]
        lib.formatune_snapshot_json.restype = c_void_p

        lib.formatune_toggle_play.argtypes = [c_void_p]
        lib.formatune_toggle_play.restype = c_int32

        lib.formatune_seek_ms.argtypes = [c_void_p, c_uint64]
        lib.formatune_seek_ms.restype = c_int32

        lib.formatune_set_master_volume.argtypes = [c_void_p, c_float]
        lib.formatune_set_master_volume.restype = None

        lib.formatune_take_track_ended.argtypes = [c_void_p]
        lib.formatune_take_track_ended.restype = c_int32

        lib.formatune_toggle_voice_mute.argtypes = [c_void_p, c_uint32]
        lib.formatune_toggle_voice_mute.restype = None

        lib.formatune_toggle_voice_solo.argtypes = [c_void_p, c_uint32]
        lib.formatune_toggle_voice_solo.restype = None

        lib.formatune_reset_mixer.argtypes = [c_void_p]
        lib.formatune_reset_mixer.restype = None

        lib.formatune_set_tempo.argtypes = [c_void_p, c_double]
        lib.formatune_set_tempo.restype = None

        lib.formatune_set_pitch.argtypes = [c_void_p, c_double]
        lib.formatune_set_pitch.restype = None

        lib.formatune_set_link_tempo_pitch.argtypes = [c_void_p, c_int32]
        lib.formatune_set_link_tempo_pitch.restype = None

        lib.formatune_reset_tempo_pitch.argtypes = [c_void_p]
        lib.formatune_reset_tempo_pitch.restype = None

        lib.formatune_set_loop_mode.argtypes = [c_void_p, c_int32]
        lib.formatune_set_loop_mode.restype = None

        lib.formatune_set_loop_count.argtypes = [c_void_p, c_uint32]
        lib.formatune_set_loop_count.restype = None

        lib.formatune_set_fade_secs.argtypes = [c_void_p, c_uint32]
        lib.formatune_set_fade_secs.restype = None

        lib.formatune_set_default_length_secs.argtypes = [c_void_p, c_uint32]
        lib.formatune_set_default_length_secs.restype = None

        lib.formatune_set_stereo_depth.argtypes = [c_void_p, c_double]
        lib.formatune_set_stereo_depth.restype = None

        lib.formatune_set_echo_enabled.argtypes = [c_void_p, c_int32]
        lib.formatune_set_echo_enabled.restype = None

        lib.formatune_set_eq_json.argtypes = [c_void_p, c_char_p]
        lib.formatune_set_eq_json.restype = c_int32

        lib.formatune_set_decoder_settings_json.argtypes = [c_void_p, c_char_p]
        lib.formatune_set_decoder_settings_json.restype = c_int32

        lib.formatune_set_soundfont_file.argtypes = [c_char_p]
        lib.formatune_set_soundfont_file.restype = c_void_p

        lib.formatune_set_psf_bios_file.argtypes = [c_char_p]
        lib.formatune_set_psf_bios_file.restype = c_void_p

        lib.formatune_get_viz_header.argtypes = [
            c_void_p,
            ctypes.POINTER(c_uint64),
            ctypes.POINTER(c_int32),
            ctypes.POINTER(c_int32),
            ctypes.POINTER(c_uint32),
            ctypes.POINTER(c_uint32),
            ctypes.POINTER(c_int32),
            ctypes.POINTER(c_uint32),
        ]
        lib.formatune_get_viz_header.restype = None

        for fn_name in (
            "formatune_copy_waveform",
            "formatune_copy_spectrum",
            "formatune_copy_channel_waveforms",
            "formatune_copy_channel_notes",
            "formatune_copy_falling_notes",
        ):
            fn = getattr(lib, fn_name)
            fn.argtypes = [c_void_p, c_float_p, c_uint32]
            fn.restype = c_uint32

        lib.formatune_export_start.argtypes = [c_void_p, c_char_p, c_char_p]
        lib.formatune_export_start.restype = c_int32

        lib.formatune_export_poll.argtypes = [
            c_void_p,
            ctypes.POINTER(c_uint32),
            ctypes.POINTER(c_int32),
        ]
        lib.formatune_export_poll.restype = c_void_p

        lib.formatune_export_cancel.argtypes = [c_void_p]
        lib.formatune_export_cancel.restype = None

    def _consume_json_ptr(self, ptr: int | None) -> dict[str, Any]:
        if not ptr:
            return {}
        try:
            raw = ctypes.string_at(ptr).decode("utf-8", errors="replace")
            return json.loads(raw) if raw else {}
        finally:
            self._lib.formatune_free_string(ptr)

    def _sync_vgmstream_extensions(self) -> None:
        if not hasattr(self._lib, "formatune_vgmstream_extensions_json"):
            return
        ptr = self._lib.formatune_vgmstream_extensions_json()
        if not ptr:
            return
        try:
            raw = ctypes.string_at(ptr).decode("utf-8", errors="replace")
            exts = json.loads(raw) if raw else []
            if isinstance(exts, list):
                SUPPORTED_EXTENSIONS.update(
                    str(e).lstrip(".").lower() for e in exts if isinstance(e, str) and e
                )
        except Exception:
            pass
        finally:
            self._lib.formatune_free_string(ptr)

    def close(self) -> None:
        if getattr(self, "_handle", None):
            self._lib.formatune_destroy(self._handle)
            self._handle = None
        if getattr(self, "_dll_dir_handle", None):
            self._dll_dir_handle.close()
            self._dll_dir_handle = None

    @property
    def sample_rate(self) -> int:
        return int(self._lib.formatune_sample_rate(self._handle))

    def load_file(self, path: str | Path, track_index: int = 0) -> dict[str, Any]:
        ptr = self._lib.formatune_load_file_track(
            self._handle, str(path).encode("utf-8"), max(0, int(track_index))
        )
        return self._consume_json_ptr(ptr)

    def inspect_subtracks(self, path: str | Path) -> list[dict[str, Any]]:
        ptr = self._lib.formatune_inspect_subtracks(str(path).encode("utf-8"))
        if not ptr:
            return []
        try:
            raw = ctypes.string_at(ptr).decode("utf-8", errors="replace")
            parsed = json.loads(raw) if raw else []
            return parsed if isinstance(parsed, list) else []
        finally:
            self._lib.formatune_free_string(ptr)

    def inspect_file_meta(self, path: str | Path) -> dict[str, Any]:
        ptr = self._lib.formatune_inspect_file_meta(str(path).encode("utf-8"))
        return self._consume_json_ptr(ptr)

    def load_demo(self) -> dict[str, Any]:
        ptr = self._lib.formatune_load_demo(self._handle)
        return self._consume_json_ptr(ptr)

    def select_track(self, index: int) -> dict[str, Any]:
        ptr = self._lib.formatune_select_track(self._handle, int(index))
        return self._consume_json_ptr(ptr)

    def snapshot(self) -> dict[str, Any]:
        ptr = self._lib.formatune_snapshot_json(self._handle)
        return self._consume_json_ptr(ptr)

    def toggle_play(self) -> bool:
        return bool(self._lib.formatune_toggle_play(self._handle))

    def seek_ms(self, ms: int) -> bool:
        return bool(self._lib.formatune_seek_ms(self._handle, max(0, int(ms))))

    def set_master_volume(self, vol: float) -> None:
        self._lib.formatune_set_master_volume(self._handle, float(vol))

    def take_track_ended(self) -> bool:
        return bool(self._lib.formatune_take_track_ended(self._handle))

    def toggle_voice_mute(self, idx: int) -> None:
        self._lib.formatune_toggle_voice_mute(self._handle, int(idx))

    def toggle_voice_solo(self, idx: int) -> None:
        self._lib.formatune_toggle_voice_solo(self._handle, int(idx))

    def reset_mixer(self) -> None:
        self._lib.formatune_reset_mixer(self._handle)

    def set_tempo(self, tempo: float) -> None:
        self._lib.formatune_set_tempo(self._handle, float(tempo))

    def set_pitch(self, semitones: float) -> None:
        self._lib.formatune_set_pitch(self._handle, float(semitones))

    def set_link_tempo_pitch(self, linked: bool) -> None:
        self._lib.formatune_set_link_tempo_pitch(self._handle, 1 if linked else 0)

    def reset_tempo_pitch(self) -> None:
        self._lib.formatune_reset_tempo_pitch(self._handle)

    def set_loop_mode(self, infinite: bool) -> None:
        self._lib.formatune_set_loop_mode(self._handle, 1 if infinite else 0)

    def set_loop_count(self, count: int) -> None:
        self._lib.formatune_set_loop_count(self._handle, int(count))

    def set_fade_secs(self, secs: int) -> None:
        self._lib.formatune_set_fade_secs(self._handle, int(secs))

    def set_default_length_secs(self, secs: int) -> None:
        self._lib.formatune_set_default_length_secs(self._handle, int(secs))

    def set_stereo_depth(self, depth: float) -> None:
        self._lib.formatune_set_stereo_depth(self._handle, float(depth))

    def set_echo_enabled(self, enabled: bool) -> None:
        self._lib.formatune_set_echo_enabled(self._handle, 1 if enabled else 0)

    def set_eq(self, enabled: bool, gains_db: list[float]) -> bool:
        payload = json.dumps({"enabled": bool(enabled), "gainsDb": [float(g) for g in gains_db]})
        return bool(self._lib.formatune_set_eq_json(self._handle, payload.encode("utf-8")))

    def set_decoder_settings(self, settings: dict[str, Any]) -> bool:
        payload = json.dumps(settings)
        return bool(
            self._lib.formatune_set_decoder_settings_json(self._handle, payload.encode("utf-8"))
        )

    def set_soundfont_file(self, path: str | Path) -> dict[str, Any]:
        ptr = self._lib.formatune_set_soundfont_file(str(path).encode("utf-8"))
        return self._consume_json_ptr(ptr)

    def set_psf_bios_file(self, path: str | Path) -> dict[str, Any]:
        ptr = self._lib.formatune_set_psf_bios_file(str(path).encode("utf-8"))
        return self._consume_json_ptr(ptr)

    def poll_viz(self) -> VizFrame:
        self._lib.formatune_get_viz_header(
            self._handle,
            ctypes.byref(self._c_pos_ms),
            ctypes.byref(self._c_playing),
            ctypes.byref(self._c_fading),
            ctypes.byref(self._c_ch_count),
            ctypes.byref(self._c_note_ch),
            ctypes.byref(self._c_fall_sup),
            ctypes.byref(self._c_fall_cnt),
        )
        n_wave = self._lib.formatune_copy_waveform(self._handle, self._wave_buf, len(self._wave_buf))
        n_spec = self._lib.formatune_copy_spectrum(self._handle, self._spec_buf, len(self._spec_buf))
        n_ch_w = self._lib.formatune_copy_channel_waveforms(
            self._handle, self._ch_wave_buf, len(self._ch_wave_buf)
        )
        n_ch_n = self._lib.formatune_copy_channel_notes(
            self._handle, self._ch_note_buf, len(self._ch_note_buf)
        )
        n_fall = self._lib.formatune_copy_falling_notes(
            self._handle, self._falling_buf, len(self._falling_buf)
        )
        return VizFrame(
            position_ms=int(self._c_pos_ms.value),
            is_playing=bool(self._c_playing.value),
            is_fading=bool(self._c_fading.value),
            waveform=list(self._wave_buf[:n_wave]),
            spectrum=list(self._spec_buf[:n_spec]),
            channel_count=int(self._c_ch_count.value),
            channel_waveforms=list(self._ch_wave_buf[:n_ch_w]),
            note_channel_count=int(self._c_note_ch.value),
            channel_notes=list(self._ch_note_buf[:n_ch_n]),
            falling_supported=bool(self._c_fall_sup.value),
            falling_note_count=int(self._c_fall_cnt.value),
            falling_notes=list(self._falling_buf[:n_fall]),
        )

    def export_start(self, out_path: str | Path, options: dict[str, Any]) -> bool:
        payload = json.dumps(options)
        return bool(
            self._lib.formatune_export_start(
                self._handle, str(out_path).encode("utf-8"), payload.encode("utf-8")
            )
        )

    def export_poll(self) -> tuple[float, bool, dict[str, Any] | None]:
        prog = ctypes.c_uint32(0)
        running = ctypes.c_int32(0)
        ptr = self._lib.formatune_export_poll(
            self._handle, ctypes.byref(prog), ctypes.byref(running)
        )
        res = self._consume_json_ptr(ptr) if ptr else None
        return (prog.value / 1000.0, bool(running.value), res)

    def export_cancel(self) -> None:
        self._lib.formatune_export_cancel(self._handle)
