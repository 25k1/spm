package org.gozaltech.speakingmouse.tts

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.input.OutputTransformation
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenu
import androidx.compose.material3.ExposedDropdownMenuAnchorType
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(model: SettingsModel, onListen: () -> Unit) {
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    var problem by rememberSaveable { mutableStateOf<String?>(null) }
    val show: (Notice) -> Unit = { notice ->
        if (notice.problem) {
            problem = notice.message
        } else {
            snackbar.currentSnackbarData?.dismiss()
            scope.launch { snackbar.showSnackbar(notice.message) }
        }
    }
    val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) show(model.import(uri))
    }
    Scaffold(
        topBar = { TopAppBar(title = { Text(stringResource(R.string.settings_title)) }) },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            VoicePicker(model.voice, model::chooseVoice)
            PreviewField(model)
            Button(onClick = onListen, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.listen)) }
            Heading(stringResource(R.string.settings))
            for (setting in Catalog.adjustable) {
                if (setting.kind == SettingKind.BOOLEAN) SwitchSetting(setting, model) else SliderSetting(setting, model)
                HorizontalDivider()
            }
            OutlinedButton(onClick = { show(model.restoreDefaults()) }, modifier = Modifier.fillMaxWidth()) {
                Text(stringResource(R.string.restore_defaults))
            }
            Heading(stringResource(R.string.dictionaries))
            Text(stringResource(R.string.dictionaries_summary), style = MaterialTheme.typography.bodyMedium)
            if (model.files.isEmpty()) {
                Text(stringResource(R.string.no_dictionaries), modifier = Modifier.padding(vertical = 8.dp))
            }
            for (row in model.files) {
                DictionaryItem(row) { show(model.remove(row)) }
            }
            Button(onClick = { importer.launch(arrayOf("*/*")) }, modifier = Modifier.fillMaxWidth()) {
                Text(stringResource(R.string.import_dictionary))
            }
            Text(
                stringResource(R.string.version, Native.version()),
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(top = 16.dp),
            )
        }
    }
    problem?.let { message ->
        AlertDialog(
            onDismissRequest = { problem = null },
            confirmButton = { TextButton(onClick = { problem = null }) { Text(stringResource(android.R.string.ok)) } },
            title = { Text(stringResource(R.string.problem)) },
            text = { Text(message) },
        )
    }
}

@Composable
private fun PreviewField(model: SettingsModel) {
    val style = SpanStyle(background = MaterialTheme.colorScheme.primaryContainer, color = MaterialTheme.colorScheme.onPrimaryContainer)
    val spoken = model.spoken
    LaunchedEffect(model) {
        snapshotFlow { model.previewText() }.collect(model::keepPreview)
    }
    OutlinedTextField(
        state = model.preview,
        label = { Text(stringResource(R.string.preview)) },
        placeholder = { Text(stringResource(R.string.sample_text)) },
        outputTransformation = OutputTransformation {
            if (spoken != null && spoken.last < length) {
                addStyle(style, spoken.first, spoken.last + 1)
            }
        },
        lineLimits = TextFieldLineLimits.MultiLine(minHeightInLines = 2),
        modifier = Modifier.fillMaxWidth().testTag("preview"),
    )
}

@Composable
private fun Heading(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.titleLarge,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier
            .padding(top = 20.dp, bottom = 4.dp)
            .semantics { heading() },
    )
}

private fun voiceLabel(voice: VoiceEntry): String = "${voice.name} (${voice.id})"

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun VoicePicker(selected: Int, onSelect: (Int) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    ExposedDropdownMenuBox(expanded = expanded, onExpandedChange = { expanded = it }, modifier = Modifier.padding(top = 8.dp)) {
        OutlinedTextField(
            value = voiceLabel(Catalog.voices[selected]),
            onValueChange = {},
            readOnly = true,
            singleLine = true,
            label = { Text(stringResource(R.string.voice)) },
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(expanded = expanded) },
            modifier = Modifier
                .fillMaxWidth()
                .testTag("voice")
                .menuAnchor(ExposedDropdownMenuAnchorType.PrimaryNotEditable),
        )
        ExposedDropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            for (voice in Catalog.voices) {
                DropdownMenuItem(
                    text = { Text(voiceLabel(voice)) },
                    onClick = {
                        onSelect(voice.index)
                        expanded = false
                    },
                    modifier = Modifier.testTag("voice:${voice.id}"),
                    contentPadding = ExposedDropdownMenuDefaults.ItemContentPadding,
                )
            }
        }
    }
}

@Composable
private fun settingTitle(setting: SettingEntry): String = TITLES[setting.name]?.let { stringResource(it) } ?: setting.name

@Composable
private fun settingSummary(setting: SettingEntry): String = SUMMARIES[setting.name]?.let { stringResource(it) } ?: setting.description

