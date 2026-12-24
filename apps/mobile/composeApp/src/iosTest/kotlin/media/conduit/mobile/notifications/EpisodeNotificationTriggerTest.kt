package media.conduit.mobile.notifications

import platform.Foundation.timeIntervalSince1970
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.time.Clock
import kotlin.time.Duration.Companion.days

class EpisodeNotificationTriggerTest {
    @Test
    fun firesAtTheClockTimeOfTheDevice() {
        val second = 1_000L
        val due = (Clock.System.now() + 40.days).toEpochMilliseconds() / second * second

        val fires = trigger(clockTime(due)).nextTriggerDate()

        assertEquals(due, fires?.timeIntervalSince1970?.times(1_000)?.toLong())
    }

    @Test
    fun carriesWhatATapOpens() {
        val tap = EpisodeNotificationTap("p1", "series", "tt1", "tt1:1:2")
        val request = EpisodeNotification("id", 0, "New episode of Show", "S1E2", tap).request()

        assertEquals("id", request.identifier)
        assertEquals("New episode of Show", request.content.title)
        EpisodeNotificationTaps.capture(request.content.userInfo["tap"] as? String)
        assertEquals(tap, EpisodeNotificationTaps.pending)
        EpisodeNotificationTaps.pending = null
    }
}
