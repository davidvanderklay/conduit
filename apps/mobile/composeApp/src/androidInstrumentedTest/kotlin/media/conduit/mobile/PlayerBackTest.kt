package media.conduit.mobile

import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class PlayerBackTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun screenOpenedUnderThePlayerIgnoresBackUntilThePlayerLeaves() {
        var playerCovers by mutableStateOf(true)
        var detailsOpen by mutableStateOf(false)
        val handled = mutableListOf<String>()
        compose.setContent {
            CompositionLocalProvider(LocalPlatformBackEnabled provides !playerCovers) {
                if (detailsOpen) PlatformBackHandler(onBack = { handled += "details" })
            }
            PlatformBackHandler(enabled = playerCovers, onBack = { handled += "player"; playerCovers = false })
        }
        // A queued or second title opens its details screen after the player registered for Back.
        compose.runOnIdle { detailsOpen = true }

        pressBack()
        pressBack()

        assertEquals(listOf("player", "details"), handled)
    }

    private fun pressBack() {
        compose.waitForIdle()
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }
}
