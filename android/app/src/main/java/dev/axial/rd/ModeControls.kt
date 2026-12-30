package dev.axial.rd

import android.content.Context
import android.content.res.Configuration
import android.content.SharedPreferences
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import kotlin.math.roundToInt

internal enum class InputMode(val label: String) { TOUCHPAD(""), VIEWPORT("Viewport"), WINDOW("Window") }

// A fraction of the available travel keeps the chosen edge reachable after
// resizing the app, changing display density or folding the controls.
internal class Dock(private val prefs: SharedPreferences, private val side: Boolean, val canTurn: Boolean) {
    private val initial = if (side) Offset(1f, .5f) else Offset(.5f, 1f)
    var vertical by mutableStateOf(prefs.getBoolean("vertical", side))
        private set
    private var saved = Offset(prefs.getFloat("x", initial.x), prefs.getFloat("y", initial.y))
    var position by mutableStateOf(saved)
        private set
    var travel = IntSize.Zero
    var collapsed by mutableStateOf(prefs.getBoolean("collapsed", false))
        private set

    fun fold() {
        collapsed = !collapsed
        prefs.edit { putBoolean("collapsed", collapsed) }
    }

    fun turn() {
        vertical = !vertical
        prefs.edit { putBoolean("vertical", vertical) }
    }

    fun drag(delta: Offset) {
        fun shift(value: Float, change: Float, space: Int) =
            if (space == 0) value else (value + change / space).coerceIn(0f, 1f)
        position = Offset(shift(position.x, delta.x, travel.width), shift(position.y, delta.y, travel.height))
    }

    fun cancel() { position = saved }

    fun save() {
        saved = position
        prefs.edit { putFloat("x", saved.x); putFloat("y", saved.y) }
    }

    fun reset() {
        vertical = side
        position = initial
        saved = initial
        prefs.edit { remove("vertical"); remove("x"); remove("y") }
    }
}

@Composable
internal fun rememberDock(width: Int, height: Int): Dock {
    val context = LocalContext.current
    val landscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    val size = LocalWindowInfo.current.containerSize
    val density = LocalDensity.current.density
    return remember(landscape, size, density, width, height) {
        // Prefer unused space alongside the fitted frame, even on a square display.
        val scale = minOf(size.width.toFloat() / width, size.height.toFloat() / height)
        val side = when {
            size.width - width * scale >= 160 * density -> true
            size.height - height * scale >= 128 * density -> false
            else -> landscape
        }
        val prefs = context.getSharedPreferences(if (landscape) "dock_wide" else "dock_tall", Context.MODE_PRIVATE)
        Dock(prefs, side, minOf(size.width, size.height) >= 300 * density)
    }
}

private val sky = Color(0xffa4d5ff)
private val ink = Color(0xff062f4e)

