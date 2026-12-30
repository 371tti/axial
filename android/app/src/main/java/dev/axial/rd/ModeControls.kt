package dev.axial.rd

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

internal enum class InputMode { TOUCHPAD, VIEWPORT, WINDOW }

@Composable
internal fun ModeControls(mode: InputMode, select: (InputMode) -> Unit, modifier: Modifier) {
    var hint by remember(mode) { mutableStateOf(mode != InputMode.TOUCHPAD) }
    LaunchedEffect(mode) {
        if (hint) {
            delay(3000)
            hint = false
        }
    }
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (hint) {
            Surface(shape = CircleShape, color = Color(0xB818202C), contentColor = Color.White) {
                Text(
                    stringResource(if (mode == InputMode.WINDOW) R.string.viewer_window_hint else R.string.viewer_camera_hint),
                    Modifier.padding(horizontal = 14.dp, vertical = 6.dp),
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        Row(
            Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            ModeButton("Viewport", mode == InputMode.VIEWPORT) {
                select(if (it) InputMode.VIEWPORT else InputMode.TOUCHPAD)
            }
            ModeButton("Window", mode == InputMode.WINDOW) {
                select(if (it) InputMode.WINDOW else InputMode.TOUCHPAD)
            }
        }
    }
}

@Composable
private fun ModeButton(label: String, checked: Boolean, select: (Boolean) -> Unit) {
    Surface(
        shape = CircleShape,
        color = if (checked) Color(0xD000599B) else Color(0xB818202C),
        contentColor = Color.White,
    ) {
        Row(
            Modifier.toggleable(checked, role = Role.Checkbox, onValueChange = select)
                .heightIn(min = 48.dp).padding(horizontal = 14.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Checkbox(
                checked, onCheckedChange = null,
                colors = CheckboxDefaults.colors(
                    checkedColor = Color.White, uncheckedColor = Color.White, checkmarkColor = Color(0xff005da8),
                ),
            )
            Text(label, style = MaterialTheme.typography.labelLarge)
        }
    }
}
