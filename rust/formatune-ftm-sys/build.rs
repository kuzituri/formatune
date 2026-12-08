use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let src_root = manifest_dir.join("../vendor/famitracker-cx/src");
    let core_dir = src_root.join("famitracker-core");
    let apu_dir = core_dir.join("APU");
    let shim_dir = manifest_dir.join("shim_include");
    let prefix_hdr = manifest_dir.join("ftm_prefix.h");

    println!("cargo:rerun-if-changed=ftm_bridge.cpp");
    println!("cargo:rerun-if-changed=ftm_prefix.h");

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");
    let is_android = target.contains("android");

    // 1. C file (emu2413.c)
    let mut c_build = cc::Build::new();
    c_build
        .include(&shim_dir)
        .include(&src_root)
        .include(&core_dir)
        .include(&apu_dir)
        .warnings(false)
        .file(apu_dir.join("emu2413.c"));
    if is_msvc {
        c_build
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .flag(format!("/FI{}", prefix_hdr.display()));
    } else {
        c_build.flag("-include").flag(&prefix_hdr);
    }
    c_build.compile("ftm_emu2413");

    // 2. C++ sources
    let cpp_files = [
        "exceptions.cpp",
        "SoundGen.cpp",
        "App.cpp",
        "ChannelHandler.cpp",
        "Channels2A03.cpp",
        "ChannelsFDS.cpp",
        "ChannelsMMC5.cpp",
        "ChannelsVRC6.cpp",
        "ChannelsVRC7.cpp",
        "ChannelMap.cpp",
        "Document.cpp",
        "FtmDocument.cpp",
        "Instrument.cpp",
        "Instrument2A03.cpp",
        "InstrumentFDS.cpp",
        "InstrumentVRC6.cpp",
        "InstrumentVRC7.cpp",
        "PatternData.cpp",
        "Sequence.cpp",
        "TrackerChannel.cpp",
        "TrackerController.cpp",
        "Settings.cpp",
        "APU/Blip_Buffer/Blip_Buffer.cpp",
        "APU/APU.cpp",
        "APU/Mixer.cpp",
        "APU/DPCM.cpp",
        "APU/Noise.cpp",
        "APU/Square.cpp",
        "APU/Triangle.cpp",
        "APU/FDS.cpp",
        "APU/MMC5.cpp",
        "APU/N106.cpp",
        "APU/VRC6.cpp",
        "APU/VRC7.cpp",
        "APU/FDSSound.cpp",
    ];

    let mut cpp_build = cc::Build::new();
    cpp_build
        .cpp(true)
        .include(&shim_dir)
        .include(&src_root)
        .include(&core_dir)
        .include(&apu_dir)
        .define("FAMICORE_ISLIB", None)
        .define("CORE_ISLIB", None)
        .warnings(false);

    if is_msvc {
        cpp_build
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .flag("/std:c++17")
            .flag("/EHsc")
            .flag(format!("/FI{}", prefix_hdr.display()));
    } else {
        cpp_build
            .flag("-std=c++17")
            .flag("-include")
            .flag("unistd.h")
            .flag("-include")
            .flag(&prefix_hdr);
        if is_android {
            cpp_build.cpp_link_stdlib("c++_static");
        }
    }

    // Generate tolerant copies of FtmDocument.cpp & Instrument2A03.cpp (FT 0.4.6 / 0CC / Dn):
    //  - accept file versions newer than 4.30 (FT 0.4.6 = 0x0440, 0CC/Dn = 0x0440+)
    //  - skip unknown blocks (GROOVES, BOOKMARKS, PARAMS extensions, ...) instead of aborting
    //  - read block_ver >= 3 in readNew_frames (FRAMES v4 in 0CC/Dn)
    //  - consume N163 channel count in readNew_params for block_ver >= 5 when N163 bit (0x10) is set
    //  - consume 3rd byte (DPCM initial delta counter) in CInstrument2A03::Load for Version >= 6
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ftm_doc_src = std::fs::read_to_string(core_dir.join("FtmDocument.cpp"))
        .expect("read FtmDocument.cpp")
        .replace("\r\n", "\n");
    let patched_doc = ftm_doc_src
        .replace(
            "if (ver > FILE_VER)",
            "if (false && ver > FILE_VER)",
        )
        .replace(
            "\t\telse\n\t\t{\n\t\t\treturn false;\n\t\t}\n\t}\n\n#undef CMP",
            "\t\telse\n\t\t{\n\t\t\t/* unknown block from a newer FamiTracker variant: skipped */\n\t\t}\n\t}\n\n#undef CMP",
        )
        .replace(
            "\t\t\tif (block_ver == 3)\n\t\t\t{",
            "\t\t\tif (block_ver >= 3)\n\t\t\t{",
        )
        .replace(
            "\tif (block_ver >= 6)\n\t{",
            "\tif (block_ver >= 5 && (m_iExpansionChip & 0x10))\n\t{\n\t\tdoc->getBlockInt(); /* N163 channel count */\n\t}\n\n\tif (block_ver >= 6)\n\t{",
        );
    assert!(
        patched_doc.contains("false && ver > FILE_VER")
            && patched_doc.contains("skipped */")
            && patched_doc.contains("if (block_ver >= 3)")
            && patched_doc.contains("N163 channel count"),
        "FtmDocument.cpp patches for FT 0.4.6 / 0CC / Dn variants did not apply"
    );
    let patched_doc_path = out_dir.join("FtmDocument_variants.cpp");
    std::fs::write(&patched_doc_path, patched_doc).expect("write patched FtmDocument.cpp");

    let inst_2a03_src = std::fs::read_to_string(core_dir.join("Instrument2A03.cpp"))
        .expect("read Instrument2A03.cpp")
        .replace("\r\n", "\n");
    let patched_inst = inst_2a03_src.replace(
        "\t\t\tSetSamplePitch(i, j, doc->getBlockChar());\n\t\t}",
        "\t\t\tSetSamplePitch(i, j, doc->getBlockChar());\n\t\t\tif (Version >= 6) {\n\t\t\t\tdoc->getBlockChar(); /* DPCM initial delta counter (FT 0.4.6+ / 0CC / Dn) */\n\t\t\t}\n\t\t}",
    );
    assert!(
        patched_inst.contains("DPCM initial delta counter"),
        "Instrument2A03.cpp patch for Version >= 6 did not apply"
    );
    let patched_inst_path = out_dir.join("Instrument2A03_variants.cpp");
    std::fs::write(&patched_inst_path, patched_inst).expect("write patched Instrument2A03.cpp");

    for f in &cpp_files {
        if *f == "FtmDocument.cpp" || *f == "Instrument2A03.cpp" {
            continue;
        }
        cpp_build.file(core_dir.join(f));
    }
    cpp_build.file(src_root.join("core").join("io.cpp"));
    cpp_build.file(&patched_doc_path);
    cpp_build.file(&patched_inst_path);
    cpp_build.file(manifest_dir.join("ftm_bridge.cpp"));
    cpp_build.compile("ftm_core");
}
