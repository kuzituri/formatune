package com.formatune.app.ui.settings

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.formatune.app.R
import com.formatune.app.audio.DecoderSettings
import com.formatune.app.audio.EngineSnapshot
import kotlin.math.roundToInt

internal enum class DecoderPluginId(
    val titleRes: Int,
    val formatsSubtitle: String,
    val searchKeywords: String,
    val formats: List<String>,
) {
    GME(
        titleRes = R.string.settings_gme_header,
        formatsSubtitle = "SPC / NSF / NSFE / GBS / VGM / VGZ / HES / AY / GYM / KSS / SAP",
        searchKeywords = "gme libgme spc nsf nsfe gbs vgm vgz hes ay gym kss sap snes nes famicom gameboy",
        formats = listOf("SPC", "NSF", "NSFE", "GBS", "VGM", "VGZ", "HES", "AY", "GYM", "KSS", "SAP"),
    ),
    VGMSTREAM(
        titleRes = R.string.settings_vgmstream_header,
        formatsSubtitle = "FSB / SVS / PSH / BRSTM / BCSTM / BFSTM / ADX / HCA / DSP / VAG / XA / WAV / OGG / WEM / SCD",
        searchKeywords = "vgmstream fsb fsb4 fsb5 svs psh brstm bcstm bfstm adx hca dsp idsp vag xa wav ogg vorbis wem scd awb msf str aix genh hps ast rsd rwsd atrac at3 xma",
        formats = listOf("FSB", "SVS", "PSH", "BRSTM", "BCSTM", "BFSTM", "ADX", "HCA", "DSP", "IDSP", "VAG", "XA", "WAV", "OGG", "WEM", "SCD", "AWB", "MSF", "STR", "AIX", "HPS", "AST", "RSD"),
    ),
    FFMPEG(
        titleRes = R.string.settings_ffmpeg_header,
        formatsSubtitle = "FLAC / MP3 / M4A / AAC / ALAC / Opus / WMA / AIFF / CAF / APE / WV / TTA / TAK",
        searchKeywords = "ffmpeg flac fla mp3 mp2 mp1 m4a m4b mp4 aac alac opus oga spx wma aiff aif aifc caf ape wv wavpack tta tak mpc mka webm ac3 eac3 dts",
        formats = listOf("FLAC", "MP3", "M4A", "AAC", "ALAC", "OPUS", "WMA", "AIFF", "CAF", "APE", "WV", "TTA", "TAK", "MPC", "MKA", "AC3", "DTS"),
    ),
    XMP(
        titleRes = R.string.settings_xmp_header,
        formatsSubtitle = "MOD / XM / S3M / IT / STM / MTM / UMX / 669 / FAR / OKT / MED",
        searchKeywords = "xmp libxmp tracker mod xm s3m it stm mtm umx 669 far okt med amiga",
        formats = listOf("MOD", "XM", "S3M", "IT", "STM", "MTM", "UMX", "669", "FAR", "OKT", "MED"),
    ),
    OPENMPT(
        titleRes = R.string.settings_openmpt_header,
        formatsSubtitle = "MPTM / MOD / XM / S3M / IT / MO3 / J2B / PTM / PSM / DBM",
        searchKeywords = "openmpt libopenmpt mptm mod xm s3m it mo3 j2b ptm psm dbm tracker module",
        formats = listOf("MPTM", "MOD", "XM", "S3M", "IT", "MO3", "J2B", "PTM", "PSM", "DBM"),
    ),
    FTM(
        titleRes = R.string.settings_ftm_header,
        formatsSubtitle = "FTM / 0CC / DNM (2A03 + VRC6 / VRC7 / FDS / MMC5 / N163 / S5B)",
        searchKeywords = "famitracker ftm 0cc dnm 2a03 vrc6 vrc7 fds mmc5 n163 s5b nes",
        formats = listOf("FTM", "0CC", "DNM"),
    ),
    GSF(
        titleRes = R.string.settings_gsf_header,
        formatsSubtitle = "GSF / MINIGSF (Game Boy Advance)",
        searchKeywords = "viogsf gsf minigsf gsflib gba gameboy advance",
        formats = listOf("GSF", "MINIGSF"),
    ),
    TWOSF(
        titleRes = R.string.settings_twosf_header,
        formatsSubtitle = "2SF / MINI2SF (Nintendo DS)",
        searchKeywords = "vio2sf 2sf mini2sf 2sflib nds ds nintendo",
        formats = listOf("2SF", "MINI2SF"),
    ),
    USF(
        titleRes = R.string.settings_usf_header,
        formatsSubtitle = "USF / MINIUSF (Nintendo 64)",
        searchKeywords = "lazyusf2 usf miniusf usflib n64 nintendo64",
        formats = listOf("USF", "MINIUSF"),
    ),
    PSF(
        titleRes = R.string.settings_psf_header,
        formatsSubtitle = "PSF / MINIPSF / PSF2 / MINIPSF2 (PlayStation 1 & 2)",
        searchKeywords = "psf minipsf psflib psf2 minipsf2 psf2lib ps1 ps2 playstation sexypsf aopsf highly experimental bios hebios",
        formats = listOf("PSF", "PSF2", "MINIPSF", "MINIPSF2"),
    ),
    MIDI(
        titleRes = R.string.settings_midi_header,
        formatsSubtitle = "MID / MIDI / RMI / SF2 SoundFont",
        searchKeywords = "midi mid rmi sf2 soundfont rustysynth",
        formats = listOf("MIDI", "MID", "RMI"),
    ),
    ;

    fun volumeFrom(ds: DecoderSettings): Float = when (this) {
        GME -> ds.gmeVolume
        VGMSTREAM -> ds.vgmstreamVolume
        FFMPEG -> ds.ffmpegVolume
        XMP -> ds.xmpVolume
        OPENMPT -> ds.openmptVolume
        FTM -> ds.ftmVolume
        GSF -> ds.gsfVolume
        TWOSF -> ds.twosfVolume
        USF -> ds.usfVolume
        PSF -> ds.psfVolume
        MIDI -> ds.midiVolume
    }
}


