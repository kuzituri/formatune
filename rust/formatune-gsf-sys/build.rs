use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let vbam_dir = manifest_dir
        .join("..")
        .join("vendor")
        .join("viogsf")
        .join("vbam");

    println!("cargo:rerun-if-changed={}", vbam_dir.display());
    println!("cargo:rerun-if-changed=gsf_bridge.cpp");

    let cpp_files = [
        "apu/Blip_Buffer.cpp",
        "apu/Effects_Buffer.cpp",
        "apu/Gb_Apu.cpp",
        "apu/Gb_Oscs.cpp",
        "apu/Multi_Buffer.cpp",
        "gba/bios.cpp",
        "gba/GBA.cpp",
        "gba/GBA-arm.cpp",
        "gba/GBA-thumb.cpp",
        "gba/Sound.cpp",
    ];

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");
    let is_android = target.contains("android");

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(&vbam_dir)
        .include(vbam_dir.join("apu"))
        .include(vbam_dir.join("common"))
        .include(vbam_dir.join("gba"))
        .warnings(false);

    if is_msvc {
        build
            .flag("/std:c++14")
            .flag("/EHsc")
            .define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        build.flag("-std=c++14").flag("-fwrapv");
    }

    if is_android {
        build.cpp_link_stdlib("c++_static");
    }
    if target.contains("aarch64") || target.contains("arm") {
        // viogsf's GBAcpu.h emits __attribute__((regparm(2))) unconditionally under __GNUC__,
        // which is x86-only; neutralize regparm on ARM targets without patching the submodule.
        build.flag("-Dregparm(x)=");
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let patched_root = out_dir.join("patched_vbam");
    std::fs::create_dir_all(patched_root.join("apu")).unwrap();
    std::fs::create_dir_all(patched_root.join("gba")).unwrap();

    // 1. Patch apu/Gb_Oscs.cpp to forward Gb_Osc amplitude transitions
    let gb_oscs_orig = std::fs::read_to_string(vbam_dir.join("apu").join("Gb_Oscs.cpp"))
        .expect("Failed to read vendor Gb_Oscs.cpp");
    let mut gb_oscs = gb_oscs_orig.replace("\r\n", "\n");
    let oscs_hdr_t = "#include \"blargg_source.h\"";
    let oscs_hdr_r = "#include \"blargg_source.h\"\n#include <stdint.h>\nextern \"C\" void gsf_scope_gb_record(int32_t time, int new_amp);";
    assert!(gb_oscs.contains(oscs_hdr_t), "Gb_Oscs.cpp header anchor not found");
    gb_oscs = gb_oscs.replacen(oscs_hdr_t, oscs_hdr_r, 1);

    let update_amp_t = "\
inline void Gb_Osc::update_amp( blip_time_t time, int new_amp )
{
\toutput->set_modified();
\tint delta = new_amp - last_amp;
\tif ( delta )
\t{
\t\tlast_amp = new_amp;
\t\tmed_synth->offset( time, delta, output );
\t}
}";
    let update_amp_r = "\
inline void Gb_Osc::update_amp( blip_time_t time, int new_amp )
{
\tgsf_scope_gb_record( (int32_t) time, new_amp );
\toutput->set_modified();
\tint delta = new_amp - last_amp;
\tif ( delta )
\t{
\t\tlast_amp = new_amp;
\t\tmed_synth->offset( time, delta, output );
\t}
}";
    assert!(gb_oscs.contains(update_amp_t), "Gb_Oscs.cpp update_amp anchor not found");
    gb_oscs = gb_oscs.replacen(update_amp_t, update_amp_r, 1);
    let patched_gb_oscs = patched_root.join("apu").join("Gb_Oscs.cpp");
    std::fs::write(&patched_gb_oscs, gb_oscs).unwrap();

    // 2. Patch apu/Gb_Apu.cpp to tag active osc 0..3 and flush frame into scope ring
    let gb_apu_orig = std::fs::read_to_string(vbam_dir.join("apu").join("Gb_Apu.cpp"))
        .expect("Failed to read vendor Gb_Apu.cpp");
    let mut gb_apu = gb_apu_orig.replace("\r\n", "\n");
    let apu_hdr_t = "#include \"blargg_source.h\"";
    let apu_hdr_r = "#include \"blargg_source.h\"\n#include <stdint.h>\nextern \"C\" void gsf_scope_set_gb_osc(int osc);\nextern \"C\" void gsf_scope_finish_gb_frame(int32_t end_time);\nextern \"C\" void gsf_scope_record_psg_state(int en1, int vol1, int freq1, int en2, int vol2, int freq2, int en3, int vol3, int freq3, int nr51);";
    assert!(gb_apu.contains(apu_hdr_t), "Gb_Apu.cpp header anchor not found");
    gb_apu = gb_apu.replacen(apu_hdr_t, apu_hdr_r, 1);

    let run_oscs_t = "\
\t\tsquare1.run( last_time, time );
\t\tsquare2.run( last_time, time );
\t\twave   .run( last_time, time );
\t\tnoise  .run( last_time, time );";
    let run_oscs_r = "\
\t\tgsf_scope_set_gb_osc(0); square1.run( last_time, time );
\t\tgsf_scope_set_gb_osc(1); square2.run( last_time, time );
\t\tgsf_scope_set_gb_osc(2); wave   .run( last_time, time );
\t\tgsf_scope_set_gb_osc(3); noise  .run( last_time, time );";
    assert!(gb_apu.contains(run_oscs_t), "Gb_Apu.cpp run_oscs anchor not found");
    gb_apu = gb_apu.replacen(run_oscs_t, run_oscs_r, 1);

    let end_frame_t = "\
void Gb_Apu::end_frame( blip_time_t end_time )
{
\tif ( end_time > last_time )
\t\trun_until( end_time );";
    let end_frame_r = "\
void Gb_Apu::end_frame( blip_time_t end_time )
{
\tif ( end_time > last_time )
\t\trun_until( end_time );
\tint psg_v3 = 0; if ( regs [10] & 0x80 ) { int vc = (regs [12] >> 5) & 3; if ( regs [12] & 0x80 ) psg_v3 = 12; else if ( vc == 1 ) psg_v3 = 15; else if ( vc == 2 ) psg_v3 = 8; else if ( vc == 3 ) psg_v3 = 4; }\n\tgsf_scope_record_psg_state( square1.enabled ? 1 : 0, square1.volume, ((regs [4] & 7) << 8) | regs [3], square2.enabled ? 1 : 0, square2.volume, ((regs [9] & 7) << 8) | regs [8], wave.enabled ? 1 : 0, psg_v3, ((regs [14] & 7) << 8) | regs [13], regs [0x15] );\n\tgsf_scope_finish_gb_frame( (int32_t) end_time );";
    assert!(gb_apu.contains(end_frame_t), "Gb_Apu.cpp end_frame anchor not found");
    gb_apu = gb_apu.replacen(end_frame_t, end_frame_r, 1);
    let patched_gb_apu = patched_root.join("apu").join("Gb_Apu.cpp");
    std::fs::write(&patched_gb_apu, gb_apu).unwrap();

    // 3. Patch gba/Sound.cpp to record DirectSound FIFO A (ch 4) and B (ch 5) updates
    let sound_orig = std::fs::read_to_string(vbam_dir.join("gba").join("Sound.cpp"))
        .expect("Failed to read vendor Sound.cpp");
    let mut sound_cpp = sound_orig.replace("\r\n", "\n");
    let sound_hdr_t = "#include \"../apu/Multi_Buffer.h\"";
    let sound_hdr_r = "#include \"../apu/Multi_Buffer.h\"\n#include <stdint.h>\nextern \"C\" void gsf_scope_pcm_record(int ch, int32_t time, int amp);";
    assert!(sound_cpp.contains(sound_hdr_t), "Sound.cpp header anchor not found");
    sound_cpp = sound_cpp.replacen(sound_hdr_t, sound_hdr_r, 1);

    let pcm_update_t = "\
\t\tdac = (s8) dac >> shift;
\t\tint delta = dac - last_amp;";
    let pcm_update_r = "\
\t\tdac = (s8) dac >> shift;
\t\tgsf_scope_pcm_record( (this == &gba->pcm[1].pcm) ? 5 : 4, (int32_t) time, dac );
\t\tint delta = dac - last_amp;";
    assert!(sound_cpp.contains(pcm_update_t), "Sound.cpp Gba_Pcm::update anchor not found");
    sound_cpp = sound_cpp.replacen(pcm_update_t, pcm_update_r, 1);
    let patched_sound = patched_root.join("gba").join("Sound.cpp");
    std::fs::write(&patched_sound, sound_cpp).unwrap();

    for f in &cpp_files {
        match *f {
            "apu/Gb_Apu.cpp" => build.file(&patched_gb_apu),
            "apu/Gb_Oscs.cpp" => build.file(&patched_gb_oscs),
            "gba/Sound.cpp" => build.file(&patched_sound),
            _ => build.file(vbam_dir.join(f)),
        };
    }
    build.file(manifest_dir.join("gsf_bridge.cpp"));

    build.compile("viogsf");
}
