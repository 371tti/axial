package dev.axial.rd

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.unit.dp

@Composable
fun AxialTheme(content: @Composable () -> Unit) {
    val colors = if (isSystemInDarkTheme()) {
        darkColorScheme(
            primary = Color(0xff9ccdff), onPrimary = Color(0xff003256),
            primaryContainer = Color(0xff00497b), onPrimaryContainer = Color(0xffd1e6ff),
            secondary = Color(0xffa6cce2), secondaryContainer = Color(0xff284b60),
            onSecondaryContainer = Color(0xffd4edff),
            background = Color(0xff0f141a), surface = Color(0xff0f141a),
            surfaceContainerLow = Color(0xff171e26), surfaceContainer = Color(0xff1d252e),
            surfaceContainerHigh = Color(0xff26313d), surfaceVariant = Color(0xff384553),
            onSurfaceVariant = Color(0xffbecbd8), outline = Color(0xff8995a2),
            outlineVariant = Color(0xff3e4953),
        )
    } else {
        lightColorScheme(
            primary = Color(0xff005da8), onPrimary = Color.White,
            primaryContainer = Color(0xffd5e8ff), onPrimaryContainer = Color(0xff00375f),
            secondary = Color(0xff3e647c), secondaryContainer = Color(0xffdcecf9),
            onSecondaryContainer = Color(0xff133c55),
            background = Color(0xfff5f8fd), surface = Color(0xfff5f8fd),
            surfaceContainerLow = Color.White, surfaceContainer = Color(0xffecf2fa),
            surfaceContainerHigh = Color(0xffe3ecf7), surfaceVariant = Color(0xffdfe9f4),
            onSurfaceVariant = Color(0xff48596b), outline = Color(0xff708194),
            outlineVariant = Color(0xffc1cedc),
        )
    }
    MaterialTheme(colorScheme = colors, content = content)
}

// A shared landscape runs across both displays in the welcome illustration.
private fun DrawScope.landscape(w: Float, h: Float, dusk: Boolean) {
    clipRect(0f, 0f, w, h) {
        val sky = if (dusk) listOf(Color(0xff503ca4), Color(0xffea96ac))
                  else listOf(Color(0xff0061b3), Color(0xff56dedb))
        drawRect(Brush.linearGradient(sky, Offset.Zero, Offset(w, h)), size = Size(w, h))
        drawCircle(Color(0xffffdfa0), h * 0.18f, Offset(w * 0.71f, h * 0.39f))
        val back = Path().apply {
            moveTo(0f, h * 0.42f)
            cubicTo(w * 0.28f, h * 0.04f, w * 0.4f, h * 0.94f, w, h * 0.4f)
            lineTo(w, h); lineTo(0f, h); close()
        }
        drawPath(back, if (dusk) Color(0xff854694) else Color(0xff1476b7))
        val front = Path().apply {
            moveTo(0f, h * 0.9f)
            cubicTo(w * 0.4f, h * 1.15f, w * 0.6f, h * 0.28f, w, h * 0.6f)
            lineTo(w, h); lineTo(0f, h); close()
        }
        drawPath(front, if (dusk) Color(0xff392977) else Color(0xff093d84))
    }
}

@Composable
internal fun Wallpaper(dusk: Boolean) {
    Canvas(Modifier.fillMaxWidth().height(124.dp)) { landscape(size.width, size.height, dusk) }
}

@Composable
internal fun WelcomeArt() {
    val halo = MaterialTheme.colorScheme.primaryContainer
    Canvas(Modifier.width(264.dp).aspectRatio(264f / 178f)) {
        scale(size.width / 264f, pivot = Offset.Zero) {
            val frame = Color(0xff193450)
            drawCircle(halo, 84f, Offset(132f, 87f))
            drawCircle(halo, 10f, Offset(21f, 98f))
            drawCircle(Color(0xff40bdbe), 4f, Offset(228f, 39f))
            drawRoundRect(frame, Offset(108f, 120f), Size(30f, 28f))
            drawRoundRect(frame, Offset(84f, 145f), Size(78f, 6f), CornerRadius(3f))
            drawRoundRect(frame, Offset(32f, 24f), Size(182f, 108f), CornerRadius(11f))
            translate(39f, 31f) { landscape(168f, 94f, false) }
            drawRoundRect(halo, Offset(176f, 65f), Size(64f, 96f), CornerRadius(14f))
            drawRoundRect(frame, Offset(180f, 69f), Size(56f, 88f), CornerRadius(11f))
            translate(185f, 75f) { landscape(46f, 74f, false) }
            drawRoundRect(Color.White, Offset(199f, 151f), Size(18f, 2f), CornerRadius(1f))
            // Four-way arrow from images/axial.svg.
            translate(111f, 78f) {
                var dir = Offset(1f, 0f)
                repeat(4) {
                    val cross = Offset(-dir.y, dir.x)
                    drawLine(Color.White, Offset.Zero, dir * 22f, 3.5f)
                    drawLine(Color.White, dir * 23f, dir * 13f + cross * 10f, 3.5f)
                    drawLine(Color.White, dir * 23f, dir * 13f - cross * 10f, 3.5f)
                    dir = cross
                }
            }
        }
    }
}
