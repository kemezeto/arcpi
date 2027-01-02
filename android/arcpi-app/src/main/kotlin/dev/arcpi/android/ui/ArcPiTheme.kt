package dev.arcpi.android.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

@Immutable
data class ArcPiPalette(
    val bg: Color,
    val surface: Color,
    val overlay: Color,
    val line: Color,
    val accent: Color,
    val onAccent: Color,
    val ok: Color,
    val onOk: Color,
    val warn: Color,
    val err: Color,
    val text: Color,
    val muted: Color,
)

private val DarkPalette = ArcPiPalette(
    bg = Color(0xFF101012),
    surface = Color(0xFF18191B),
    overlay = Color(0xFF222326),
    line = Color(0x1FFFFFFF),
    accent = Color(0xFFFB923C),
    onAccent = Color(0xFF141416),
    ok = Color(0xFF34D399),
    onOk = Color(0xFF062018),
    warn = Color(0xFFFBBF24),
    err = Color(0xFFF87171),
    text = Color(0xFFF4F4F5),
    muted = Color(0xFFA1A1AA),
)

private val LightPalette = ArcPiPalette(
    bg = Color(0xFFF6F6F4),
    surface = Color(0xFFFFFFFF),
    overlay = Color(0xFFECECE8),
    line = Color(0x1A18181B),
    accent = Color(0xFFEA580C),
    onAccent = Color(0xFFFFFFFF),
    ok = Color(0xFF059669),
    onOk = Color(0xFFFFFFFF),
    warn = Color(0xFFD97706),
    err = Color(0xFFDC2626),
    text = Color(0xFF18181B),
    muted = Color(0xFF52525B),
)

val LocalArcPiPalette = staticCompositionLocalOf { DarkPalette }

@Composable
fun ArcPiTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit,
) {
    val palette = if (darkTheme) DarkPalette else LightPalette
    val colorScheme = if (darkTheme) {
        darkColorScheme(
            primary = palette.accent,
            onPrimary = palette.onAccent,
            background = palette.bg,
            onBackground = palette.text,
            surface = palette.surface,
            onSurface = palette.text,
            surfaceVariant = palette.overlay,
            outline = palette.line,
            error = palette.err,
        )
    } else {
        lightColorScheme(
            primary = palette.accent,
            onPrimary = palette.onAccent,
            background = palette.bg,
            onBackground = palette.text,
            surface = palette.surface,
            onSurface = palette.text,
            surfaceVariant = palette.overlay,
            outline = palette.line,
            error = palette.err,
        )
    }
    CompositionLocalProvider(LocalArcPiPalette provides palette) {
        MaterialTheme(colorScheme = colorScheme, content = content)
    }
}

internal fun statusText(status: String): String = when (status) {
    "idle" -> "空闲"
    "running" -> "运行中"
    "waiting_approval" -> "待审批"
    "done" -> "已完成"
    "error" -> "异常"
    else -> status
}

internal fun formatBytes(bytes: Long): String = when {
    bytes < 1024 -> "${bytes} B"
    bytes < 1024 * 1024 -> String.format("%.1f KB", bytes / 1024.0)
    else -> String.format("%.1f MB", bytes / (1024.0 * 1024.0))
}
