use std::env;
use std::path::{Path, PathBuf};

fn copy_dir_recursive(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).expect("create target dir");
    for entry in std::fs::read_dir(src).expect("read src dir") {
        let entry = entry.expect("dir entry");
        let ty = entry.file_type().expect("file type");
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&src_path, &dst_path);
        } else if ty.is_file() {
            std::fs::copy(&src_path, &dst_path).expect("copy file");
        }
    }
}

fn patch_file(path: &Path, patch_fn: impl FnOnce(String) -> String) {
    let orig = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("read {}: {}", path.display(), e))
        .replace("\r\n", "\n");
    let updated = patch_fn(orig);
    std::fs::write(path, updated)
        .unwrap_or_else(|e| panic!("write {}: {}", path.display(), e));
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let orig_src_dir = manifest_dir.join("../vendor/famitracker-cx/src");
    let shim_dir = manifest_dir.join("shim_include");
    let prefix_hdr = manifest_dir.join("ftm_prefix.h");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let src_root = out_dir.join("patched_src");
    if src_root.exists() {
        let _ = std::fs::remove_dir_all(&src_root);
    }
    copy_dir_recursive(&orig_src_dir.join("core"), &src_root.join("core"));
    copy_dir_recursive(&orig_src_dir.join("famitracker-core"), &src_root.join("famitracker-core"));
    for entry in std::fs::read_dir(&orig_src_dir).expect("read orig_src_dir") {
        let entry = entry.expect("entry");
        let p = entry.path();
        if p.is_file() {
            std::fs::copy(&p, src_root.join(entry.file_name())).expect("copy top-level src file");
        }
    }
    let core_dir = src_root.join("famitracker-core");
    let apu_dir = core_dir.join("APU");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=ftm_bridge.cpp");
    println!("cargo:rerun-if-changed=ftm_prefix.h");

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");
    let is_android = target.contains("android");

    // 1. Patch FamiTrackerTypes.h in-place inside OUT_DIR/patched_core
    patch_file(&core_dir.join("FamiTrackerTypes.h"), |s| {
        let out = s
            .replace("const int MAX_PATTERN = 128;", "const int MAX_PATTERN = 256;")
            .replace("const int MAX_FRAMES = 128;", "const int MAX_FRAMES = 256;");
        assert!(
            out.contains("const int MAX_PATTERN = 256;")
                && out.contains("const int MAX_FRAMES = 256;"),
            "FamiTrackerTypes.h patches did not apply"
        );
        out
    });

    // 2. Patch FtmDocument.cpp
    patch_file(&core_dir.join("FtmDocument.cpp"), |s| {
        let out = s
            .replace("if (ver > FILE_VER)", "if (false && ver > FILE_VER)")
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
                "\t\tint index = doc->getBlockInt();\n\t\tftm_Assert(index <= MAX_INSTRUMENTS);",
                "\t\tint index = doc->getBlockInt();\n\t\tif (index < 0 || index >= MAX_INSTRUMENTS)\n\t\t\tthrow FtmDocumentException(FtmDocumentException::UNIMPLEMENTED_CX, \"Invalid instrument index\");",
            )
            .replace(
                "\t\tif (!fami_isInstrumentImplemented(type))\n\t\t\tthrow FtmDocumentException(FtmDocumentException::UNIMPLEMENTED_CX, \"Instrument not supported\\n\"\n\t\t\t\t\t\t\t\t\t   \"Supported: 2A03/2A07, MMC5, VRC6, VRC7, FDS\");\n\n\t\tCInstrument *inst = CreateInstrument(type);\n\n\t\tftm_Assert(inst->Load(doc));\n\n\t\tunsigned int size = doc->getBlockInt();\n\t\tftm_Assert(size < 256);\n\t\tchar name[257];\n\t\tdoc->getBlock(name, size);\n\t\tname[size] = 0;\n\t\tinst->SetName(name);\n\n\t\tm_pInstruments[index] = inst;",
                "\t\tif (!fami_isInstrumentImplemented(type)) {\n\t\t\tif (type == 5) {\n\t\t\t\tint seqCnt = doc->getBlockInt();\n\t\t\t\tfor (int s = 0; s < seqCnt; s++) {\n\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t}\n\t\t\t\tint waveSize = doc->getBlockInt();\n\t\t\t\tdoc->getBlockInt(); /* wavePos */\n\t\t\t\tint waveCount = doc->getBlockInt();\n\t\t\t\tif (waveSize > 0 && waveCount > 0 && waveSize <= 256 && waveCount <= 64) {\n\t\t\t\t\tfor (int w = 0; w < waveCount * waveSize; w++) {\n\t\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t} else if (type == 6) {\n\t\t\t\tint seqCnt = doc->getBlockInt();\n\t\t\t\tfor (int s = 0; s < seqCnt; s++) {\n\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t\tdoc->getBlockChar();\n\t\t\t\t}\n\t\t\t} else {\n\t\t\t\tthrow FtmDocumentException(FtmDocumentException::UNIMPLEMENTED_CX, \"Instrument not supported\\n\"\n\t\t\t\t\t\t\t\t\t   \"Supported: 2A03/2A07, MMC5, VRC6, VRC7, FDS\");\n\t\t\t}\n\t\t\tunsigned int size = doc->getBlockInt();\n\t\t\tftm_Assert(size < 256);\n\t\t\tchar name[257];\n\t\t\tdoc->getBlock(name, size);\n\t\t\tcontinue;\n\t\t}\n\n\t\tCInstrument *inst = CreateInstrument(type);\n\n\t\tftm_Assert(inst->Load(doc));\n\n\t\tunsigned int size = doc->getBlockInt();\n\t\tftm_Assert(size < 256);\n\t\tchar name[257];\n\t\tdoc->getBlock(name, size);\n\t\tname[size] = 0;\n\t\tinst->SetName(name);\n\n\t\tm_pInstruments[index] = inst;",
            )
            .replace(
                "ftm_Assert(count < (MAX_SEQUENCES * SEQ_COUNT));",
                "ftm_Assert(count <= (MAX_SEQUENCES * SEQ_COUNT));",
            )
            .replace(
                "\t\tint Indices[MAX_SEQUENCES];\n\t\tint Types[MAX_SEQUENCES];",
                "\t\tint Indices[MAX_SEQUENCES * SEQ_COUNT];\n\t\tint Types[MAX_SEQUENCES * SEQ_COUNT];",
            )
            .replace("if (x <= MAX_SEQUENCE_ITEMS)", "if (x < MAX_SEQUENCE_ITEMS)")
            .replace("if (j <= MAX_SEQUENCE_ITEMS)", "if (j < MAX_SEQUENCE_ITEMS)")
            .replace(
                "pSeq->SetItemCount(seqCount);",
                "pSeq->SetItemCount(seqCount < MAX_SEQUENCE_ITEMS ? seqCount : MAX_SEQUENCE_ITEMS);",
            )
            .replace(
                "\t\t\tftm_Assert(speed > 0);",
                "\t\t\t/* allow speed == 0 for 0CC Groove #0 */",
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
                "\t\t\tunsigned row;\n\t\t\tif (m_iFileVersion == 0x0200)\n\t\t\t\trow = doc->getBlockChar();\n\t\t\telse\n\t\t\t\trow = doc->getBlockInt();",
                "\t\t\tunsigned row;\n\t\t\tif (m_iFileVersion == 0x0200 || block_ver >= 6)\n\t\t\t\trow = (unsigned char)doc->getBlockChar();\n\t\t\telse\n\t\t\t\trow = doc->getBlockInt();",
            )
            .replace(
                "\t\t\t\t\tunsigned char EffectNumber, EffectParam;\n\t\t\t\t\tEffectNumber = doc->getBlockChar();\n\t\t\t\t\tEffectParam = doc->getBlockChar();\n\n\t\t\t\t\tif (block_ver < 3)",
                "\t\t\t\t\tunsigned char EffectNumber, EffectParam;\n\t\t\t\t\tEffectNumber = doc->getBlockChar();\n\t\t\t\t\tif (block_ver >= 6 && EffectNumber == 0)\n\t\t\t\t\t\tEffectParam = 0;\n\t\t\t\t\telse\n\t\t\t\t\t\tEffectParam = doc->getBlockChar();\n\n\t\t\t\t\tif (block_ver < 3)",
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
                "\tftm_Assert(count < MAX_SEQUENCES);",
                "\tftm_Assert(count <= (MAX_SEQUENCES * SEQ_COUNT));",
            )
            .replace(
                "unsigned int FtmDocument::GetEffColumns(unsigned int Channel) const\n{\n\tftkr_Assert(Channel < MAX_CHANNELS);\n\treturn m_pSelectedTune->GetEffectColumnCount(Channel);\n}",
                "unsigned int FtmDocument::GetEffColumns(unsigned int Channel) const\n{\n\tif (Channel >= MAX_CHANNELS || m_pSelectedTune == NULL)\n\t\treturn 0;\n\tunsigned int c = m_pSelectedTune->GetEffectColumnCount(Channel);\n\treturn c < MAX_EFFECT_COLUMNS ? c : (MAX_EFFECT_COLUMNS - 1);\n}",
            )
            .replace(
                "CInstrument *FtmDocument::GetInstrument(int Index)\n{\n\t// This may return a NULL pointer\n\tftkr_Assert(Index >= 0 && Index < MAX_INSTRUMENTS);\n\treturn m_pInstruments[Index];\n}",
                "CInstrument *FtmDocument::GetInstrument(int Index)\n{\n\t// This may return a NULL pointer\n\tif (Index < 0 || Index >= MAX_INSTRUMENTS)\n\t\treturn NULL;\n\treturn m_pInstruments[Index];\n}",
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
            )
            .replace(
                "CDSample * FtmDocument::GetDSample(unsigned int Index)\n{\n\tftkr_Assert(Index < MAX_DSAMPLES);\n\treturn &m_DSamples[Index];\n}",
                "CDSample * FtmDocument::GetDSample(unsigned int Index)\n{\n\tif (Index >= MAX_DSAMPLES)\n\t\treturn NULL;\n\treturn &m_DSamples[Index];\n}",
            );
        assert!(
            out.contains("false && ver > FILE_VER")
                && out.contains("Invalid instrument index")
                && out.contains("if (type == 5)")
                && out.contains("allow speed == 0 for 0CC Groove #0")
                && out.contains("block_ver >= 6 && EffectNumber == 0")
                && out.contains("if (x < MAX_SEQUENCE_ITEMS)")
                && out.contains("if (j < MAX_SEQUENCE_ITEMS)")
                && out.contains("case SNDCHIP_MMC5:")
                && out.contains("if (Index >= MAX_DSAMPLES)\n\t\treturn NULL;"),
            "FtmDocument.cpp patches did not apply"
        );
        out
    });

    // 3. Patch Instrument2A03.cpp
    patch_file(&core_dir.join("Instrument2A03.cpp"), |s| {
        let out = s.replace(
            "\t\t\tSetSamplePitch(i, j, doc->getBlockChar());\n\t\t}",
            "\t\t\tSetSamplePitch(i, j, doc->getBlockChar());\n\t\t\tif (Version >= 6) {\n\t\t\t\tdoc->getBlockChar(); /* DPCM initial delta counter (FT 0.4.6+ / 0CC / Dn) */\n\t\t\t}\n\t\t}",
        );
        assert!(out.contains("DPCM initial delta counter"), "Instrument2A03.cpp patch did not apply");
        out
    });

    // 4. Patch Sequence.cpp
    patch_file(&core_dir.join("Sequence.cpp"), |s| {
        let out = s
            .replace(
                "void CSequence::SetItem(int Index, signed char Value)\n{\n\tftkr_Assert(Index <= MAX_SEQUENCE_ITEMS);",
                "void CSequence::SetItem(int Index, signed char Value)\n{\n\tif (Index < 0 || Index >= MAX_SEQUENCE_ITEMS)\n\t\treturn;",
            )
            .replace(
                "void CSequence::SetItemCount(unsigned int Count)\n{\n\tftkr_Assert(Count <= MAX_SEQUENCE_ITEMS);\n\tm_iItemCount = Count;",
                "void CSequence::SetItemCount(unsigned int Count)\n{\n\tif (Count > MAX_SEQUENCE_ITEMS)\n\t\tCount = MAX_SEQUENCE_ITEMS;\n\tm_iItemCount = Count;",
            )
            .replace(
                "signed char CSequence::GetItem(int Index) const\n{\n\tftkr_Assert(Index <= MAX_SEQUENCE_ITEMS);",
                "signed char CSequence::GetItem(int Index) const\n{\n\tif (Index < 0 || Index >= MAX_SEQUENCE_ITEMS)\n\t\treturn 0;",
            );
        assert!(
            out.contains("if (Index < 0 || Index >= MAX_SEQUENCE_ITEMS)\n\t\treturn 0;"),
            "Sequence.cpp patches did not apply"
        );
        out
    });

    // 5. Patch PatternData.cpp
    patch_file(&core_dir.join("PatternData.cpp"), |s| {
        let out = s
            .replace(
                "stChanNote *CPatternData::GetPatternData(int Channel, int Pattern, int Row)\n{\n\tif (!m_pPatternData[Channel][Pattern])\t\t// Allocate pattern if accessed for the first time\n\t\tAllocatePattern(Channel, Pattern);\n\n\treturn m_pPatternData[Channel][Pattern] + Row;\n}",
                "stChanNote *CPatternData::GetPatternData(int Channel, int Pattern, int Row)\n{\n\tstatic stChanNote s_empty = {0, 0, 0x10, MAX_INSTRUMENTS, {0}, {0}};\n\tif (Channel < 0 || Channel >= MAX_CHANNELS || Pattern < 0 || Pattern >= MAX_PATTERN || Row < 0 || Row >= MAX_PATTERN_LENGTH)\n\t\treturn &s_empty;\n\tif (!m_pPatternData[Channel][Pattern])\t\t// Allocate pattern if accessed for the first time\n\t\tAllocatePattern(Channel, Pattern);\n\n\treturn m_pPatternData[Channel][Pattern] + Row;\n}",
            )
            .replace(
                "void CPatternData::SetPatternData(int Channel, int Pattern, int Row, const stChanNote *note)\n{\n\tif (!m_pPatternData[Channel][Pattern])\t\t// Allocate pattern if accessed for the first time\n\t\tAllocatePattern(Channel, Pattern);",
                "void CPatternData::SetPatternData(int Channel, int Pattern, int Row, const stChanNote *note)\n{\n\tif (!note || Channel < 0 || Channel >= MAX_CHANNELS || Pattern < 0 || Pattern >= MAX_PATTERN || Row < 0 || Row >= MAX_PATTERN_LENGTH)\n\t\treturn;\n\tif (!m_pPatternData[Channel][Pattern])\t\t// Allocate pattern if accessed for the first time\n\t\tAllocatePattern(Channel, Pattern);",
            )
            .replace(
                "unsigned int CPatternData::getPatternPlayLength(int channel, int pattern)\n{\n\tif (m_pPatternData[channel][pattern] == NULL)",
                "unsigned int CPatternData::getPatternPlayLength(int channel, int pattern)\n{\n\tif (channel < 0 || channel >= MAX_CHANNELS || pattern < 0 || pattern >= MAX_PATTERN)\n\t\treturn MAX_PATTERN_LENGTH;\n\tif (m_pPatternData[channel][pattern] == NULL)",
            )
            .replace(
                "unsigned short CPatternData::GetFramePattern(int Frame, int Channel) const\n{ \n\treturn m_iFrameList[Frame][Channel]; \n}",
                "unsigned short CPatternData::GetFramePattern(int Frame, int Channel) const\n{\n\tif (Frame < 0 || Frame >= MAX_FRAMES || Channel < 0 || Channel >= MAX_CHANNELS)\n\t\treturn 0;\n\treturn m_iFrameList[Frame][Channel];\n}",
            )
            .replace(
                "void CPatternData::SetFramePattern(int Frame, int Channel, int Pattern)\n{\n\tm_iFrameList[Frame][Channel] = Pattern;\n}",
                "void CPatternData::SetFramePattern(int Frame, int Channel, int Pattern)\n{\n\tif (Frame < 0 || Frame >= MAX_FRAMES || Channel < 0 || Channel >= MAX_CHANNELS)\n\t\treturn;\n\tm_iFrameList[Frame][Channel] = Pattern;\n}",
            );
        assert!(
            out.contains("static stChanNote s_empty")
                && out.contains("Frame < 0 || Frame >= MAX_FRAMES"),
            "PatternData.cpp patches did not apply"
        );
        out
    });

    // 6. Patch SoundGen.cpp
    patch_file(&core_dir.join("SoundGen.cpp"), |s| {
        let out = s
            .replace(
                "void SoundGen::requestFrame()\n{\n\trunFrame();",
                "void SoundGen::requestFrame()\n{\n\trunFrame();\n\n\tif (ftm_take_natural_wrap(m_pDocument)) {\n\t\tsetupChannels();\n\t}",
            )
            .replace(
                "\t// Create all kinds of channels\n\tcreateChannels();",
                "\tm_iChannels = 0;\n\tm_channels = 0;\n\tmemset(m_pActiveTrackerChannels, 0, sizeof(m_pActiveTrackerChannels));\n\t// Create all kinds of channels\n\tcreateChannels();",
            )
            .replace(
                "\tconst std::vector<int> & chans = doc->getChannelsFromChip();\n\tm_iChannels = chans.size();\n\tfor (int i = 0; i < m_iChannels; i++)\n\t{\n\t\tm_pActiveTrackerChannels[i] = m_pTrackerChannels[chans[i]];\n\t}",
                "\tmemset(m_pActiveTrackerChannels, 0, sizeof(m_pActiveTrackerChannels));\n\tconst std::vector<int> & chans = doc->getChannelsFromChip();\n\tm_iChannels = chans.size() < (size_t)CHANNELS ? chans.size() : (size_t)CHANNELS;\n\tfor (unsigned int i = 0; i < m_iChannels; i++)\n\t{\n\t\tint cid = chans[i];\n\t\tm_pActiveTrackerChannels[i] = (cid >= 0 && cid < CHANNELS) ? m_pTrackerChannels[cid] : NULL;\n\t}",
            )
            .replace(
                "\t// Choose a default rate if not predefined\n\tif (rate == 0)\n\t\trate = DefaultRate;",
                "\t// Choose a default rate if not predefined\n\tif (rate <= 0)\n\t\trate = DefaultRate;\n\tif (rate <= 0)\n\t\trate = 60;",
            )
            .replace(
                "\tassignChannel(CHANID_VRC7_CH6, new CVRC7Channel(this));\n\n\t// TODO - dan",
                "\tassignChannel(CHANID_VRC7_CH6, new CVRC7Channel(this));\n\n\tfor (int i = 0; i < CHANNELS; i++) {\n\t\tif (m_pTrackerChannels[i] == NULL)\n\t\t\tm_pTrackerChannels[i] = new CTrackerChannel;\n\t}\n\n\t// TODO - dan",
            )
            .replace(
                "\t\tif (m_pTrackerChannels[i]->NewNoteData())\n\t\t{\n\t\t\tstChanNote note = m_pTrackerChannels[i]->GetNote();\n\n\t\t\tplayNote(i, &note, m_pDocument->GetEffColumns(i) + 1);\n\t\t}",
                "\t\tif (m_pTrackerChannels[i] && m_pTrackerChannels[i]->NewNoteData())\n\t\t{\n\t\t\tint docCh = i;\n\t\t\tconst std::vector<int> &chans = m_pDocument->getChannelsFromChip();\n\t\t\tfor (size_t k = 0; k < chans.size(); ++k) {\n\t\t\t\tif (chans[k] == i) { docCh = (int)k; break; }\n\t\t\t}\n\t\t\tstChanNote note = m_pTrackerChannels[i]->GetNote();\n\n\t\t\tplayNote(i, &note, m_pDocument->GetEffColumns(docCh) + 1);\n\t\t}",
            )
            .replace(
                "\t\t\tidx[c++] = off;\n\t\t\trowframe_t rf;\n\t\t\trf.row = trackerController()->row();\n\t\t\trf.frame = trackerController()->frame();\n\t\t\trf.rowframe_changed = false;\t// to be set when read from ringbuffer later\n\t\t\trf.tracker_running = m_trackerActive;\n\t\t\trf.halt_signal = haltsignal;\n\n\t\t\tcore::u8 vols[MAX_CHANNELS];\n\n\t\t\tfor (unsigned int i = 0; i < m_channels; i++)\n\t\t\t{\n\t\t\t\tint v = m_pActiveTrackerChannels[i]->GetVolumeMeter();\n\t\t\t\tvols[i] = v;\n\t\t\t}",
                "\t\t\tif (c < 64) idx[c++] = off;\n\t\t\trowframe_t rf;\n\t\t\trf.row = trackerController()->row();\n\t\t\trf.frame = trackerController()->frame();\n\t\t\trf.rowframe_changed = false;\t// to be set when read from ringbuffer later\n\t\t\trf.tracker_running = m_trackerActive;\n\t\t\trf.halt_signal = haltsignal;\n\n\t\t\tcore::u8 vols[MAX_CHANNELS];\n\t\t\tmemset(vols, 0, sizeof(vols));\n\t\t\tunsigned int safe_ch = m_channels < (unsigned int)MAX_CHANNELS ? m_channels : (unsigned int)MAX_CHANNELS;\n\t\t\tif (safe_ch > (unsigned int)CHANNELS) safe_ch = (unsigned int)CHANNELS;\n\n\t\t\tfor (unsigned int i = 0; i < safe_ch; i++)\n\t\t\t{\n\t\t\t\tint v = m_pActiveTrackerChannels[i] ? m_pActiveTrackerChannels[i]->GetVolumeMeter() : 0;\n\t\t\t\tvols[i] = v;\n\t\t\t}",
            )
            .replace(
                "const core::u8 * SoundGen::writeVolume(const core::u8 *arr)\n{\n\tunsigned int sz = sizeof(core::u8)*m_channels;",
                "const core::u8 * SoundGen::writeVolume(const core::u8 *arr)\n{\n\tif (!m_volumes_ring || m_volumes_size == 0 || m_channels == 0) return NULL;\n\tunsigned int sz = sizeof(core::u8)*m_channels;",
            )
            .replace(
                "\tm_channels = m_pDocument->GetAvailableChannels();\n\n\tm_volumes_size = rowframes_size;",
                "\tm_channels = m_pDocument->GetAvailableChannels();\n\tif (m_channels > (unsigned int)MAX_CHANNELS) m_channels = (unsigned int)MAX_CHANNELS;\n\tif (m_channels == 0) m_channels = 1;\n\n\tm_volumes_size = rowframes_size;",
            );
        assert!(
            out.contains("memset(m_pActiveTrackerChannels, 0, sizeof(m_pActiveTrackerChannels));")
                && out.contains("if (ftm_take_natural_wrap(m_pDocument))")
                && out.contains("m_pTrackerChannels[i] = new CTrackerChannel;")
                && out.contains("if (c < 64) idx[c++] = off;")
                && out.contains("int docCh = i;"),
            "SoundGen.cpp patches did not apply"
        );
        out
    });

    // 6b. Patch APU/APU.cpp to remove global `static std::vector<CExternal*> ExChips` (use-after-free across CAPU instances)
    // and `static uint32 Time, i;`
    patch_file(&apu_dir.join("APU.cpp"), |s| {
        let out = s
            .replace(
                "static std::vector<CExternal*> ExChips;\n",
                "",
            )
            .replace(
                "\tstatic uint32 Time, i;\n",
                "\tuint32 Time, i;\n",
            )
            .replace(
                "\t\tfor (std::vector<CExternal*>::iterator iter = ExChips.begin(); iter != ExChips.end(); ++iter)\n\t\t{\n\t\t\t(*iter)->Process(Time);\n\t\t}",
                "\t\tif (m_iExternalSoundChip & SNDCHIP_VRC6) m_pVRC6->Process(Time);\n\t\tif (m_iExternalSoundChip & SNDCHIP_VRC7) m_pVRC7->Process(Time);\n\t\tif (m_iExternalSoundChip & SNDCHIP_FDS) m_pFDS->Process(Time);\n\t\tif (m_iExternalSoundChip & SNDCHIP_MMC5) m_pMMC5->Process(Time);\n\t\tif (m_iExternalSoundChip & SNDCHIP_N106) m_pN106->Process(Time);",
            )
            .replace(
                "\tfor (std::vector<CExternal*>::iterator iter = ExChips.begin(); iter != ExChips.end(); ++iter)\n\t{\n\t\t(*iter)->EndFrame();\n\t}",
                "\tif (m_iExternalSoundChip & SNDCHIP_VRC6) m_pVRC6->EndFrame();\n\tif (m_iExternalSoundChip & SNDCHIP_VRC7) m_pVRC7->EndFrame();\n\tif (m_iExternalSoundChip & SNDCHIP_FDS) m_pFDS->EndFrame();\n\tif (m_iExternalSoundChip & SNDCHIP_MMC5) m_pMMC5->EndFrame();\n\tif (m_iExternalSoundChip & SNDCHIP_N106) m_pN106->EndFrame();",
            )
            .replace(
                "\tfor (std::vector<CExternal*>::iterator iter = ExChips.begin(); iter != ExChips.end(); ++iter)\n\t{\n\t\t(*iter)->Reset();\n\t}",
                "\tif (m_iExternalSoundChip & SNDCHIP_VRC6) m_pVRC6->Reset();\n\tif (m_iExternalSoundChip & SNDCHIP_VRC7) m_pVRC7->Reset();\n\tif (m_iExternalSoundChip & SNDCHIP_FDS) m_pFDS->Reset();\n\tif (m_iExternalSoundChip & SNDCHIP_MMC5) m_pMMC5->Reset();\n\tif (m_iExternalSoundChip & SNDCHIP_N106) m_pN106->Reset();",
            )
            .replace(
                "\tExChips.clear();\n\n\tif (Chip & SNDCHIP_VRC6)\n\t\tExChips.push_back(m_pVRC6);\n\tif (Chip & SNDCHIP_VRC7)\n\t\tExChips.push_back(m_pVRC7);\n\tif (Chip & SNDCHIP_FDS)\n\t\tExChips.push_back(m_pFDS);\n\tif (Chip & SNDCHIP_MMC5)\n\t\tExChips.push_back(m_pMMC5);\n\tif (Chip & SNDCHIP_N106)\n\t\tExChips.push_back(m_pN106);\n//\tif (Chip & SNDCHIP_S5B)\n//\t\tExChips.push_back(m_pS5B);",
                "\t/* Per-instance m_iExternalSoundChip avoids cross-instance UAF */",
            )
            .replace(
                "\tfor (std::vector<CExternal*>::iterator iter = ExChips.begin(); iter != ExChips.end(); ++iter)\n\t{\n\t\t(*iter)->Write(Address, Value);\n\t}",
                "\tif (m_iExternalSoundChip & SNDCHIP_VRC6) m_pVRC6->Write(Address, Value);\n\tif (m_iExternalSoundChip & SNDCHIP_VRC7) m_pVRC7->Write(Address, Value);\n\tif (m_iExternalSoundChip & SNDCHIP_FDS) m_pFDS->Write(Address, Value);\n\tif (m_iExternalSoundChip & SNDCHIP_MMC5) m_pMMC5->Write(Address, Value);\n\tif (m_iExternalSoundChip & SNDCHIP_N106) m_pN106->Write(Address, Value);",
            )
            .replace(
                "\tfor (std::vector<CExternal*>::iterator iter = ExChips.begin(); iter != ExChips.end(); ++iter)\n\t{\n\t\tif (!Mapped)\n\t\t\tValue = (*iter)->Read(Address, Mapped);\n\t}",
                "\tif (!Mapped && (m_iExternalSoundChip & SNDCHIP_VRC6)) Value = m_pVRC6->Read(Address, Mapped);\n\tif (!Mapped && (m_iExternalSoundChip & SNDCHIP_VRC7)) Value = m_pVRC7->Read(Address, Mapped);\n\tif (!Mapped && (m_iExternalSoundChip & SNDCHIP_FDS)) Value = m_pFDS->Read(Address, Mapped);\n\tif (!Mapped && (m_iExternalSoundChip & SNDCHIP_MMC5)) Value = m_pMMC5->Read(Address, Mapped);\n\tif (!Mapped && (m_iExternalSoundChip & SNDCHIP_N106)) Value = m_pN106->Read(Address, Mapped);",
            );
        assert!(
            !out.contains("ExChips") && !out.contains("static uint32 Time, i;"),
            "APU.cpp patches did not apply"
        );
        out
    });

    // 7. Rewrite TrackerController.cpp cleanly
    let patched_tc = r#"#include <stdio.h>
