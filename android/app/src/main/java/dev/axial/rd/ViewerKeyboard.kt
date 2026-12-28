package dev.axial.rd

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Backspace
import androidx.compose.material.icons.automirrored.rounded.KeyboardReturn
import androidx.compose.material.icons.rounded.KeyboardCapslock
import androidx.compose.material.icons.rounded.KeyboardHide
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// These rows follow the physical key positions in the Linux input event map.
// Keeping the keyboard in the app also makes shortcuts available without an IME.
private val letters = listOf(
    16 to "qwertyuiop",
    30 to "asdfghjkl",
    44 to "zxcvbnm",
)
private val digits = listOf(
    2 to "1234567890",
    12 to "-=", 26 to "[]", 39 to ";'`", 43 to "\\",
)
private val shortcuts = listOf(
    1 to "Esc", 15 to "Tab", 29 to "Ctrl", 56 to "Alt", 125 to "Super",
    105 to "←", 103 to "↑", 108 to "↓", 106 to "→",
    111 to "Del", 102 to "Home", 107 to "End", 104 to "PgUp", 109 to "PgDn",
) + (1..12).map { (if (it <= 10) 58 + it else 76 + it) to "F$it" }

@Composable
internal fun ViewerKeyboard(remote: RemoteInput, hide: () -> Unit) {
    var numbers by remember { mutableStateOf(false) }
    val shifted = 42 in remote.latched
    val gap = Arrangement.spacedBy(3.dp)
    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        BoxWithConstraints(
            Modifier.fillMaxWidth().windowInsetsPadding(
                WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom),
            ).padding(horizontal = 4.dp, vertical = 5.dp),
            contentAlignment = Alignment.Center,
        ) {
            val row = Modifier.fillMaxWidth().height(minOf(50.dp, maxHeight * .108f))
            Column(Modifier.widthIn(max = 780.dp), verticalArrangement = gap) {
                Row(row.horizontalScroll(rememberScrollState()), horizontalArrangement = gap) {
                    for ((code, text) in shortcuts) {
                        val latch = code == 29 || code == 56 || code == 125
                        Cap(
                            text, Modifier.widthIn(min = 42.dp), active = code in remote.latched, utility = true,
                        ) {
                            if (latch) remote.toggle(code) else remote.tap(code)
                        }
                    }
                }
                Row(row, horizontalArrangement = gap) {
                    Keys(if (numbers) digits.first() else letters[0], shifted, remote)
                }
                Row(row.padding(horizontal = 10.dp), horizontalArrangement = gap) {
                    if (numbers) {
                        for (group in digits.drop(1)) Keys(group, shifted, remote)
                    } else {
                        Keys(letters[1], shifted, remote)
                    }
                }
                Row(row, horizontalArrangement = gap) {
                    Cap(
                        stringResource(R.string.viewer_shift), Modifier.weight(1.5f),
                        Icons.Rounded.KeyboardCapslock, active = shifted, utility = true,
                    ) { remote.toggle(42) }
                    if (numbers) {
                        for (i in 0..3) {
                            Cap("!@#$"[i].toString(), Modifier.weight(1f)) {
                                if (!shifted) remote.toggle(42)
                                remote.tap(2 + i)
                            }
                        }
                        Keys(51 to ",./", shifted, remote)
                    } else {
                        Keys(letters[2], shifted, remote)
                    }
                    Cap(
                        stringResource(R.string.viewer_delete), Modifier.weight(1.5f),
                        Icons.AutoMirrored.Rounded.Backspace, utility = true,
                    ) { remote.tap(14) }
                }
                Row(row, horizontalArrangement = gap) {
                    Cap(if (numbers) "ABC" else "123", Modifier.weight(1.4f), utility = true) { numbers = !numbers }
                    Cap(stringResource(R.string.viewer_ime), Modifier.weight(1.4f), utility = true) { remote.tap(41) }
                    Keys(51 to ",", shifted, remote)
                    Cap(stringResource(R.string.viewer_space), Modifier.weight(3f)) { remote.tap(57) }
                    Keys(52 to ".", shifted, remote)
                    Cap(
                        stringResource(R.string.viewer_enter), Modifier.weight(1.5f),
                        Icons.AutoMirrored.Rounded.KeyboardReturn, utility = true,
                    ) { remote.tap(28) }
                    Cap(
                        stringResource(R.string.viewer_hide_keyboard), Modifier.weight(1.2f),
                        Icons.Rounded.KeyboardHide, utility = true, click = hide,
                    )
                }
            }
        }
    }
}

@Composable
private fun RowScope.Keys(group: Pair<Int, String>, shifted: Boolean, remote: RemoteInput) {
    val (first, row) = group
    row.forEachIndexed { index, character ->
        val label = if (!shifted) character else when (val i = "1234567890-=[];'\u0060\\,./".indexOf(character)) {
            -1 -> character.uppercaseChar()
            else -> "!@#$%^&*()_+{}:\"~|<>?"[i]
        }
        Cap(label.toString(), Modifier.weight(1f)) { remote.tap(first + index) }
    }
}

@Composable
private fun Cap(
    label: String,
    modifier: Modifier,
    icon: ImageVector? = null,
    active: Boolean = false,
    utility: Boolean = false,
    click: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val view = LocalView.current
    Surface(
        onClick = {
            view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
            click()
        },
        color = when {
            active -> colors.primary
            utility -> colors.secondaryContainer
            else -> colors.surface
        },
        modifier = modifier.fillMaxHeight().semantics { if (active) selected = true },
        shape = RoundedCornerShape(9.dp),
    ) {
        Box(Modifier.padding(horizontal = 3.dp), contentAlignment = Alignment.Center) {
            if (icon == null) {
                Text(label, fontSize = if (label.length > 1) 13.sp else 18.sp, maxLines = 1)
            } else {
                Icon(icon, label)
            }
        }
    }
}
