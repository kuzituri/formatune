use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let vio_root = manifest_dir.join("../vendor/vio2sf/src/vio2sf");
    let desmume = vio_root.join("desmume");

    println!("cargo:rerun-if-changed=twosf_bridge.c");

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");
    let is_android = target.contains("android");

    let c_files = [
        "FIFO.c",
        "GPU.c",
        "MMU.c",
        "NDSSystem.c",
        "arm_instructions.c",
        "armcpu.c",
        "barray.c",
        "bios.c",
        "cp15.c",
        "isqrt.c",
        "matrix.c",
        "mc.c",
        "resampler.c",
        "state.c",
        "thumb_instructions.c",
    ];

    // 1. C sources
    let mut c_build = cc::Build::new();
    c_build
        .include(&vio_root)
        .include(&desmume)
        .warnings(false);

    if is_msvc {
        c_build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        c_build.flag("-Wno-implicit-function-declaration");
        c_build.flag("-Wno-incompatible-pointer-types");
    }

    for f in &c_files {
        c_build.file(desmume.join(f));
    }
    c_build.file(manifest_dir.join("twosf_bridge.c"));
    c_build.compile("vio2sf_c");

    // 2. C++ source (patched SPU.cpp in OUT_DIR for per-channel oscilloscope capture)
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let spu_orig = std::fs::read_to_string(desmume.join("SPU.cpp"))
        .expect("Failed to read vendor vio2sf SPU.cpp");
    let mut spu_patched = spu_orig.replace("\r\n", "\n");

    let spu_header_target = "#include <stdlib.h>\n#include <string.h>\n#include <assert.h>";
    let spu_header_repl = "#include <stdlib.h>\n#include <string.h>\n#include <assert.h>\n#include <stdint.h>\n\nextern \"C\" {\nvoid twosf_scope_set_active(int active);\nvoid twosf_scope_record(int ch, int32_t sample);\nvoid twosf_scope_silence(int ch, int count);\n}";
    assert!(spu_patched.contains(spu_header_target), "SPU.cpp header anchor not found");
    spu_patched = spu_patched.replacen(spu_header_target, spu_header_repl, 1);

    let mix_target = "\
static FORCEINLINE void MixL(SPU_struct* SPU, channel_struct *chan, s32 data)
{
\tdata = spumuldiv7(data, chan->vol) >> chan->datashift;
\tSPU->sndbuf[SPU->bufpos<<1] += data;
}

static FORCEINLINE void MixR(SPU_struct* SPU, channel_struct *chan, s32 data)
{
\tdata = spumuldiv7(data, chan->vol) >> chan->datashift;
\tSPU->sndbuf[(SPU->bufpos<<1)+1] += data;
}

static FORCEINLINE void MixLR(SPU_struct* SPU, channel_struct *chan, s32 data)
{
\tdata = spumuldiv7(data, chan->vol) >> chan->datashift;
\tSPU->sndbuf[SPU->bufpos<<1] += spumuldiv7(data, 127 - chan->pan);
\tSPU->sndbuf[(SPU->bufpos<<1)+1] += spumuldiv7(data, chan->pan);
}";
    let mix_repl = "\
static FORCEINLINE void MixL(SPU_struct* SPU, channel_struct *chan, s32 data)
{
\tdata = spumuldiv7(data, chan->vol) >> chan->datashift;
\ttwosf_scope_record((int)(chan - SPU->channels), data);
\tSPU->sndbuf[SPU->bufpos<<1] += data;
}

static FORCEINLINE void MixR(SPU_struct* SPU, channel_struct *chan, s32 data)
{
\tdata = spumuldiv7(data, chan->vol) >> chan->datashift;
\ttwosf_scope_record((int)(chan - SPU->channels), data);
\tSPU->sndbuf[(SPU->bufpos<<1)+1] += data;
}