#include "TrackerController.hpp"
#include "FtmDocument.hpp"
#include "TrackerChannel.h"
extern "C" void ftm_scope_record_note(int ch, int note, int octave, int vol);

#ifndef EF_GROOVE
#define EF_GROOVE 37
#endif

static int compute_tempo_decrement(const FtmDocument *doc, unsigned int tempo, unsigned int speed)
{
	if (speed == 0)
		speed = 1;
	int dec = 0;
	if (tempo == 0) {
		unsigned int ticksPerSec = doc ? doc->GetFrameRate() : 60;
		if (ticksPerSec == 0) ticksPerSec = 60;
		dec = (int)((60u * ticksPerSec) / speed);
	} else {
		dec = (int)((tempo * 24u) / speed);
	}
	return dec > 0 ? dec : 1;
}

TrackerController::TrackerController()
	: m_document(NULL), m_trackerChannels(NULL),
	  m_jumped(false), m_didJump(false), m_halted(true),
	  m_frame(0), m_row(0), m_jumpFrame(0), m_jumpRow(0),
	  m_lastDocTempo(0), m_lastDocSpeed(0),
	  m_tempo(150), m_speed(6), m_tempoAccum(0), m_tempoDecrement(600),
	  m_elapsedFrames(0)
{
	for (int i = 0; i < MAX_CHANNELS; i++)
		m_muted[i] = false;
}

