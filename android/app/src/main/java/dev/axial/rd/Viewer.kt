package dev.axial.rd

import android.view.Surface as VideoSurface
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CenterFocusStrong
import androidx.compose.material.icons.rounded.DragHandle
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.FitScreen
import androidx.compose.material.icons.automirrored.rounded.HelpOutline
import androidx.compose.material.icons.rounded.Keyboard
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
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
    var expanded by remember { mutableStateOf(true) }
    var help by remember { mutableStateOf(false) }
    var keyboard by remember { mutableStateOf(false) }
    var mode by remember { mutableStateOf(InputMode.TOUCHPAD) }

    fun closeKeyboard() {
        remote?.clearModifiers()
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
                update = { it.mode = mode },
            )

            if (remote != null && !keyboard) {
                ModeControls(
                    mode, { mode = it },
                    Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(bottom = 10.dp),
                )
            }

            if (!keyboard) Box(Modifier.align(Alignment.TopCenter).safeDrawingPadding().padding(top = 6.dp)) {
                if (!expanded) {
                    IconButton(onClick = { expanded = true }) {
                        Surface(shape = CircleShape, color = Color.Black.copy(alpha = .7f)) {
                            Icon(
                                Icons.Rounded.DragHandle, stringResource(R.string.viewer_expand),
                                Modifier.size(44.dp, 26.dp), tint = Color.White,
                            )
                        }
                    }
                } else {
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerHigh.copy(alpha = .96f),
                        contentColor = MaterialTheme.colorScheme.onSurface,
                        shape = CircleShape, shadowElevation = 4.dp,
                    ) {
                        Row(Modifier.padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
                            IconButton(onClick = { expanded = false }) {
                                Icon(Icons.Rounded.ExpandLess, stringResource(R.string.viewer_collapse))
                            }
                            if (remote != null) {
                                FilledTonalIconButton(onClick = {
                                    mode = InputMode.TOUCHPAD
                                    keyboard = true
                                }) {
                                    Icon(Icons.Rounded.Keyboard, stringResource(R.string.viewer_keyboard))
                                }
                            } else {
                                Icon(Icons.Rounded.Visibility, stringResource(R.string.viewer_view_only))
                            }
                            if (mode == InputMode.VIEWPORT && remote != null) {
                                IconButton(onClick = { display?.home() }) {
                                    Icon(Icons.Rounded.CenterFocusStrong, stringResource(R.string.viewer_home))
                                }
                            }
                            if (zoomed) {
                                IconButton(onClick = { display?.fit() }) {
                                    Icon(Icons.Rounded.FitScreen, stringResource(R.string.viewer_fit))
                                }
                            }
                            IconButton(onClick = { help = true }) {
                                Icon(Icons.AutoMirrored.Rounded.HelpOutline, stringResource(R.string.viewer_help))
                            }
                            IconButton(onClick = disconnect) {
                                Icon(
                                    Icons.Rounded.PowerSettingsNew, stringResource(R.string.viewer_disconnect),
                                    tint = MaterialTheme.colorScheme.error,
                                )
                            }
                        }
                    }
                }
            }
        }
        if (remote != null && keyboard) {
            ViewerKeyboard(remote, commit, ::closeKeyboard)
        }
    }
    LaunchedEffect(keyboard) { if (!keyboard) focus.requestFocus() }

    if (help) {
        AlertDialog(
            onDismissRequest = { help = false },
            title = { Text(name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(14.dp)) {
                    val modeLabel = when {
                        viewOnly -> stringResource(R.string.viewer_view_only)
                        mode == InputMode.VIEWPORT -> "Viewport"
                        mode == InputMode.WINDOW -> "Window"
                        else -> stringResource(R.string.viewer_interactive)
                    }
                    Text(
                        "${width} × ${height}  ·  AV1  ·  $modeLabel",
                        color = MaterialTheme.colorScheme.primary,
                        style = MaterialTheme.typography.titleSmall,
                    )
                    if (!viewOnly) {
                        Text(stringResource(R.string.viewer_camera_help))
                        Text(stringResource(R.string.viewer_window_help))
                        Text(stringResource(R.string.viewer_gestures))
                    }
                    Text(stringResource(R.string.viewer_zoom))
                    if (!viewOnly) Text(stringResource(R.string.viewer_shortcuts))
                }
            },
            confirmButton = {
                TextButton(onClick = { help = false }) { Text(stringResource(android.R.string.ok)) }
            },
        )
    }
}