static FORCEINLINE void MixLR(SPU_struct* SPU, channel_struct *chan, s32 data)
{
\tdata = spumuldiv7(data, chan->vol) >> chan->datashift;
\ttwosf_scope_record((int)(chan - SPU->channels), data);
\tSPU->sndbuf[SPU->bufpos<<1] += spumuldiv7(data, 127 - chan->pan);
\tSPU->sndbuf[(SPU->bufpos<<1)+1] += spumuldiv7(data, chan->pan);
}";
    assert!(spu_patched.contains(mix_target), "SPU.cpp MixL/R/LR anchor not found");
    spu_patched = spu_patched.replacen(mix_target, mix_repl, 1);

    let mix_audio_loop_target = "\
\tfor(int i=0;i<16;i++)
\t{
\t\tchannel_struct *chan = &SPU->channels[i];
\t
\t\tif (chan->status == CHANSTAT_STOPPED)
\t\t\tcontinue;

\t\tSPU->bufpos = 0;
\t\tSPU->buflength = length;

\t\t// Mix audio
\t\t_SPU_ChanUpdate(state, !isChannelMuted(state, i) && actuallyMix, SPU, chan);
\t}

\t// convert from 32-bit->16-bit
\tif(actuallyMix)
\t\tfor (int i = 0; i < length*2; i++)
\t\t{
\t\t\t// Apply Master Volume
\t\t\tSPU->sndbuf[i] = spumuldiv7(SPU->sndbuf[i], vol);

\t\t\tif (SPU->sndbuf[i] > 0x7FFF)
\t\t\t\tSPU->outbuf[i] = 0x7FFF;
\t\t\telse if (SPU->sndbuf[i] < -0x8000)
\t\t\t\tSPU->outbuf[i] = -0x8000;
\t\t\telse
\t\t\t\tSPU->outbuf[i] = (s16)SPU->sndbuf[i];
\t\t}";
    let mix_audio_loop_repl = "\
\tint scope_active = (SPU == state->SPU_core) && actuallyMix;
\ttwosf_scope_set_active(scope_active);

\tfor(int i=0;i<16;i++)
\t{
\t\tchannel_struct *chan = &SPU->channels[i];
\t
\t\tif (chan->status == CHANSTAT_STOPPED) {
\t\t\tif (scope_active) twosf_scope_silence(i, length);
\t\t\tcontinue;
\t\t}
\t\tif (isChannelMuted(state, i) && scope_active) {
\t\t\ttwosf_scope_silence(i, length);
\t\t}

\t\tSPU->bufpos = 0;
\t\tSPU->buflength = length;

\t\t// Mix audio
\t\t_SPU_ChanUpdate(state, !isChannelMuted(state, i) && actuallyMix, SPU, chan);
\t}
\ttwosf_scope_set_active(0);

\t// convert from 32-bit->16-bit
\tif(actuallyMix)
\t\tfor (int i = 0; i < length*2; i++)
\t\t{
\t\t\t// Apply Master Volume
\t\t\tSPU->sndbuf[i] = spumuldiv7(SPU->sndbuf[i], vol);

\t\t\tif (SPU->sndbuf[i] > 0x7FFF)
\t\t\t\tSPU->outbuf[i] = 0x7FFF;
\t\t\telse if (SPU->sndbuf[i] < -0x8000)
\t\t\t\tSPU->outbuf[i] = -0x8000;
\t\t\telse
\t\t\t\tSPU->outbuf[i] = (s16)SPU->sndbuf[i];
\t\t}";
    assert!(spu_patched.contains(mix_audio_loop_target), "SPU.cpp SPU_MixAudio loop anchor not found");
    spu_patched = spu_patched.replacen(mix_audio_loop_target, mix_audio_loop_repl, 1);

    let patched_spu_path = out_dir.join("SPU_patched.cpp");
    std::fs::write(&patched_spu_path, spu_patched).expect("Failed to write SPU_patched.cpp");

    let mut cpp_build = cc::Build::new();
    cpp_build
        .cpp(true)
        .include(&vio_root)
        .include(&desmume)
        .warnings(false);

    if is_msvc {
        cpp_build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else if is_android {
        cpp_build.cpp_link_stdlib("c++_static");
    }

    cpp_build.file(&patched_spu_path);
    cpp_build.compile("vio2sf_cpp");
}