TrackerController::~TrackerController()
{
}

void TrackerController::tick()
{
	if (m_halted || !m_document)
		return;

	if (m_tempoDecrement <= 0) {
		m_tempoDecrement = compute_tempo_decrement(m_document, m_tempo, m_speed);
	}

	if (m_tempoAccum <= 0)
	{
		int ticksPerSec = m_document->GetFrameRate();
		if (ticksPerSec <= 0) ticksPerSec = 60;
		m_tempoAccum += 60 * ticksPerSec;

		playRow();
	}

	m_tempoAccum -= m_tempoDecrement;
}

void TrackerController::playRow()
{
	if (!m_document)
		return;

	unsigned int track = m_document->GetSelectedTrack();
	unsigned int num_frames = m_document->GetFrameCount();
	unsigned int pattern_length = m_document->GetPatternLength();
	int channels = m_document->GetAvailableChannels();
	if (channels < 0) channels = 0;
	if (channels > MAX_CHANNELS) channels = MAX_CHANNELS;
	if (num_frames == 0 || pattern_length == 0)
		return;

	m_jumped = false;
	m_didJump = false;

	m_frame = (m_jumpFrame < num_frames) ? m_jumpFrame : 0;
	m_row = (m_jumpRow < pattern_length) ? m_jumpRow : 0;

	if (m_elapsedFrames == 999999u && m_frame == 0 && m_row == 0) {
		/* Natural wrap from end of last frame: restore initial tempo/speed/groove & mark channel reset */
		m_elapsedFrames = 0;
		unsigned int initSpeed = m_document->GetSongSpeed();
		ftm_groove_init_track(m_document, track, initSpeed, &initSpeed);
		m_tempo = m_document->GetSongTempo();
		m_speed = (initSpeed == 0) ? 6 : initSpeed;
		m_tempoDecrement = compute_tempo_decrement(m_document, m_tempo, m_speed);
		ftm_mark_natural_wrap(m_document);
	}

	{
		unsigned int stepSpeed = 0;
		if (ftm_groove_next_speed(m_document, &stepSpeed)) {
			m_speed = stepSpeed;
			m_tempoDecrement = compute_tempo_decrement(m_document, m_tempo, m_speed);
		}
	}

	int rowJumpTarget = -1;
	int rowSkipTarget = -1;
	unsigned int splitPoint = m_document->GetSpeedSplitPoint();

	for (int i = 0; i < channels; i++)
	{
		stChanNote note;
		unsigned int pattern = m_document->GetPatternAtFrame(m_frame, i);
		m_document->GetDataAtPattern(track, pattern, i, m_row, &note);

		int effCols = (int)m_document->GetEffColumns(i) + 1;
		if (effCols > MAX_EFFECT_COLUMNS) effCols = MAX_EFFECT_COLUMNS;

		for (int c = 0; c < effCols; c++)
		{
			unsigned char effNum = note.EffNumber[c];
			unsigned char effParam = note.EffParam[c];
			switch (effNum)
			{
			case EF_SPEED:
				if (effParam == 0)
					effParam = 1;
				if (effParam >= splitPoint) {
					m_tempo = effParam;
				} else {
					ftm_groove_disable(m_document);
					m_speed = effParam;
				}
				m_tempoDecrement = compute_tempo_decrement(m_document, m_tempo, m_speed);
				break;
			case EF_GROOVE:
			{
				unsigned int gSpeed = 0;
				if (ftm_groove_select(m_document, effParam, &gSpeed)) {
					m_speed = gSpeed;
					m_tempoDecrement = compute_tempo_decrement(m_document, m_tempo, m_speed);
				}
				break;
			}
			case EF_JUMP:
				rowJumpTarget = (int)effParam;
				m_didJump = true;
				break;
			case EF_SKIP:
				rowSkipTarget = (int)effParam;
				break;
			case EF_HALT:
				m_halted = true;
				break;
			default:
				break;
			}
		}

		if (!muted(i) && m_trackerChannels && m_trackerChannels[i] != NULL)
		{
			ftm_scope_record_note(i, (int)note.Note, (int)note.Octave, (int)note.Vol);
			m_trackerChannels[i]->SetNote(note);
		}
	}

	if (rowJumpTarget >= 0)
	{
		m_jumpFrame = ((unsigned int)rowJumpTarget < num_frames) ? (unsigned int)rowJumpTarget : 0;
		m_jumpRow = (rowSkipTarget >= 0 && (unsigned int)rowSkipTarget < pattern_length)
			? (unsigned int)rowSkipTarget
			: 0;
		m_elapsedFrames++;
		m_jumped = true;
	}
	else if (rowSkipTarget >= 0)
	{
		unsigned int nextFrame = m_frame + 1;
		m_jumpFrame = (nextFrame < num_frames) ? nextFrame : 0;
		m_jumpRow = ((unsigned int)rowSkipTarget < pattern_length) ? (unsigned int)rowSkipTarget : 0;
		m_elapsedFrames++;
		m_jumped = true;
	}
	else
	{
		m_jumpRow++;
		if (m_jumpRow >= pattern_length)
		{
			m_jumpRow = 0;
			m_jumpFrame++;
			if (m_jumpFrame >= num_frames)
			{
				m_jumpFrame = 0;
				/* Sentinel triggers clean tempo/groove/channel reset at start of Frame 0 Row 0 */
				m_elapsedFrames = 999999u;
			}
		}
	}
}

