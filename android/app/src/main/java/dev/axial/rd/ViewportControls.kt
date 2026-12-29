package dev.axial.rd

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

@Composable
internal fun ViewportControls(
    checked: Boolean, toggle: () -> Unit, remote: RemoteInput, modifier: Modifier,
) {
    val background = Color(0xB818202C)
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (checked) {
            Surface(shape = CircleShape, color = background, contentColor = Color.White) {
                Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp)) {
                    CameraButton(Icons.AutoMirrored.Rounded.KeyboardArrowLeft, R.string.viewer_left) { remote.pan(-1, 0) }
                    CameraButton(Icons.Rounded.KeyboardArrowUp, R.string.viewer_up) { remote.pan(0, 1) }
                    CameraButton(Icons.Rounded.KeyboardArrowDown, R.string.viewer_down) { remote.pan(0, -1) }
                    CameraButton(Icons.AutoMirrored.Rounded.KeyboardArrowRight, R.string.viewer_right) { remote.pan(1, 0) }
                    CameraButton(Icons.Rounded.Remove, R.string.viewer_zoom_out) { remote.zoom(.8) }
                    CameraButton(Icons.Rounded.Add, R.string.viewer_zoom_in) { remote.zoom(1.25) }
                    CameraButton(Icons.Rounded.CenterFocusStrong, R.string.viewer_home) { remote.home() }
                }
            }
        }
        Surface(shape = CircleShape, color = if (checked) Color(0xD000599B) else background, contentColor = Color.White) {
            Row(
                Modifier.toggleable(checked, role = Role.Checkbox) { toggle() }
                    .heightIn(min = 48.dp).padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Checkbox(
                    checked, onCheckedChange = null,
                    colors = CheckboxDefaults.colors(checkedColor = Color.White, uncheckedColor = Color.White,
                        checkmarkColor = Color(0xff005da8)),
                )
                Text("Viewport", style = MaterialTheme.typography.labelLarge)
            }
        }
    }
}

@Composable
private fun CameraButton(icon: ImageVector, label: Int, action: () -> Unit) {
    IconButton(onClick = action) { Icon(icon, stringResource(label)) }
}