@Composable
internal fun ModeControls(
    dock: Dock, viewOnly: Boolean, mode: InputMode, select: (InputMode) -> Unit,
    keyboard: () -> Unit, menu: () -> Unit,
) {
    val haptic = LocalHapticFeedback.current
    val collapsed = dock.collapsed
    val active = mode != InputMode.TOUCHPAD
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().padding(8.dp)) {
        val vertical = maxHeight >= 264.dp && (dock.vertical || maxWidth < 248.dp)
        val fontScale = LocalConfiguration.current.fontScale
        val compact = vertical || maxWidth < 356.dp || fontScale > 1.1f
        val labels = (vertical || maxWidth >= 290.dp) && fontScale <= 1.2f
        Surface(
            modifier = Modifier.layout { measurable, constraints ->
                val child = measurable.measure(constraints)
                layout(constraints.maxWidth, constraints.maxHeight) {
                    val dx = constraints.maxWidth - child.width
                    val dy = constraints.maxHeight - child.height
                    dock.travel = IntSize(dx, dy)
                    child.place((dock.position.x * dx).roundToInt(), (dock.position.y * dy).roundToInt())
                }
            },
            shape = RoundedCornerShape(28.dp),
            color = if (collapsed && active) sky else Color(0xe61b2430),
            contentColor = Color.White,
            border = BorderStroke(1.dp, Color.White.copy(alpha = .18f)),
        ) {
            @Composable
            fun Buttons() {
                val grip = when {
                    !collapsed -> Icons.Rounded.DragIndicator
                    viewOnly -> Icons.Rounded.Visibility
                    mode == InputMode.VIEWPORT -> Icons.Rounded.OpenWith
                    mode == InputMode.WINDOW -> Icons.Rounded.PictureInPictureAlt
                    else -> Icons.Rounded.Tune
                }
                val description = if (collapsed) stringResource(R.string.viewer_expand)
                    else stringResource(R.string.viewer_collapse)
                IconButton(
                    onClick = dock::fold,
                    modifier = Modifier.pointerInput(dock) {
                        detectDragGestures(
                            onDragStart = { haptic.performHapticFeedback(HapticFeedbackType.LongPress) },
                            onDragEnd = dock::save, onDragCancel = dock::cancel,
                        ) { _, delta -> dock.drag(delta) }
                    },
                ) {
                    Icon(grip, if (collapsed && active) "${mode.label}. $description" else description,
                        tint = if (collapsed && active) ink else Color(0xffc8d6e4))
                }
                if (collapsed) return
                if (viewOnly) {
                    Icon(Icons.Rounded.Visibility, stringResource(R.string.viewer_view_only), Modifier.padding(12.dp))
                } else {
                    for (option in listOf(InputMode.VIEWPORT, InputMode.WINDOW)) {
                        ModeButton(option, mode == option, compact, labels) {
                            select(if (it) option else InputMode.TOUCHPAD)
                        }
                    }
                    IconButton(onClick = keyboard) {
                        Icon(Icons.Rounded.Keyboard, stringResource(R.string.viewer_keyboard))
                    }
                }
                IconButton(onClick = menu) {
                    Icon(Icons.Rounded.MoreVert, stringResource(R.string.viewer_menu))
                }
            }
            val bar = Modifier.animateContentSize().padding(4.dp)
            if (vertical) {
                Column(bar, horizontalAlignment = Alignment.CenterHorizontally) { Buttons() }
            } else {
                Row(bar, verticalAlignment = Alignment.CenterVertically) { Buttons() }
            }
        }
    }
}

@Composable
private fun ModeButton(
    mode: InputMode, checked: Boolean, compact: Boolean, labels: Boolean, select: (Boolean) -> Unit,
) {
    val label = mode.label
    val icon = when {
        !labels && mode == InputMode.VIEWPORT -> Icons.Rounded.OpenWith
        !labels -> Icons.Rounded.PictureInPictureAlt
        checked -> Icons.Rounded.CheckBox
        else -> Icons.Rounded.CheckBoxOutlineBlank
    }
    Surface(
        shape = if (compact) RoundedCornerShape(20.dp) else CircleShape,
        color = if (checked) sky else Color.Transparent,
        contentColor = if (checked) ink else Color.White,
    ) {
        val button = Modifier.toggleable(checked, role = Role.Checkbox, onValueChange = select)
        if (!labels) {
            Box(button.size(48.dp).semantics { contentDescription = label }, contentAlignment = Alignment.Center) {
                Icon(icon, null)
            }
        } else if (compact) {
            Column(button.size(64.dp, 56.dp), horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center) {
                Icon(icon, null, Modifier.size(20.dp))
                Text(label, style = MaterialTheme.typography.labelSmall, maxLines = 1)
            }
        } else {
            Row(button.height(48.dp).padding(horizontal = 9.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                Icon(icon, null, Modifier.size(20.dp))
                Text(label, style = MaterialTheme.typography.labelMedium, maxLines = 1)
            }
        }
    }
}