void TrackerController::startAt(unsigned int frame, unsigned int row)
{
	if (!m_document)
		return;

	unsigned int num_frames = m_document->GetFrameCount();
	unsigned int num_rows = m_document->GetPatternLength();
	unsigned int track = m_document->GetSelectedTrack();

	m_frame = (num_frames > 0) ? (frame % num_frames) : 0;
	m_row = (num_rows > 0) ? (row % num_rows) : 0;
	m_jumpFrame = m_frame;
	m_jumpRow = m_row;

	unsigned int initSpeed = m_document->GetSongSpeed();
	ftm_groove_init_track(m_document, track, initSpeed, &initSpeed);
	setTempo(m_document->GetSongTempo(), initSpeed);

	m_lastDocTempo = m_document->GetSongTempo();
	m_lastDocSpeed = m_document->GetSongSpeed();

	m_elapsedFrames = 0;
	m_jumped = false;
	m_didJump = false;
	m_halted = false;
}

void TrackerController::setFrame(unsigned int frame)
{
	if (!m_document)
		return;
	unsigned int num_frames = m_document->GetFrameCount();
	m_jumpFrame = (num_frames > 0 && frame < num_frames) ? frame : 0;
	m_jumpRow = 0;
	m_elapsedFrames++;
	m_jumped = true;
}

