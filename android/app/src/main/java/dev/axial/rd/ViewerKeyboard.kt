package dev.axial.rd

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.KeyboardHide
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView

private val extraKeys = listOf(
    42 to "Shift", 15 to "Tab", 1 to "Esc", 125 to "Super",
    105 to "←", 103 to "↑", 108 to "↓", 106 to "→", 111 to "Del", 110 to "Ins",
    102 to "Home", 107 to "End", 104 to "PgUp", 109 to "PgDn",
)
private val functionKeys = (1..12).map { (if (it <= 10) 58 + it else 76 + it) to "F$it" }

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ViewerKeyboard(
    remote: RemoteInput, commit: (String) -> Unit, preview: (String) -> Unit, hide: () -> Unit,
) {
    val send by rememberUpdatedState(commit)
    var functions by remember { mutableStateOf(false) }
    // A physical keyboard may suppress the software keyboard entirely.
    // Dismiss the row only after an IME that was visible has actually closed.
    val visible = WindowInsets.isImeVisible
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(visible) {
        if (visible) shown = true else if (shown) hide()
    }

    val view = LocalView.current
    val title = stringResource(R.string.ime_shortcuts)
    val colors = MaterialTheme.colorScheme
    @Composable
    fun Key(label: String, selected: Boolean? = null, action: () -> Unit) {
        Surface(
            onClick = {
                view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                action()
            },
            modifier = Modifier.height(40.dp).widthIn(min = 46.dp)
                .semantics { if (selected != null) this.selected = selected },
            color = when (selected) {
                true -> colors.primary
                false -> colors.secondaryContainer
                null -> colors.surface
            },
            shape = RoundedCornerShape(12.dp),
        ) {
            Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.Center) {
                Text(label, style = MaterialTheme.typography.labelLarge, maxLines = 1)
            }
        }
    }

    Surface(color = colors.surfaceContainerHigh) {
        Box(Modifier.fillMaxWidth().windowInsetsPadding(
            WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom),
        )) {
            AndroidView(
                factory = { ViewerIme(it, remote, { text -> send(text) }, preview) },
                modifier = Modifier.size(1.dp),
            )
            Row(
                Modifier.semantics { paneTitle = title }.padding(start = 4.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Key("Ctrl", 29 in remote.latched) { remote.toggle(29) }
                Key("Alt", 56 in remote.latched) { remote.toggle(56) }
                key(functions) {
                    Row(
                        Modifier.weight(1f).horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        val keys = if (functions) functionKeys else extraKeys + (41 to stringResource(R.string.ime_remote_toggle))
                        for ((code, label) in keys) {
                            if (code == 42 || code == 125) {
                                Key(label, code in remote.latched) { remote.toggle(code) }
                            } else {
                                Key(label) { remote.tap(code) }
                            }
                        }
                    }
                }
                Key("Fn", functions) { functions = !functions }
                IconButton(onClick = hide) {
                    Icon(Icons.Rounded.KeyboardHide, stringResource(R.string.viewer_hide_keyboard))
                }
            }
        }
    }
}
