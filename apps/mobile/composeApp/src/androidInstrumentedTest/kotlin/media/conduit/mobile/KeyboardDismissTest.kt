package media.conduit.mobile

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class KeyboardDismissTest {
    @get:Rule val compose = createComposeRule()
    private var clicks by mutableStateOf(0)
    private var dialog by mutableStateOf(false)

    @Before
    fun content() = compose.setContent {
        Column(Modifier.fillMaxSize().dismissKeyboardOnOutsideTouch()) {
            BasicTextField("first", {}, Modifier.height(56.dp).testTag("first"))
            BasicTextField("second", {}, Modifier.height(56.dp).testTag("second"))
            Text("Button", Modifier.height(56.dp).clickable { clicks++ })
            LazyColumn(Modifier.weight(1f).testTag("list")) {
                items(100) { Text("Row $it", Modifier.height(56.dp)) }
            }
        }
        if (dialog) AlertDialog(
            onDismissRequest = {},
            modifier = Modifier.dismissKeyboardOnOutsideTouch(),
            title = { Text("Dialog title") },
            text = { BasicTextField("inside", {}, Modifier.testTag("inside")) },
            confirmButton = {},
        )
    }

    @Test
    fun tappingAButtonClearsFocusAndStillClicks() {
        compose.onNodeWithTag("first").performClick().assertIsFocused()
        compose.onNodeWithText("Button").performClick()
        compose.onNodeWithTag("first").assertIsNotFocused()
        compose.runOnIdle { assertEquals(1, clicks) }
    }

    @Test
    fun scrollingAListClearsFocus() {
        compose.onNodeWithTag("first").performClick().assertIsFocused()
        compose.onNodeWithTag("list").performTouchInput { swipeUp() }
        compose.onNodeWithTag("first").assertIsNotFocused()
    }

    @Test
    fun touchesOnFieldsKeepFocus() {
        compose.onNodeWithTag("first").performClick().assertIsFocused()
        compose.onNodeWithTag("first").performTouchInput { longClick() }
        compose.onNodeWithTag("first").assertIsFocused()
        // Clearing on touch down would close the keyboard before the second field reopens it.
        compose.onNodeWithTag("second").performTouchInput { down(center) }
        compose.onNodeWithTag("first").assertIsFocused()
        compose.onNodeWithTag("second").performTouchInput { up() }
        compose.onNodeWithTag("second").assertIsFocused()
    }

    @Test
    fun dialogsClearTheirOwnFocus() {
        compose.runOnIdle { dialog = true }
        compose.onNodeWithTag("inside").performClick().assertIsFocused()
        compose.onNodeWithText("Dialog title").performTouchInput { down(center); up() }
        compose.onNodeWithTag("inside").assertIsNotFocused()
    }
}
