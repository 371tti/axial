package dev.axial.rd

import android.net.InetAddresses
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import java.util.UUID

private val standardSizes = listOf(1280 to 720, 1920 to 1080, 2560 to 1440)
private val hostname = Regex("[A-Za-z0-9_.-]+")
private val username = Regex("[A-Za-z0-9_-]{1,32}")

// Mirror the single-tile and level 5.1 limits from axial_rd::android::validate_size.
private fun supported(w: Int, h: Int) = w in 2..4096 && w % 2 == 0 && h in 2..4352 && h % 2 == 0 &&
    w * h <= 8_912_896 && ((w + 63) / 64) * ((h + 63) / 64) <= 2304

// Read pixels before IME insets. Keep both orientations selectable without rotating the phone.
private fun displaySizes(screen: IntSize): List<Pair<Int, Int>> = buildList {
    // Native, two thirds, half or one third, rounded down to even pixels.
    for (divisor in listOf(2, 3, 4, 6)) {
        fun dimension(px: Int) = px / divisor * 2
        val w = dimension(screen.width)
        val h = dimension(screen.height)
        if (supported(w, h) && av1Decoder(w, h) != null) add(w to h)
        if (w != h && supported(h, w) && av1Decoder(h, w) != null) add(h to w)
        if (size >= 4) break
    }
}

