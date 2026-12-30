package dev.axial.rd

import android.view.Surface as VideoSurface
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.HelpOutline
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView

@Composable
fun Viewer(
    name: String,
    width: Int,
    height: Int,
    viewOnly: Boolean,
    onSurface: (VideoSurface?) -> Unit,
    input: (Int, Double, Double, Double) -> Unit,
    commit: (String) -> Unit,
    disconnect: () -> Unit,
) {
    val send by rememberUpdatedState(input)
    val surface by rememberUpdatedState(onSurface)
    val remote = remember(viewOnly) {
        if (viewOnly) null else RemoteInput { type, a, b, factor -> send(type, a, b, factor) }
    }
    val focus = remember { FocusRequester() }
    var display by remember { mutableStateOf<DesktopView?>(null) }
    var zoomed by remember { mutableStateOf(false) }
    var preedit by remember { mutableStateOf("") }
    var menu by remember { mutableStateOf(false) }
    var keyboard by remember { mutableStateOf(false) }
    var mode by remember { mutableStateOf(InputMode.TOUCHPAD) }
    val dock = rememberDock(width, height)

    fun closeKeyboard() {
        remote?.clearModifiers()
        preedit = ""
        keyboard = false
    }

    BackHandler(enabled = keyboard || mode != InputMode.TOUCHPAD) {
        if (keyboard) closeKeyboard() else mode = InputMode.TOUCHPAD
    }
    Column(
        Modifier.fillMaxSize().background(Color.Black).imePadding()
            .onPreviewKeyEvent { remote?.hardware(it.nativeKeyEvent) == true }
            .focusRequester(focus).focusable(),
    ) {
        Box(Modifier.weight(1f)) {
            AndroidView(
                factory = { context ->
                    DesktopView(context, width, height, remote, { surface(it) }, { zoomed = it })
                        .also { display = it }
                },
                modifier = Modifier.fillMaxSize(),
                update = { it.mode = if (keyboard) InputMode.TOUCHPAD else mode },
            )
            if (!keyboard) {
                ModeControls(
                    dock, viewOnly, mode, select = { mode = it },
                    keyboard = { keyboard = true }, menu = { menu = true },
                )
            } else if (preedit.isNotEmpty()) {
                Surface(
                    Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(6.dp),
                    shape = MaterialTheme.shapes.medium, color = MaterialTheme.colorScheme.surfaceContainerHigh,
                ) {
                    Row(Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(stringResource(R.string.ime_preedit), color = MaterialTheme.colorScheme.primary,
                            style = MaterialTheme.typography.labelMedium)
                        Text(preedit, maxLines = 1, overflow = TextOverflow.StartEllipsis)
                    }
                }
            }
        }
        if (remote != null && keyboard) ViewerKeyboard(remote, commit, { preedit = it }, ::closeKeyboard)
    }
    LaunchedEffect(keyboard) { if (!keyboard) focus.requestFocus() }

    if (menu) {
        SessionMenu(
            name, width, height, viewOnly, mode, zoomed,
            fit = { display?.fit() }, home = { display?.home() }, dock = dock,
            disconnect = disconnect, dismiss = { menu = false },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SessionMenu(
    name: String, width: Int, height: Int, viewOnly: Boolean, mode: InputMode, zoomed: Boolean,
    fit: () -> Unit, home: () -> Unit, dock: Dock, disconnect: () -> Unit, dismiss: () -> Unit,
) {
    var help by remember { mutableStateOf(false) }
    val colors = MaterialTheme.colorScheme
    val modeLabel = when {
        viewOnly -> stringResource(R.string.viewer_view_only)
        mode == InputMode.TOUCHPAD -> stringResource(R.string.viewer_interactive)
        else -> mode.label
    }
    ModalBottomSheet(
        onDismissRequest = dismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = colors.surface,
    ) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 12.dp)) {
            Row(Modifier.padding(start = 12.dp, bottom = 14.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(name, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("$width × $height  ·  AV1  ·  $modeLabel",
                        style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
                }
                IconButton(onClick = dismiss) { Icon(Icons.Rounded.Close, stringResource(R.string.home_close)) }
            }
            Surface(shape = MaterialTheme.shapes.extraLarge, color = colors.surfaceContainer) {
                Column {
                    if (zoomed) {
                        MenuAction(Icons.Rounded.FitScreen, R.string.viewer_fit) { dismiss(); fit() }
                    }
                    if (mode == InputMode.VIEWPORT) {
                        MenuAction(Icons.Rounded.CenterFocusStrong, R.string.viewer_home) { dismiss(); home() }
                    }
                    if (dock.canTurn) {
                        MenuAction(Icons.Rounded.ScreenRotation,
                            if (dock.vertical) R.string.viewer_horizontal else R.string.viewer_vertical) {
                            dismiss()
                            dock.turn()
                        }
                    }
                    MenuAction(Icons.Rounded.DragIndicator, R.string.viewer_reset_bar, R.string.viewer_drag) {
                        dismiss()
                        dock.reset()
                    }
                    MenuAction(Icons.AutoMirrored.Rounded.HelpOutline, R.string.viewer_help, expanded = help) {
                        help = !help
                    }
                    if (help) {
                        Column(Modifier.padding(horizontal = 18.dp).padding(bottom = 16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            if (!viewOnly) {
                                Text(stringResource(R.string.viewer_gestures))
                                Text(stringResource(R.string.viewer_camera_help))
                                Text(stringResource(R.string.viewer_window_help))
                                Text(stringResource(R.string.viewer_shortcuts))
                            }
                            Text(stringResource(R.string.viewer_zoom))
                        }
                    }
                }
            }
            TextButton(
                onClick = { dismiss(); disconnect() },
                colors = ButtonDefaults.textButtonColors(contentColor = colors.error),
                modifier = Modifier.fillMaxWidth().padding(top = 8.dp).heightIn(min = 48.dp),
            ) {
                Icon(Icons.Rounded.PowerSettingsNew, null, Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text(stringResource(R.string.viewer_disconnect))
            }
        }
    }
}

@Composable
private fun MenuAction(
    icon: ImageVector, label: Int, detail: Int? = null, expanded: Boolean? = null, action: () -> Unit,
) {
    Surface(onClick = action, color = Color.Transparent) {
        Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(16.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
            Column(Modifier.weight(1f)) {
                Text(stringResource(label), style = MaterialTheme.typography.titleMedium)
                if (detail != null) Text(stringResource(detail), style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (expanded != null) Icon(if (expanded) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore, null)
        }
    }
}