@Composable
private fun Summary(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun SwitchSetting(setting: SettingEntry, model: SettingsModel) {
    val on = (model[setting] ?: setting.default ?: 0) != 0
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .testTag("setting:${setting.name}")
            .toggleable(value = on, role = Role.Switch) { model[setting] = if (it) 1 else 0 }
            .padding(vertical = 8.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(settingTitle(setting), style = MaterialTheme.typography.titleMedium)
            Summary(settingSummary(setting))
        }
        Switch(checked = on, onCheckedChange = null, modifier = Modifier.padding(start = 16.dp))
    }
}

@Composable
private fun SliderSetting(setting: SettingEntry, model: SettingsModel) {
    val title = settingTitle(setting)
    val stored = model[setting]
    val own = setting.default == null && stored == null
    val shown = (stored ?: setting.default)?.toString() ?: stringResource(R.string.voice_own)
    val current = (stored ?: setting.default ?: (setting.minimum + setting.maximum) / 2).coerceIn(setting.minimum, setting.maximum)
    Column(modifier = Modifier.padding(vertical = 8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            Text(shown, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.testTag("value:${setting.name}"))
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            StepButton("−", stringResource(R.string.decrease_named, title), "decrease:${setting.name}", !own && current > setting.minimum) {
                model[setting] = current - 1
            }
            val slider = remember(setting.name) {
                SliderState(current.toFloat(), 0, setting.minimum.toFloat()..setting.maximum.toFloat())
            }
            SideEffect {
                if (slider.value.roundToInt() != current) slider.value = current.toFloat()
            }
            Slider(
                state = slider,
                onValueChange = {
                    slider.value = it
                    model[setting] = it.roundToInt()
                },
                enabled = !own,
                modifier = Modifier
                    .weight(1f)
                    .testTag("setting:${setting.name}")
                    .semantics {
                        contentDescription = title
                        stateDescription = shown
                    },
            )
            StepButton("+", stringResource(R.string.increase_named, title), "increase:${setting.name}", !own && current < setting.maximum) {
                model[setting] = current + 1
            }
        }
        if (setting.default == null) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .fillMaxWidth()
                    .testTag("own:${setting.name}")
                    .toggleable(value = own, role = Role.Checkbox) { model[setting] = if (it) null else current }
                    .padding(vertical = 4.dp),
            ) {
                Checkbox(checked = own, onCheckedChange = null)
                Text(stringResource(R.string.voice_own), modifier = Modifier.padding(start = 12.dp))
            }
        }
        Summary(settingSummary(setting))
    }
}

@Composable
private fun StepButton(sign: String, description: String, tag: String, enabled: Boolean, onClick: () -> Unit) {
    IconButton(
        onClick = onClick,
        enabled = enabled,
        modifier = Modifier
            .testTag(tag)
            .semantics { contentDescription = description },
    ) {
        Text(sign, style = MaterialTheme.typography.titleLarge, modifier = Modifier.clearAndSetSemantics {})
    }
}

@Composable
private fun DictionaryItem(row: DictionaryRow, onRemove: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Text("${row.file.name}: ${row.summary}", modifier = Modifier.weight(1f))
        val description = stringResource(R.string.remove_named, row.file.name)
        TextButton(onClick = onRemove, modifier = Modifier.semantics { contentDescription = description }) {
            Text(stringResource(R.string.remove))
        }
    }
}

private val TITLES = mapOf(
    "rate" to R.string.setting_rate,
    "timbre" to R.string.setting_timbre,
    "melody" to R.string.setting_melody,
    "volume" to R.string.setting_volume,
    "pauses" to R.string.setting_pauses,
    "stress" to R.string.setting_stress,
    "trim" to R.string.setting_trim,
    "trim_threshold" to R.string.setting_trim_threshold,
    "trim_silence" to R.string.setting_trim_silence,
    "numbers" to R.string.setting_numbers,
    "latin" to R.string.setting_latin,
    "markup" to R.string.setting_markup,
    "fresh" to R.string.setting_fresh,
    "dictionary" to R.string.setting_dictionary,
)

private val SUMMARIES = mapOf(
    "rate" to R.string.summary_rate,
    "timbre" to R.string.summary_timbre,
    "melody" to R.string.summary_melody,
    "volume" to R.string.summary_volume,
    "pauses" to R.string.summary_pauses,
    "stress" to R.string.summary_stress,
    "trim" to R.string.summary_trim,
    "trim_threshold" to R.string.summary_trim_threshold,
    "trim_silence" to R.string.summary_trim_silence,
    "numbers" to R.string.summary_numbers,
    "latin" to R.string.summary_latin,
    "markup" to R.string.summary_markup,
    "fresh" to R.string.summary_fresh,
    "dictionary" to R.string.summary_dictionary,
)