void TrackerController::skip(unsigned int row)
{
	if (!m_document)
		return;
	unsigned int patLen = m_document->GetPatternLength();
	setFrame(m_frame + 1);
	m_jumpRow = (patLen > 0 && row < patLen) ? row : 0;
}

void TrackerController::evaluateGlobalEffects(const stChanNote *, int)
{
}

void TrackerController::setTempo(unsigned int tempo, unsigned int speed)
{
	m_tempo = tempo;
	m_speed = (speed == 0) ? 6 : speed;
	m_tempoAccum = 0;
	m_tempoDecrement = compute_tempo_decrement(m_document, m_tempo, m_speed);
}

void TrackerController::initialize(FtmDocument *doc, CTrackerChannel * const * trackerChannels)
{
	m_document = doc;
	m_trackerChannels = trackerChannels;

	if (m_document) {
		m_lastDocTempo = m_document->GetSongTempo();
		m_lastDocSpeed = m_document->GetSongSpeed();
	}

	for (int i = 0; i < MAX_CHANNELS; i++)
	{
		m_muted[i] = false;
	}
}

void TrackerController::setMuted(int channel_offset, bool mute)
{
	if (channel_offset < 0 || channel_offset >= MAX_CHANNELS)
		return;
	if (mute && !m_muted[channel_offset] && m_trackerChannels && m_trackerChannels[channel_offset] != NULL)
	{
		stChanNote halt;
		halt.Instrument = MAX_INSTRUMENTS;
		halt.Note = HALT;
		m_trackerChannels[channel_offset]->SetNote(halt);
	}
	m_muted[channel_offset] = mute;
}
"#;
    std::fs::write(core_dir.join("TrackerController.cpp"), patched_tc)
        .expect("write patched TrackerController.cpp");

    // 8. Patch ChannelHandler.cpp
    patch_file(&core_dir.join("ChannelHandler.cpp"), |s| {
        let out = s
            .replace(
                "\tm_iVolume += (m_iVolSlide & 0xF0) >> 4;\n\tif (m_iVolume < 0)\n\t\tm_iVolume = MAX_VOL;",
                "\tm_iVolume += (m_iVolSlide & 0xF0) >> 4;\n\tif (m_iVolume > MAX_VOL)\n\t\tm_iVolume = MAX_VOL;",
            )
            .replace(
                "\tm_iPortaTo = TriggerNote(m_iNote);",
                "\tif (m_iNote < 0) m_iNote = 0;\n\tif (m_iNote >= NOTE_COUNT) m_iNote = NOTE_COUNT - 1;\n\tm_iPortaTo = TriggerNote(m_iNote);",
            )
            .replace(
                "\tif (m_iPitch != 0 && m_iNote != 0 && m_pNoteLookupTable != NULL)\n\t{",
                "\tif (m_iPitch != 0 && m_iNote > 0 && m_iNote < NOTE_COUNT && m_pNoteLookupTable != NULL)\n\t{",
            )
            .replace(
                "int CChannelHandler::GetVibrato() const\n{\n\t// Vibrato offset (4xx)\n\tint VibFreq;",
                "int CChannelHandler::GetVibrato() const\n{\n\tif (m_pVibratoTable == NULL)\n\t\treturn 0;\n\t// Vibrato offset (4xx)\n\tint VibFreq = 0;\n\tint depth = m_iVibratoDepth;\n\tif (depth < 0) depth = 0;\n\tif (depth > 240) depth = 240;",
            )
            .replace("m_pVibratoTable[m_iVibratoDepth +", "m_pVibratoTable[depth +")
            .replace(
                "int CChannelHandler::GetTremolo() const\n{\n\t// Tremolo offset (7xx)\n\tint TremVol;",
                "int CChannelHandler::GetTremolo() const\n{\n\tif (m_pVibratoTable == NULL)\n\t\treturn 0;\n\t// Tremolo offset (7xx)\n\tint TremVol = 0;\n\tint depth = m_iTremoloDepth;\n\tif (depth < 0) depth = 0;\n\tif (depth > 240) depth = 240;",
            )
            .replace("m_pVibratoTable[m_iTremoloDepth +", "m_pVibratoTable[depth +")
            .replace(
                "\tif (m_iSeqEnabled[Index] == 1 && pSequence->GetItemCount() > 0)\n\t{\n\t\tint Value = pSequence->GetItem(m_iSeqPointer[Index]);",
                "\tif (pSequence == NULL || Index < 0 || Index >= SEQ_COUNT)\n\t\treturn;\n\tif (m_iSeqEnabled[Index] == 1 && pSequence->GetItemCount() > 0)\n\t{\n\t\tif (m_iSeqPointer[Index] < 0 || m_iSeqPointer[Index] >= (int)pSequence->GetItemCount())\n\t\t{\n\t\t\tm_iSeqEnabled[Index] = 0;\n\t\t\treturn;\n\t\t}\n\t\tint Value = pSequence->GetItem(m_iSeqPointer[Index]);",
            )
            .replace(
                "\tint releasePoint = pSeq->GetReleasePoint();",
                "\tif (pSeq == NULL || Index < 0 || Index >= SEQ_COUNT)\n\t\treturn;\n\tint releasePoint = pSeq->GetReleasePoint();",
            );
        assert!(
            out.contains("if (m_iPitch != 0 && m_iNote > 0 && m_iNote < NOTE_COUNT")
                && out.contains("if (m_iVolume > MAX_VOL)")
                && out.contains("if (m_pVibratoTable == NULL)")
                && out.contains("if (pSequence == NULL || Index < 0 || Index >= SEQ_COUNT)")
                && out.contains("if (pSeq == NULL || Index < 0 || Index >= SEQ_COUNT)"),
            "ChannelHandler.cpp patches did not apply"
        );
        out
    });

    // 9. Patch Channels2A03.cpp (DPCM bounds / NULL sample guards)
    patch_file(&core_dir.join("Channels2A03.cpp"), |s| {
        let out = s
            .replace(
                "\tSampleIndex = Inst->GetSample(Octave, Note - 1);",
                "\tif (Note < 1 || Note > NOTE_RANGE || Octave < 0 || Octave >= OCTAVE_RANGE)\n\t\treturn;\n\tSampleIndex = Inst->GetSample(Octave, Note - 1);",
            )
            .replace(
                "\t\tCDSample *DSample = m_pDocument->GetDSample(SampleIndex - 1);\n\n\t\tint SampleSize = DSample->SampleSize;\n\n\t\tif (SampleSize > 0)\n\t\t{\n\t\t\tm_pSampleMem->SetMem(DSample->SampleData, SampleSize);",
                "\t\tif (SampleIndex <= MAX_DSAMPLES) {\n\t\tCDSample *DSample = m_pDocument->GetDSample(SampleIndex - 1);\n\n\t\tint SampleSize = (DSample && DSample->SampleData) ? DSample->SampleSize : 0;\n\n\t\tif (SampleSize > 0)\n\t\t{\n\t\t\tm_pSampleMem->SetMem(DSample->SampleData, SampleSize);",
            )
            .replace(
                "\t\t\tm_iRetriggerCntr = m_iRetrigger;\n\t\t}\n\t}",
                "\t\t\tm_iRetriggerCntr = m_iRetrigger;\n\t\t}\n\t\t}\n\t}",
            );
        assert!(
            out.contains("if (Note < 1 || Note > NOTE_RANGE || Octave < 0 || Octave >= OCTAVE_RANGE)")
                && out.contains("(DSample && DSample->SampleData) ? DSample->SampleSize : 0"),
            "Channels2A03.cpp patches did not apply"
        );
        out
    });

    // 10. Patch ChannelsVRC6.cpp
    patch_file(&core_dir.join("ChannelsVRC6.cpp"), |s| {
        let out = s.replace(
            "\tpInstrument = (CInstrumentVRC6*)m_pDocument->GetInstrument(m_iInstrument);\n\n\tif (!pInstrument)\n\t\treturn;",
            "\tpInstrument = (CInstrumentVRC6*)m_pDocument->GetInstrument(m_iInstrument);\n\n\tif (!pInstrument || pInstrument->GetType() != INST_VRC6)\n\t\treturn;",
        );
        assert!(out.contains("pInstrument->GetType() != INST_VRC6"), "ChannelsVRC6.cpp patches did not apply");
        out
    });

    // 11. Patch ChannelsVRC7.cpp
    patch_file(&core_dir.join("ChannelsVRC7.cpp"), |s| {
        let out = s
            .replace(
                "\tif (m_iInstrument != MAX_INSTRUMENTS)\n\t\tpInstrument = (CInstrumentVRC7*)m_pDocument->GetInstrument(m_iInstrument);",
                "\tif (m_iInstrument < MAX_INSTRUMENTS) {\n\t\tpInstrument = (CInstrumentVRC7*)m_pDocument->GetInstrument(m_iInstrument);\n\t\tif (pInstrument && pInstrument->GetType() != INST_VRC7) pInstrument = NULL;\n\t}",
            )
            .replace(
                "unsigned int CChannelHandlerVRC7::TriggerNote(int Note)\n{",
                "unsigned int CChannelHandlerVRC7::TriggerNote(int Note)\n{\n\tif (Note < 0) Note = 0;\n\tif (Note >= NOTE_COUNT) Note = NOTE_COUNT - 1;",
            );
        assert!(
            out.contains("pInstrument->GetType() != INST_VRC7) pInstrument = NULL;")
                && out.contains("if (Note >= NOTE_COUNT) Note = NOTE_COUNT - 1;"),
            "ChannelsVRC7.cpp patches did not apply"
        );
        out
    });

    // 12. Patch ChannelsFDS.cpp
    patch_file(&core_dir.join("ChannelsFDS.cpp"), |s| {
        let out = s
            .replace(
                "\tm_iSeqEnabled[SEQ_PITCH] = 0;",
                "\tm_iSeqEnabled[SEQ_PITCH] = 0;\n\tm_pVolumeSeq = NULL;\n\tm_pArpeggioSeq = NULL;\n\tm_pPitchSeq = NULL;",
            )
            .replace(
                "\t\t\tm_iSeqEnabled[SEQ_VOLUME] = (m_pVolumeSeq->GetItemCount() > 0) ? 1 : 0;",
                "\t\t\tm_iSeqEnabled[SEQ_VOLUME] = (m_pVolumeSeq && m_pVolumeSeq->GetItemCount() > 0) ? 1 : 0;",
            )
            .replace(
                "\t\t\tm_iSeqEnabled[SEQ_ARPEGGIO] = (m_pArpeggioSeq->GetItemCount() > 0) ? 1 : 0;",
                "\t\t\tm_iSeqEnabled[SEQ_ARPEGGIO] = (m_pArpeggioSeq && m_pArpeggioSeq->GetItemCount() > 0) ? 1 : 0;",
            )
            .replace(
                "\t\t\tm_iSeqEnabled[SEQ_PITCH] = (m_pPitchSeq->GetItemCount() > 0) ? 1 : 0;",
                "\t\t\tm_iSeqEnabled[SEQ_PITCH] = (m_pPitchSeq && m_pPitchSeq->GetItemCount() > 0) ? 1 : 0;",
            );
        assert!(
            out.contains("m_pVolumeSeq = NULL;")
                && out.contains("m_pVolumeSeq && m_pVolumeSeq->GetItemCount()"),
            "ChannelsFDS.cpp patches did not apply"
        );
        out
    });

    // 13. Patch APU/Mixer.cpp for real-time per-channel waveform capture (VRC7 + Blip chips)
    patch_file(&apu_dir.join("Mixer.cpp"), |s| {
        let out = s
            .replace(
                "#include \"emu2413.h\"\n",
                "#include \"emu2413.h\"\nextern \"C\" void ftm_scope_record_value(int chan_id, int abs_value, int frame_cycles);\nextern \"C\" void ftm_scope_record_vrc7(int ch_idx, int vol);\nextern \"C\" void ftm_scope_finish_frame(int total_cycles);\n",
            )
            .replace(
                "\tfor (int i = 0; i < 6; i++)\n\t\tStoreChannelLevel(CHANID_VRC7_CH1 + i, OPLL_getchanvol(i));",
                "\tfor (int i = 0; i < 6; i++) {\n\t\tint v = OPLL_getchanvol(i);\n\t\tStoreChannelLevel(CHANID_VRC7_CH1 + i, v);\n\t\tftm_scope_record_vrc7(i, v);\n\t}",
            )
            .replace(
                "\t// Return number of samples available\n\treturn BlipBuffer.samples_avail();",
                "\tftm_scope_finish_frame(t);\n\n\t// Return number of samples available\n\treturn BlipBuffer.samples_avail();",
            )
            .replace(
                "\tStoreChannelLevel(ChanID, AbsValue);",
                "\tStoreChannelLevel(ChanID, AbsValue);\n\tftm_scope_record_value(ChanID, AbsValue, FrameCycles);",
            );
        assert!(
            out.contains("ftm_scope_record_value(ChanID, AbsValue, FrameCycles);")
                && out.contains("ftm_scope_finish_frame(t);")
                && out.contains("ftm_scope_record_vrc7(i, v);"),
            "Mixer.cpp scope patches did not apply"
        );
        out
    });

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

    // 2. C++ sources (all read from OUT_DIR/patched_core so every TU sees patched headers!)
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

    for f in &cpp_files {
        cpp_build.file(core_dir.join(f));
    }
    cpp_build.file(src_root.join("core").join("io.cpp"));
    cpp_build.file(manifest_dir.join("ftm_bridge.cpp"));
    cpp_build.compile("ftm_core");
}
