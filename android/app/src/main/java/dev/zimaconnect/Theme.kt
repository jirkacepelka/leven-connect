package dev.zimaconnect

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.shape.RoundedCornerShape

var appearance by androidx.compose.runtime.mutableStateOf("System")
val Accent = Color(0xFF128A57)
val Ok = Color(0xFF23A566)
val Warn = Color(0xFFC93F33)

private val Light = lightColorScheme(
    primary = Color(0xFF0F7A4D), onPrimary = Color.White,
    secondary = Color(0xFF075A38), secondaryContainer = Color(0xFFA9DCC1),
    onSecondaryContainer = Color(0xFF075A38), primaryContainer = Color(0xFFA9DCC1),
    onPrimaryContainer = Color(0xFF075A38), background = Color(0xFFFAFBFB),
    onBackground = Color(0xFF141A18), surface = Color.White,
    onSurface = Color(0xFF141A18), surfaceVariant = Color(0xFFEEF2F0),
    onSurfaceVariant = Color(0xFF414A47), outlineVariant = Color(0x1C0F1F1A),
    error = Color(0xFF8E2018),
)

private val Dark = darkColorScheme(
    primary = Color(0xFF9CF5C4), onPrimary = Color(0xFF161A19),
    secondary = Color(0xFF9CF5C4), secondaryContainer = Color(0xFF19764A),
    onSecondaryContainer = Color.White, primaryContainer = Color(0xFF19764A),
    onPrimaryContainer = Color.White, background = Color(0xFF161A19),
    onBackground = Color(0xFFF6F8F7), surface = Color(0xFF262D2B),
    onSurface = Color(0xFFF6F8F7), surfaceVariant = Color(0xFF1F2523),
    onSurfaceVariant = Color(0xFFD2DAD7), outlineVariant = Color(0x1FFFFFFF),
    error = Color(0xFFFFE0DC),
)

val Sora = FontFamily(
    Font(R.font.sora_400, FontWeight.Normal),
    Font(R.font.sora_500, FontWeight.Medium),
)

private val Type = Typography(
    titleLarge = TextStyle(fontFamily = Sora, fontSize = 18.sp, fontWeight = FontWeight.Medium, letterSpacing = (-0.2).sp),
    titleMedium = TextStyle(fontFamily = Sora, fontSize = 14.sp, fontWeight = FontWeight.Medium),
    titleSmall = TextStyle(fontFamily = Sora, fontSize = 14.sp, fontWeight = FontWeight.Medium),
    bodyLarge = TextStyle(fontFamily = Sora, fontSize = 15.sp),
    bodyMedium = TextStyle(fontFamily = Sora, fontSize = 14.sp),
    bodySmall = TextStyle(fontFamily = Sora, fontSize = 13.sp),
    labelLarge = TextStyle(fontFamily = Sora, fontSize = 14.sp, fontWeight = FontWeight.Medium),
    labelMedium = TextStyle(fontFamily = Sora, fontSize = 12.sp, fontWeight = FontWeight.Medium),
)

private val Round = Shapes(
    small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(8.dp),
    large = RoundedCornerShape(8.dp),
    extraSmall = RoundedCornerShape(8.dp),
    extraLarge = RoundedCornerShape(8.dp),
)

@Composable
fun ZimaTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = if (appearance == "Dark" || (appearance == "System" && isSystemInDarkTheme())) Dark else Light,
        typography = Type,
        shapes = Round,
        content = content,
    )
}
