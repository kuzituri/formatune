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

    // Generate tolerant copies of FtmDocument.cpp, Instrument2A03.cpp, and SoundGen.cpp (FT 0.4.6 / 0CC / Dn):
    //  - accept file versions newer than 4.30 (FT 0.4.6 = 0x0440, 0CC/Dn = 0x0440+)
    //  - skip unknown blocks (GROOVES, BOOKMARKS, DETUNETABLES, PARAMS_EXTRA, ...) instead of aborting
    //  - read block_ver >= 3 in readNew_frames (FRAMES v4 in 0CC/Dn) & handle speed==0 (Groove #0) & pattern>=MAX_PATTERN
    //  - consume N163 channel count in readNew_params for block_ver >= 5 when N163 bit (0x10) is set & allow <= MAX_CHANNELS
    //  - gracefully skip N163 (type 5) & S5B (type 6) instruments instead of throwing UNIMPLEMENTED_CX
    //  - allow 0CC pattern indices >= 128, items == 0, and > MAX_EFFECT_COLUMNS in readNew_patterns
    //  - allow up to MAX_SEQUENCES * SEQ_COUNT in readNew_sequences_vrc6
    //  - consume 3rd byte (DPCM initial delta counter) in CInstrument2A03::Load for Version >= 6
    //  - ensure non-null CTrackerChannel placeholders in SoundGen::createChannels for MMC5 voice / N163 / S5B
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
            "ftm_Assert(m_iChannelsAvailable < MAX_CHANNELS);",
            "ftm_Assert(m_iChannelsAvailable <= MAX_CHANNELS);",
        )
        .replace(
            "\tif (block_ver >= 6)\n\t{",
            "\tif (block_ver >= 5 && (m_iExpansionChip & 0x10))\n\t{\n\t\tdoc->getBlockInt(); /* N163 channel count */\n\t}\n\n\tif (block_ver >= 6)\n\t{",
        )
        .replace(
            "\t\tif (!fami_isInstrumentImplemented(type))\n\t\t\tthrow FtmDocumentException(FtmDocumentException::UNIMPLEMENTED_CX, \"Instrument not supported\\n\"\n\t\t\t\t\t\t\t\t\t   \"Supported: 2A03/2A07, MMC5, VRC6, VRC7, FDS\");\n\n\t\tCInstrument *inst = CreateInstrument(type);\n\n\t\tftm_Assert(inst->Load(doc));\n\n\t\tunsigned int size = doc->getBlockInt();\n\t\tftm_Assert(size < 256);\n\t\tchar name[257];\n\t\tdoc->getBlock(name, size);\n\t\tname[size] = 0;\n\t\tinst->SetName(name);\n\n\t\tm_pInstruments[index] = inst;",
            "\t\tif (!fami_isInstrumentImplemented(type)) {\n\t\t\tif (type == 5) {\n\t\t\t\tint seqCnt = doc->getBlockInt();\n\t\t\t\tfor (int s = 0; s < seqCnt; s++) {\n\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t}\n\t\t\t\tint waveSize = doc->getBlockInt();\n\t\t\t\tdoc->getBlockInt(); /* wavePos */\n\t\t\t\tint waveCount = doc->getBlockInt();\n\t\t\t\tif (waveSize > 0 && waveCount > 0 && waveSize <= 256 && waveCount <= 64) {\n\t\t\t\t\tfor (int w = 0; w < waveCount * waveSize; w++) {\n\t\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t} else if (type == 6) {\n\t\t\t\tint seqCnt = doc->getBlockInt();\n\t\t\t\tfor (int s = 0; s < seqCnt; s++) {\n\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t}\n\t\t\t} else {\n\t\t\t\tthrow FtmDocumentException(FtmDocumentException::UNIMPLEMENTED_CX, \"Instrument not supported\\n\"\n\t\t\t\t\t\t\t\t\t   \"Supported: 2A03/2A07, MMC5, VRC6, VRC7, FDS\");\n\t\t\t}\n\t\t\tunsigned int size = doc->getBlockInt();\n\t\t\tftm_Assert(size < 256);\n\t\t\tchar name[257];\n\t\t\tdoc->getBlock(name, size);\n\t\t\tcontinue;\n\t\t}\n\n\t\tCInstrument *inst = CreateInstrument(type);\n\n\t\tftm_Assert(inst->Load(doc));\n\n\t\tunsigned int size = doc->getBlockInt();\n\t\tftm_Assert(size < 256);\n\t\tchar name[257];\n\t\tdoc->getBlock(name, size);\n\t\tname[size] = 0;\n\t\tinst->SetName(name);\n\n\t\tm_pInstruments[index] = inst;",
        )
        .replace(
            "\t\t\tftm_Assert(speed > 0);",
            "\t\t\tif (speed == 0) speed = DEFAULT_SPEED;",
        )
        .replace(
            "\t\t\tif (block_ver == 3)\n\t\t\t{",
            "\t\t\tif (block_ver >= 3)\n\t\t\t{",
        )
        .replace(
            "\t\t\t\t\tunsigned int pattern = (unsigned char)doc->getBlockChar();\n\t\t\t\t\tftm_Assert(pattern < MAX_PATTERN);",
            "\t\t\t\t\tunsigned int pattern = (unsigned char)doc->getBlockChar();\n\t\t\t\t\tif (pattern >= MAX_PATTERN) pattern = MAX_PATTERN - 1;",
        )
        .replace(
            "\t\tif (channel > MAX_CHANNELS)\n\t\t\treturn true;\n\n\t\tftm_Assert(track < MAX_TRACKS);\n\t\tftm_Assert(channel < MAX_CHANNELS);\n\t\tftm_Assert(pattern < MAX_PATTERN);\n\t\tftm_Assert((items - 1) < MAX_PATTERN_LENGTH);",
            "\t\tif (channel >= MAX_CHANNELS)\n\t\t\treturn true;\n\n\t\tftm_Assert(track < MAX_TRACKS);\n\t\tftm_Assert(channel < MAX_CHANNELS);\n\t\tif (items == 0)\n\t\t\tcontinue;\n\t\tftm_Assert((items - 1) < MAX_PATTERN_LENGTH);\n\t\tbool skip_pattern = (pattern >= MAX_PATTERN);",
        )
        .replace(
            "\t\t\t\t\tnote.EffNumber[n]\t= EffectNumber;\n\t\t\t\t\tnote.EffParam[n] \t= EffectParam;",
            "\t\t\t\t\tif (n < MAX_EFFECT_COLUMNS) {\n\t\t\t\t\t\tnote.EffNumber[n]\t= EffectNumber;\n\t\t\t\t\t\tnote.EffParam[n] \t= EffectParam;\n\t\t\t\t\t}",
        )
        .replace(
            "\t\t\tSetDataAtPattern(m_iTrack, pattern, channel, row, &note);",
            "\t\t\tif (note.Note > RELEASE) note.Note = NONE;\n\t\t\tif (note.Octave >= OCTAVE_RANGE) note.Octave = OCTAVE_RANGE - 1;\n\t\t\tif (note.Instrument > MAX_INSTRUMENTS) note.Instrument = MAX_INSTRUMENTS;\n\t\t\tif (!skip_pattern) SetDataAtPattern(m_iTrack, pattern, channel, row, &note);",
        )
        .replace(
            "unsigned int FtmDocument::GetEffColumns(unsigned int Channel) const\n{\n\tftkr_Assert(Channel < MAX_CHANNELS);\n\treturn m_pSelectedTune->GetEffectColumnCount(Channel);\n}",
            "unsigned int FtmDocument::GetEffColumns(unsigned int Channel) const\n{\n\tif (Channel >= MAX_CHANNELS)\n\t\treturn 0;\n\tunsigned int c = m_pSelectedTune->GetEffectColumnCount(Channel);\n\treturn c < MAX_EFFECT_COLUMNS ? c : (MAX_EFFECT_COLUMNS - 1);\n}",
        )
        .replace(
            "CInstrument *FtmDocument::GetInstrument(int Index)\n{\n\t// This may return a NULL pointer\n\tftkr_Assert(Index >= 0 && Index < MAX_INSTRUMENTS);\n\treturn m_pInstruments[Index];\n}",
            "CInstrument *FtmDocument::GetInstrument(int Index)\n{\n\t// This may return a NULL pointer\n\tif (Index < 0 || Index >= MAX_INSTRUMENTS)\n\t\treturn NULL;\n\treturn m_pInstruments[Index];\n}",
        )
        .replace(
            "\tftm_Assert(count < MAX_SEQUENCES);",
            "\tftm_Assert(count <= (MAX_SEQUENCES * SEQ_COUNT));",
        )
        .replace(
            "\t\tint Indices[MAX_SEQUENCES];\n\t\tint Types[MAX_SEQUENCES];",
            "\t\tint Indices[MAX_SEQUENCES * SEQ_COUNT];\n\t\tint Types[MAX_SEQUENCES * SEQ_COUNT];",
        )
        .replace(
            "CSequence *FtmDocument::GetSequence(int Chip, int Index, int Type)\n{\n\tftkr_Assert(Index >= 0 && Index < MAX_SEQUENCES && Type >= 0 && Type < SEQ_COUNT);\n\n\tswitch (Chip)\n\t{\n\t\tcase SNDCHIP_NONE:\n\t\t\treturn GetSequence2A03(Index, Type);\n\t\tcase SNDCHIP_VRC6:\n\t\t\treturn GetSequenceVRC6(Index, Type);",
            "CSequence *FtmDocument::GetSequence(int Chip, int Index, int Type)\n{\n\tif (Index < 0 || Index >= MAX_SEQUENCES || Type < 0 || Type >= SEQ_COUNT)\n\t\treturn NULL;\n\n\tswitch (Chip)\n\t{\n\t\tcase SNDCHIP_NONE:\n\t\tcase SNDCHIP_MMC5:\n\t\t\treturn GetSequence2A03(Index, Type);\n\t\tcase SNDCHIP_VRC6:\n\t\t\treturn GetSequenceVRC6(Index, Type);",
        )
        .replace(
            "CSequence * FtmDocument::GetSequence2A03(int Index, int Type)\n{\n\tftkr_Assert(Index >= 0 && Index < MAX_SEQUENCES && Type >= 0 && Type < SEQ_COUNT);",
            "CSequence * FtmDocument::GetSequence2A03(int Index, int Type)\n{\n\tif (Index < 0 || Index >= MAX_SEQUENCES || Type < 0 || Type >= SEQ_COUNT)\n\t\treturn NULL;",
        )
        .replace(
            "CSequence *FtmDocument::GetSequenceVRC6(int Index, int Type)\n{\n\tftkr_Assert(Index >= 0 && Index < MAX_SEQUENCES && Type >= 0 && Type < SEQ_COUNT);",
            "CSequence *FtmDocument::GetSequenceVRC6(int Index, int Type)\n{\n\tif (Index < 0 || Index >= MAX_SEQUENCES || Type < 0 || Type >= SEQ_COUNT)\n\t\treturn NULL;",
        );
    assert!(
        patched_doc.contains("false && ver > FILE_VER")
            && patched_doc.contains("skipped */")
            && patched_doc.contains("m_iChannelsAvailable <= MAX_CHANNELS")
            && patched_doc.contains("N163 channel count")
            && patched_doc.contains("if (type == 5)")
            && patched_doc.contains("if (speed == 0) speed = DEFAULT_SPEED;")
            && patched_doc.contains("if (block_ver >= 3)")
            && patched_doc.contains("if (pattern >= MAX_PATTERN) pattern = MAX_PATTERN - 1;")
            && patched_doc.contains("bool skip_pattern = (pattern >= MAX_PATTERN);")
            && patched_doc.contains("if (n < MAX_EFFECT_COLUMNS)")
            && patched_doc.contains("if (!skip_pattern) SetDataAtPattern")
            && patched_doc.contains("if (note.Note > RELEASE) note.Note = NONE;")
            && patched_doc.contains("return c < MAX_EFFECT_COLUMNS ? c : (MAX_EFFECT_COLUMNS - 1);")
            && patched_doc.contains("if (Index < 0 || Index >= MAX_INSTRUMENTS)")
            && patched_doc.contains("ftm_Assert(count <= (MAX_SEQUENCES * SEQ_COUNT));")
            && patched_doc.contains("int Indices[MAX_SEQUENCES * SEQ_COUNT];")
            && patched_doc.contains("case SNDCHIP_MMC5:")
            && patched_doc.contains("CSequence * FtmDocument::GetSequence2A03(int Index, int Type)\n{\n\tif (Index < 0 || Index >= MAX_SEQUENCES || Type < 0 || Type >= SEQ_COUNT)\n\t\treturn NULL;")
            && patched_doc.contains("CSequence *FtmDocument::GetSequenceVRC6(int Index, int Type)\n{\n\tif (Index < 0 || Index >= MAX_SEQUENCES || Type < 0 || Type >= SEQ_COUNT)\n\t\treturn NULL;"),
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

    let sg_src = std::fs::read_to_string(core_dir.join("SoundGen.cpp"))
        .expect("read SoundGen.cpp")
        .replace("\r\n", "\n");
    let patched_sg = sg_src.replace(
        "\tassignChannel(CHANID_VRC7_CH6, new CVRC7Channel(this));\n\n\t// TODO - dan",
        "\tassignChannel(CHANID_VRC7_CH6, new CVRC7Channel(this));\n\n\tfor (int i = 0; i < CHANNELS; i++) {\n\t\tif (m_pTrackerChannels[i] == NULL)\n\t\t\tm_pTrackerChannels[i] = new CTrackerChannel;\n\t}\n\n\t// TODO - dan",
    );
    assert!(
        patched_sg.contains("m_pTrackerChannels[i] = new CTrackerChannel;"),
        "SoundGen.cpp patch for placeholder CTrackerChannel did not apply"
    );
    let patched_sg_path = out_dir.join("SoundGen_variants.cpp");
    std::fs::write(&patched_sg_path, patched_sg).expect("write patched SoundGen.cpp");

    let tc_src = std::fs::read_to_string(core_dir.join("TrackerController.cpp"))
        .expect("read TrackerController.cpp")
        .replace("\r\n", "\n");
    let patched_tc = tc_src
        .replace(
            "\tint channels = m_document->GetAvailableChannels();",
            "\tint channels = m_document->GetAvailableChannels();\n\tif (channels > MAX_CHANNELS) channels = MAX_CHANNELS;",
        )
        .replace(
            "\t\tif (!muted(i))\n\t\t{\n\t\t\tm_trackerChannels[i]->SetNote(note);\n\t\t}",
            "\t\tif (!muted(i) && m_trackerChannels[i] != NULL)\n\t\t{\n\t\t\tm_trackerChannels[i]->SetNote(note);\n\t\t}",
        )
        .replace(
            "\tm_jumpRow = row;",
            "\tunsigned int patLen = m_document ? m_document->GetPatternLength() : MAX_PATTERN_LENGTH;\n\tm_jumpRow = (patLen > 0 && row < patLen) ? row : 0;",
        )
        .replace(
            "\t\t\tm_tempoDecrement = (m_tempo * 24) / m_speed;  // 24 = 6 * 4",
            "\t\t\tif (m_speed == 0) m_speed = 1;\n\t\t\tm_tempoDecrement = (m_tempo * 24) / m_speed;  // 24 = 6 * 4",
        )
        .replace(
            "\tm_tempo = tempo;\n\tm_speed = speed;\n\n\tm_tempoAccum = 0;\n\tm_tempoDecrement = (tempo * 24) / speed;",
            "\tm_tempo = tempo;\n\tm_speed = (speed == 0) ? 1 : speed;\n\n\tm_tempoAccum = 0;\n\tm_tempoDecrement = (tempo * 24) / m_speed;",
        )
        .replace(
            "void TrackerController::setMuted(int channel_offset, bool mute)\n{\n\tif (mute && !m_muted[channel_offset])\n\t{\n\t\tstChanNote halt;\n\t\thalt.Instrument = MAX_INSTRUMENTS;\n\t\thalt.Note = HALT;\n\t\tm_trackerChannels[channel_offset]->SetNote(halt);\n\t}\n\tm_muted[channel_offset] = mute;\n}",
            "void TrackerController::setMuted(int channel_offset, bool mute)\n{\n\tif (channel_offset < 0 || channel_offset >= MAX_CHANNELS) return;\n\tif (mute && !m_muted[channel_offset] && m_trackerChannels[channel_offset] != NULL)\n\t{\n\t\tstChanNote halt;\n\t\thalt.Instrument = MAX_INSTRUMENTS;\n\t\thalt.Note = HALT;\n\t\tm_trackerChannels[channel_offset]->SetNote(halt);\n\t}\n\tm_muted[channel_offset] = mute;\n}",
        );
    assert!(
        patched_tc.contains("if (channels > MAX_CHANNELS) channels = MAX_CHANNELS;")
            && patched_tc.contains("if (!muted(i) && m_trackerChannels[i] != NULL)")
            && patched_tc.contains("m_jumpRow = (patLen > 0 && row < patLen) ? row : 0;")
            && patched_tc.contains("if (m_speed == 0) m_speed = 1;")
            && patched_tc.contains("m_speed = (speed == 0) ? 1 : speed;")
            && patched_tc.contains("if (channel_offset < 0 || channel_offset >= MAX_CHANNELS) return;"),
        "TrackerController.cpp patches for 0CC safety did not apply"
    );
    let patched_tc_path = out_dir.join("TrackerController_variants.cpp");
    std::fs::write(&patched_tc_path, patched_tc).expect("write patched TrackerController.cpp");

    let ch_src = std::fs::read_to_string(core_dir.join("ChannelHandler.cpp"))
        .expect("read ChannelHandler.cpp")
        .replace("\r\n", "\n");
    let patched_ch = ch_src
        .replace(
            "\tif (m_iSeqEnabled[Index] == 1 && pSequence->GetItemCount() > 0)\n\t{\n\t\tint Value = pSequence->GetItem(m_iSeqPointer[Index]);",
            "\tif (pSequence == NULL || Index < 0 || Index >= SEQ_COUNT)\n\t\treturn;\n\tif (m_iSeqEnabled[Index] == 1 && pSequence->GetItemCount() > 0)\n\t{\n\t\tif (m_iSeqPointer[Index] < 0 || m_iSeqPointer[Index] >= pSequence->GetItemCount())\n\t\t{\n\t\t\tm_iSeqEnabled[Index] = 0;\n\t\t\treturn;\n\t\t}\n\t\tint Value = pSequence->GetItem(m_iSeqPointer[Index]);",
        )
        .replace(
            "\tint releasePoint = pSeq->GetReleasePoint();",
            "\tif (pSeq == NULL || Index < 0 || Index >= SEQ_COUNT)\n\t\treturn;\n\tint releasePoint = pSeq->GetReleasePoint();",
        );
    assert!(
        patched_ch.contains("if (pSequence == NULL || Index < 0 || Index >= SEQ_COUNT)")
            && patched_ch.contains("if (m_iSeqPointer[Index] < 0 || m_iSeqPointer[Index] >= pSequence->GetItemCount())")
            && patched_ch.contains("if (pSeq == NULL || Index < 0 || Index >= SEQ_COUNT)"),
        "ChannelHandler.cpp patches for 0CC NULL safety did not apply"
    );
    let patched_ch_path = out_dir.join("ChannelHandler_variants.cpp");
    std::fs::write(&patched_ch_path, patched_ch).expect("write patched ChannelHandler.cpp");

    for f in &cpp_files {
        if *f == "FtmDocument.cpp" || *f == "Instrument2A03.cpp" || *f == "SoundGen.cpp" || *f == "TrackerController.cpp" || *f == "ChannelHandler.cpp" {
            continue;
        }
        cpp_build.file(core_dir.join(f));
    }
    cpp_build.file(src_root.join("core").join("io.cpp"));
    cpp_build.file(&patched_doc_path);
    cpp_build.file(&patched_inst_path);
    cpp_build.file(&patched_sg_path);
    cpp_build.file(&patched_tc_path);
    cpp_build.file(&patched_ch_path);
    cpp_build.file(manifest_dir.join("ftm_bridge.cpp"));
    cpp_build.compile("ftm_core");
}
