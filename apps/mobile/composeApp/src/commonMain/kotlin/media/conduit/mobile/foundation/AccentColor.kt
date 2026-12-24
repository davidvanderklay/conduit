package media.conduit.mobile.foundation

import androidx.compose.ui.graphics.Color

/** The color of buttons, progress, and highlights. Every one is readable on black and under [Color.Black] text. */
enum class AccentColor(
    val label: String,
    val color: Color,
    internal val soft: Color,
    internal val container: Color,
    internal val onContainer: Color,
    internal val softContainer: Color = container,
) {
    Amber("Amber", Color(0xFFFBBF24), Color(0xFFFCD34D), Color(0xFF422006), Color(0xFFFDE68A), Color(0xFF3D2B05)),
    Blue("Blue", Color(0xFF51A2FF), Color(0xFF8EC5FF), Color(0xFF162456), Color(0xFFBEDBFF)),
    Purple("Purple", Color(0xFFA684FF), Color(0xFFC4B4FF), Color(0xFF2F0D68), Color(0xFFDDD6FF)),
    Pink("Pink", Color(0xFFFB64B6), Color(0xFFFDA5D5), Color(0xFF510424), Color(0xFFFCCEE8)),
    Green("Green", Color(0xFF05DF72), Color(0xFF7BF1A8), Color(0xFF032E15), Color(0xFFB9F8CF)),
}