private fun bitrate(text: String): Int? {
    if (text.isEmpty()) return 0
    val mbps = text.replace(',', '.')
    if (!mbps.matches(Regex("[0-9]{1,3}(\\.[0-9]{1,6})?"))) return null
    return mbps.toBigDecimal().movePointRight(6).toInt().takeIf { it in 500_000..500_000_000 }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun PcEditor(original: Pc?, close: () -> Unit, save: (Pc, Boolean) -> Unit) {
    val screen = LocalWindowInfo.current.containerSize
    val sizes = remember(screen) { displaySizes(screen) }
    val otherSizes = remember(sizes) {
        standardSizes.filter { (w, h) -> (w to h) !in sizes && av1Decoder(w, h) != null }
    }
    var address by rememberSaveable { mutableStateOf(original?.host.orEmpty()) }
    var usernameText by rememberSaveable { mutableStateOf(original?.user.orEmpty()) }
    var name by rememberSaveable { mutableStateOf(original?.name.orEmpty()) }
    var portText by rememberSaveable { mutableStateOf((original?.port ?: 4433).toString()) }
    var viewOnly by rememberSaveable { mutableStateOf(original?.viewOnly ?: false) }
    var viewport by rememberSaveable { mutableStateOf(original?.viewport.orEmpty()) }
    var shared by rememberSaveable { mutableStateOf(original?.viewport != null) }
    var width by rememberSaveable { mutableStateOf((original?.width ?: 1280).toString()) }
    var height by rememberSaveable { mutableStateOf((original?.height ?: 720).toString()) }
    var editingSize by rememberSaveable { mutableStateOf(false) }
    var rateText by rememberSaveable {
        mutableStateOf(original?.bitrate?.takeIf { it > 0 }?.toBigDecimal()?.movePointLeft(6)
            ?.stripTrailingZeros()?.toPlainString().orEmpty())
    }
    var fpsText by rememberSaveable { mutableStateOf(original?.fps?.takeIf { it > 0 }?.toString().orEmpty()) }
    var advanced by rememberSaveable { mutableStateOf(false) }

    val host = address.trim().removeSurrounding("[", "]").lowercase()
    val user = usernameText.trim()
    val hostValid = host.matches(hostname) || InetAddresses.isNumericAddress(host)
    val userValid = user.matches(username)
    val port = portText.toIntOrNull()?.takeIf { it in 1..65535 }
    val rate = bitrate(rateText)
    val fps = if (fpsText.isEmpty()) 0 else fpsText.toIntOrNull()?.takeIf { it in 1..240 }
    val w = width.toIntOrNull() ?: 0
    val h = height.toIntOrNull() ?: 0
    val custom = editingSize || ((w to h) !in sizes && (w to h) !in otherSizes)
    val sizeError = remember(w, h) {
        when {
            !supported(w, h) -> R.string.home_size_error
            av1Decoder(w, h) == null -> R.string.home_decoder_error
            else -> null
        }
    }
    val displayValid = shared || sizeError == null
    val optionsValid = port != null && rate != null && fps != null

    val valid = hostValid && userValid && displayValid && optionsValid
    fun submit(connect: Boolean) {
        save(
            Pc(
                name.trim(), host, requireNotNull(port), user,
                if (shared) 1280 else w, if (shared) 720 else h,
                if (shared) viewport.trim() else null, viewOnly,
                requireNotNull(rate), requireNotNull(fps),
                original?.id ?: UUID.randomUUID().toString(),
            ),
            connect,
        )
    }

    BackHandler(onBack = close)
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(if (original == null) R.string.home_add else R.string.home_edit)) },
                navigationIcon = {
                    IconButton(onClick = close) {
                        Icon(Icons.Rounded.Close, stringResource(R.string.home_close))
                    }
                },
                actions = {
                    Button(
                        modifier = Modifier.padding(end = 12.dp),
                        enabled = valid, onClick = { submit(false) },
                    ) { Text(stringResource(R.string.home_save)) }
                },
            )
        },
    ) { insets ->
        Box(Modifier.fillMaxSize().padding(insets).imePadding(), contentAlignment = Alignment.TopCenter) {
            Column(
                Modifier.widthIn(max = 580.dp).fillMaxWidth()
                    .verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Field(
                    R.string.home_host, address, { address = it },
                    type = KeyboardType.Uri, next = true, placeholder = "192.168.1.10",
                    error = if (address.isNotBlank() && !hostValid) stringResource(R.string.home_host_error) else null,
                )
                Field(
                    R.string.home_user, usernameText, { usernameText = it },
                    type = KeyboardType.Ascii, next = true, placeholder = "alice",
                    error = if (usernameText.isNotBlank() && !userValid) stringResource(R.string.home_user_error) else null,
                )
                Field(R.string.home_name, name, { name = it })
                Text(stringResource(R.string.home_screen), style = MaterialTheme.typography.titleMedium)
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                    listOf(R.string.home_new, R.string.home_share).forEachIndexed { index, label ->
                        SegmentedButton(
                            selected = shared == (index == 1), onClick = { shared = index == 1 },
                            shape = SegmentedButtonDefaults.itemShape(index, 2),
                        ) { Text(stringResource(label)) }
                    }
                }
                if (shared) {
                    Field(R.string.home_viewport, viewport, { viewport = it }, placeholder = "DP-5-Viewport")
                    Text(stringResource(R.string.choose_later), style = MaterialTheme.typography.bodySmall)
                } else {
                    @Composable
                    fun ResolutionOption(x: Int, y: Int, device: Boolean) {
                        FilterChip(
                            selected = !custom && w == x && h == y,
                            onClick = { editingSize = false; width = x.toString(); height = y.toString() },
                            label = { Text("$x × $y") },
                            leadingIcon = if (device) {{
                                Icon(
                                    if (x > y) Icons.Rounded.StayCurrentLandscape else Icons.Rounded.StayCurrentPortrait,
                                    null, Modifier.size(18.dp),
                                )
                            }} else null,
                        )
                    }
                    if (sizes.isNotEmpty()) {
                        Text(stringResource(R.string.home_device_sizes), style = MaterialTheme.typography.titleSmall)
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            sizes.forEach { (x, y) -> ResolutionOption(x, y, true) }
                        }
                    }
                    Text(stringResource(R.string.home_other_sizes), style = MaterialTheme.typography.titleSmall)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        otherSizes.forEach { (x, y) -> ResolutionOption(x, y, false) }
                        FilterChip(
                            selected = custom, onClick = { editingSize = true },
                            label = { Text(stringResource(R.string.home_custom)) },
                        )
                    }
                    if (custom) {
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Field(R.string.home_width, width, { width = it }, Modifier.weight(1f), KeyboardType.Number)
                            Field(R.string.home_height, height, { height = it }, Modifier.weight(1f), KeyboardType.Number)
                        }
                        if (sizeError != null) {
                            Text(
                                stringResource(sizeError), color = MaterialTheme.colorScheme.error,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                }
                Row(
                    Modifier.fillMaxWidth().toggleable(viewOnly, role = Role.Switch) { viewOnly = it }.heightIn(min = 48.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(stringResource(R.string.home_view_only), Modifier.weight(1f))
                    Switch(checked = viewOnly, onCheckedChange = null)
                }
                HorizontalDivider()
                TextButton(
                    onClick = { advanced = !advanced }, modifier = Modifier.fillMaxWidth(), enabled = optionsValid,
                ) {
                    Text(stringResource(R.string.home_advanced), Modifier.weight(1f))
                    Icon(if (advanced) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore, null)
                }
                if (advanced) {
                    Field(
                        R.string.home_port, portText, { portText = it }, type = KeyboardType.Number,
                        error = if (port == null) stringResource(R.string.home_range, "1–65535") else null,
                    )
                    Text(
                        stringResource(R.string.home_default),
                        color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium,
                    )
                    Field(
                        R.string.home_bitrate, rateText, { rateText = it }, type = KeyboardType.Decimal,
                        error = if (rate == null) stringResource(R.string.home_range, "0.5–500") else null,
                    )
                    Field(
                        R.string.home_fps, fpsText, { fpsText = it }, type = KeyboardType.Number,
                        error = if (fps == null) stringResource(R.string.home_range, "1–240") else null,
                    )
                }
                Button(
                    onClick = { submit(true) }, enabled = valid,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) { Text(stringResource(R.string.home_save_connect)) }
            }
        }
    }
}

@Composable
private fun Field(
    label: Int, value: String, change: (String) -> Unit,
    modifier: Modifier = Modifier, type: KeyboardType = KeyboardType.Text,
    placeholder: String? = null, error: String? = null, next: Boolean = false,
) {
    OutlinedTextField(
        value, change, modifier.fillMaxWidth(), singleLine = true,
        label = { Text(stringResource(label)) },
        placeholder = if (placeholder != null) {{ Text(placeholder) }} else null,
        isError = error != null,
        supportingText = if (error != null) {{ Text(error) }} else null,
        keyboardOptions = KeyboardOptions(keyboardType = type, imeAction = if (next) ImeAction.Next else ImeAction.Done),
        shape = MaterialTheme.shapes.medium,
    )
}