@Composable
internal fun SettingsSwitchRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable { onCheckedChange(!checked) }
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
            )
            Text(
                text = subtitle,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}

@Composable
internal fun DecoderVolumeSlider(
    volume: Float,
    onVolumeChange: (Float) -> Unit,
) {
    val clamped = volume.coerceIn(0f, 2f)
    val percent = (clamped * 100f).roundToInt()
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.settings_decoder_volume),
                style = MaterialTheme.typography.bodyMedium,
            )
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (percent != 100) {
                    TextButton(
                        onClick = { onVolumeChange(1.0f) },
                        modifier = Modifier.padding(0.dp),
                    ) {
                        Text("100%", style = MaterialTheme.typography.labelSmall)
                    }
                }
                Text(
                    text = "$percent%",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.primary,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
        Slider(
            value = clamped,
            onValueChange = { raw ->
                val snapped = (raw * 20f).roundToInt() / 20f
                onVolumeChange(snapped.coerceIn(0f, 2f))
            },
            valueRange = 0f..2f,
        )
    }
}
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PluginDetailContent(
    plugin: DecoderPluginId,
    snapshot: EngineSnapshot,
    onUpdateDecoderSettings: (DecoderSettings) -> Unit,
    onOpenBiosPicker: () -> Unit,
    onOpenSoundFontPicker: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val ds = snapshot.config.decoderSettings

    Column(
        modifier = modifier
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = plugin.formatsSubtitle,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 4.dp),
        )

        ElevatedCard(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
            ),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                when (plugin) {
                    DecoderPluginId.GME -> {
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_gme_accuracy),
                            subtitle = stringResource(R.string.settings_gme_accuracy_desc),
                            checked = ds.gmeAccuracy,
                            onCheckedChange = { onUpdateDecoderSettings(ds.copy(gmeAccuracy = it)) },
                        )
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_gme_echo),
                            subtitle = stringResource(R.string.settings_gme_echo_desc),
                            checked = ds.gmeEchoEnabled,
                            onCheckedChange = { onUpdateDecoderSettings(ds.copy(gmeEchoEnabled = it)) },
                        )
                        DecoderVolumeSlider(
                            volume = ds.gmeVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(gmeVolume = it)) },
                        )
                    }

                    DecoderPluginId.VGMSTREAM -> {
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_vgmstream_ignore_loop),
                            subtitle = stringResource(R.string.settings_vgmstream_ignore_loop_desc),
                            checked = ds.vgmstreamIgnoreLoop,
                            onCheckedChange = {
                                onUpdateDecoderSettings(
                                    ds.copy(
                                        vgmstreamIgnoreLoop = it,
                                        vgmstreamForceLoop = if (it) false else ds.vgmstreamForceLoop,
                                    ),
                                )
                            },
                        )
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_vgmstream_force_loop),
                            subtitle = stringResource(R.string.settings_vgmstream_force_loop_desc),
                            checked = ds.vgmstreamForceLoop,
                            onCheckedChange = {
                                onUpdateDecoderSettings(
                                    ds.copy(
                                        vgmstreamForceLoop = it,
                                        vgmstreamIgnoreLoop = if (it) false else ds.vgmstreamIgnoreLoop,
                                    ),
                                )
                            },
                        )
                        DecoderVolumeSlider(
                            volume = ds.vgmstreamVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(vgmstreamVolume = it)) },
                        )
                    }

                    DecoderPluginId.FFMPEG -> {
                        DecoderVolumeSlider(
                            volume = ds.ffmpegVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(ffmpegVolume = it)) },
                        )
                    }

                    DecoderPluginId.XMP -> {
                        Text(
                            text = stringResource(R.string.settings_xmp_interp),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            listOf(
                                0 to R.string.settings_xmp_interp_nearest,
                                1 to R.string.settings_xmp_interp_linear,
                                2 to R.string.settings_xmp_interp_spline,
                            ).forEach { (mode, labelRes) ->
                                FilterChip(
                                    selected = ds.xmpInterp == mode,
                                    onClick = { onUpdateDecoderSettings(ds.copy(xmpInterp = mode)) },
                                    label = { Text(stringResource(labelRes), maxLines = 1, softWrap = false) },
                                )
                            }
                        }
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_xmp_dsp),
                            subtitle = stringResource(R.string.settings_xmp_dsp_desc),
                            checked = ds.xmpDspLowpass,
                            onCheckedChange = { onUpdateDecoderSettings(ds.copy(xmpDspLowpass = it)) },
                        )
                        Column {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    text = stringResource(R.string.settings_xmp_stereo),
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                                Text(
                                    text = "${ds.xmpStereoMix}%",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                            }
                            Slider(
                                value = ds.xmpStereoMix.toFloat(),
                                onValueChange = {
                                    onUpdateDecoderSettings(ds.copy(xmpStereoMix = it.toInt().coerceIn(0, 100)))
                                },
                                valueRange = 0f..100f,
                            )
                        }
                        DecoderVolumeSlider(
                            volume = ds.xmpVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(xmpVolume = it)) },
                        )
                    }

                    DecoderPluginId.OPENMPT -> {
                        DecoderVolumeSlider(
                            volume = ds.openmptVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(openmptVolume = it)) },
                        )
                    }

                    DecoderPluginId.FTM -> {
                        DecoderVolumeSlider(
                            volume = ds.ftmVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(ftmVolume = it)) },
                        )
                    }

                    DecoderPluginId.GSF -> {
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_gsf_interpolation),
                            subtitle = stringResource(R.string.settings_gsf_interpolation_desc),
                            checked = ds.gsfInterpolation,
                            onCheckedChange = { onUpdateDecoderSettings(ds.copy(gsfInterpolation = it)) },
                        )
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_gsf_declicking),
                            subtitle = stringResource(R.string.settings_gsf_declicking_desc),
                            checked = ds.gsfDeclicking,
                            onCheckedChange = { onUpdateDecoderSettings(ds.copy(gsfDeclicking = it)) },
                        )
                        Column {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    text = stringResource(R.string.settings_gsf_filtering),
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                                Text(
                                    text = "${(ds.gsfFiltering * 100f).toInt()}%",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                            }
                            Slider(
                                value = ds.gsfFiltering.coerceIn(0f, 1f),
                                onValueChange = {
                                    onUpdateDecoderSettings(ds.copy(gsfFiltering = it.coerceIn(0f, 1f)))
                                },
                                valueRange = 0f..1f,
                            )
                        }
                        DecoderVolumeSlider(
                            volume = ds.gsfVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(gsfVolume = it)) },
                        )
                    }

                    DecoderPluginId.TWOSF -> {
                        Text(
                            text = stringResource(R.string.settings_twosf_interp),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            listOf(
                                0 to R.string.settings_twosf_interp_none,
                                1 to R.string.settings_twosf_interp_linear,
                                2 to R.string.settings_twosf_interp_cosine,
                            ).forEach { (mode, labelRes) ->
                                FilterChip(
                                    selected = ds.twosfInterp == mode,
                                    onClick = { onUpdateDecoderSettings(ds.copy(twosfInterp = mode)) },
                                    label = { Text(stringResource(labelRes), maxLines = 1, softWrap = false) },
                                )
                            }
                        }
                        DecoderVolumeSlider(
                            volume = ds.twosfVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(twosfVolume = it)) },
                        )
                    }

                    DecoderPluginId.USF -> {
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_usf_hle),
                            subtitle = stringResource(R.string.settings_usf_hle_desc),
                            checked = ds.usfHleAudio,
                            onCheckedChange = { onUpdateDecoderSettings(ds.copy(usfHleAudio = it)) },
                        )
                        DecoderVolumeSlider(
                            volume = ds.usfVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(usfVolume = it)) },
                        )
                    }

                    DecoderPluginId.PSF -> {
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_psf_prefer_hle),
                            subtitle = stringResource(R.string.settings_psf_prefer_hle_desc),
                            checked = ds.psfPreferHle,
                            onCheckedChange = { onUpdateDecoderSettings(ds.copy(psfPreferHle = it)) },
                        )
                        SettingsSwitchRow(
                            title = stringResource(R.string.settings_psf_reverb),
                            subtitle = stringResource(R.string.settings_psf_reverb_desc),
                            checked = ds.psfReverbEnabled,
                            onCheckedChange = { onUpdateDecoderSettings(ds.copy(psfReverbEnabled = it)) },
                        )
                        Text(
                            text = stringResource(
                                if (snapshot.psfBiosLoaded) R.string.settings_psf_bios_loaded
                                else R.string.settings_psf_bios_builtin,
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        FilledTonalButton(
                            onClick = onOpenBiosPicker,
                            shape = RoundedCornerShape(12.dp),
                        ) {
                            Text(
                                stringResource(
                                    if (snapshot.psfBiosLoaded) R.string.settings_psf_bios_replace
                                    else R.string.settings_psf_bios_load,
                                ),
                            )
                        }
                        DecoderVolumeSlider(
                            volume = ds.psfVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(psfVolume = it)) },
                        )
                    }

                    DecoderPluginId.MIDI -> {
                        Text(
                            text = if (snapshot.soundfontLoaded) {
                                stringResource(R.string.settings_midi_sf2_loaded, snapshot.soundfontName)
                            } else {
                                stringResource(R.string.settings_midi_sf2_empty)
                            },
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        FilledTonalButton(
                            onClick = onOpenSoundFontPicker,
                            shape = RoundedCornerShape(12.dp),
                        ) {
                            Text(
                                stringResource(
                                    if (snapshot.soundfontLoaded) R.string.settings_midi_sf2_change
                                    else R.string.settings_midi_sf2_select,
                                ),
                            )
                        }
                        DecoderVolumeSlider(
                            volume = ds.midiVolume,
                            onVolumeChange = { onUpdateDecoderSettings(ds.copy(midiVolume = it)) },
                        )
                    }
                }
            }
        }

        // Per-format volume overrides for this plugin's formats
        ElevatedCard(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
            ),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = stringResource(R.string.settings_format_volume_header),
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = stringResource(R.string.settings_format_volume_note),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                plugin.formats.forEachIndexed { idx, fmt ->
                    FormatVolumeRow(
                        formatKey = fmt,
                        volume = ds.volumeForFormat(fmt),
                        onVolumeChange = { newVol ->
                            onUpdateDecoderSettings(ds.withFormatVolume(fmt, newVol))
                        },
                    )
                    if (idx < plugin.formats.lastIndex) {
                        HorizontalDivider(
                            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f),
                        )
                    }
                }
            }
        }
    }
}

