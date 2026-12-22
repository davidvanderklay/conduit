package media.conduit.mobile

import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf

/**
 * False for screens the full-screen player covers. They stay composed, and one opened after the
 * player would otherwise receive Back before it.
 */
internal val LocalPlatformBackEnabled = compositionLocalOf { true }

/** Handles Back while [enabled] and while the full-screen player does not cover the caller. */
@Composable
expect fun PlatformBackHandler(
    enabled: Boolean = true,
    onBack: () -> Unit,
    onBackCancelled: (() -> Unit)? = null,
    interactiveBack: Boolean = false,
)

expect val platformBackIncludesFullscreenPlayer: Boolean
