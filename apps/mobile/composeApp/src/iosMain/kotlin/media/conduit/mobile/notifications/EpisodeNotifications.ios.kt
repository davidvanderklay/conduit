package media.conduit.mobile.notifications

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.json.Json
import platform.Foundation.NSCalendar
import platform.Foundation.NSCalendarIdentifierGregorian
import platform.Foundation.NSCalendarUnitDay
import platform.Foundation.NSCalendarUnitHour
import platform.Foundation.NSCalendarUnitMinute
import platform.Foundation.NSCalendarUnitMonth
import platform.Foundation.NSCalendarUnitSecond
import platform.Foundation.NSCalendarUnitYear
import platform.Foundation.NSDate
import platform.Foundation.NSTimeZone
import platform.Foundation.NSURL
import platform.Foundation.dateWithTimeIntervalSince1970
import platform.Foundation.localTimeZone
import platform.Foundation.timeZoneForSecondsFromGMT
import platform.UIKit.UIApplication
import platform.UIKit.UIApplicationOpenSettingsURLString
import platform.UserNotifications.UNAuthorizationOptionAlert
import platform.UserNotifications.UNAuthorizationOptionSound
import platform.UserNotifications.UNAuthorizationStatusDenied
import platform.UserNotifications.UNAuthorizationStatusNotDetermined
import platform.UserNotifications.UNCalendarNotificationTrigger
import platform.UserNotifications.UNMutableNotificationContent
import platform.UserNotifications.UNNotification
import platform.UserNotifications.UNNotificationPresentationOptionBanner
import platform.UserNotifications.UNNotificationPresentationOptionList
import platform.UserNotifications.UNNotificationPresentationOptionSound
import platform.UserNotifications.UNNotificationPresentationOptions
import platform.UserNotifications.UNNotificationRequest
import platform.UserNotifications.UNNotificationResponse
import platform.UserNotifications.UNNotificationSound
import platform.UserNotifications.UNUserNotificationCenter
import platform.UserNotifications.UNUserNotificationCenterDelegateProtocol
import platform.darwin.NSObject
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_main_queue
import kotlin.coroutines.resume

private const val TAP = "tap"

/** iOS keeps the 64 soonest notifications of an app and drops the rest. */
private const val MAX_SCHEDULED = 64

/** iOS stores and shows the notifications itself. Nothing else in the app uses them. */
object IosEpisodeNotifications {
    // The center only keeps a weak reference.
    private val taps = TapDelegate()

    /** Call this before launch finishes, or a tap that starts the app is lost. */
    fun start() {
        UNUserNotificationCenter.currentNotificationCenter().delegate = taps
    }

    fun schedule(notifications: List<EpisodeNotification>) {
        val center = UNUserNotificationCenter.currentNotificationCenter()
        center.removeAllPendingNotificationRequests()
        val now = clockTime()
        notifications.filter { it.at > now }.take(MAX_SCHEDULED).forEach { center.addNotificationRequest(it.request(), withCompletionHandler = null) }
    }

    fun clear() {
        val center = UNUserNotificationCenter.currentNotificationCenter()
        center.removeAllPendingNotificationRequests()
        center.removeAllDeliveredNotifications()
    }
}

internal fun EpisodeNotification.request(): UNNotificationRequest {
    val content = UNMutableNotificationContent()
    content.setTitle(title)
    content.setBody(text)
    content.setSound(UNNotificationSound.defaultSound)
    content.setUserInfo(mapOf(TAP to Json.encodeToString(tap)))
    return UNNotificationRequest.requestWithIdentifier(id, content, trigger(at))
}

/** Fires when the clock on the device shows [at], in whatever time zone it is by then. */
internal fun trigger(at: Long): UNCalendarNotificationTrigger {
    val utc = NSCalendar(NSCalendarIdentifierGregorian)
    utc.timeZone = NSTimeZone.timeZoneForSecondsFromGMT(0)
    val components = utc.components(
        NSCalendarUnitYear or NSCalendarUnitMonth or NSCalendarUnitDay or
            NSCalendarUnitHour or NSCalendarUnitMinute or NSCalendarUnitSecond,
        fromDate = NSDate.dateWithTimeIntervalSince1970(at / 1_000.0),
    )
    // The device may use another calendar, in which this year is a different one.
    components.calendar = NSCalendar(NSCalendarIdentifierGregorian)
    return UNCalendarNotificationTrigger.triggerWithDateMatchingComponents(components, repeats = false)
}

private class TapDelegate : NSObject(), UNUserNotificationCenterDelegateProtocol {
    override fun userNotificationCenter(
        center: UNUserNotificationCenter,
        didReceiveNotificationResponse: UNNotificationResponse,
        withCompletionHandler: () -> Unit,
    ) {
        EpisodeNotificationTaps.capture(didReceiveNotificationResponse.notification.request.content.userInfo[TAP] as? String)
        withCompletionHandler()
    }

    /** Without this, iOS shows nothing while the app is open. */
    override fun userNotificationCenter(
        center: UNUserNotificationCenter,
        willPresentNotification: UNNotification,
        withCompletionHandler: (UNNotificationPresentationOptions) -> Unit,
    ) = withCompletionHandler(
        UNNotificationPresentationOptionBanner or UNNotificationPresentationOptionList or UNNotificationPresentationOptionSound,
    )
}

@Composable
internal actual fun rememberEpisodeNotifier(): EpisodeNotifier = remember {
    object : EpisodeNotifier {
        override fun schedule(notifications: List<EpisodeNotification>) = IosEpisodeNotifications.schedule(notifications)
        override fun clear() = IosEpisodeNotifications.clear()
    }
}

internal actual fun utcOffsetMillis(epochMillis: Long): Long =
    NSTimeZone.localTimeZone.secondsFromGMTForDate(NSDate.dateWithTimeIntervalSince1970(epochMillis / 1_000.0)) * 1_000L

private class IosNotificationAccess : NotificationAccess {
    private val center = UNUserNotificationCenter.currentNotificationCenter()
    override var allowed by mutableStateOf<Boolean?>(null)
        private set

    override suspend fun refresh() {
        val status = suspendCancellableCoroutine { continuation ->
            center.getNotificationSettingsWithCompletionHandler { settings ->
                val status = settings?.authorizationStatus
                dispatch_async(dispatch_get_main_queue()) { continuation.resume(status) }
            }
        }
        allowed = if (status == null || status == UNAuthorizationStatusNotDetermined) null else status != UNAuthorizationStatusDenied
    }

    override suspend fun ask() {
        suspendCancellableCoroutine { continuation ->
            center.requestAuthorizationWithOptions(UNAuthorizationOptionAlert or UNAuthorizationOptionSound) { _, _ ->
                dispatch_async(dispatch_get_main_queue()) { continuation.resume(Unit) }
            }
        }
        refresh()
    }

    override fun openSystemSettings() {
        val url = NSURL.URLWithString(UIApplicationOpenSettingsURLString) ?: return
        UIApplication.sharedApplication.openURL(url, options = emptyMap<Any?, Any>(), completionHandler = null)
    }
}

@Composable
internal actual fun rememberNotificationAccess(): NotificationAccess = remember { IosNotificationAccess() }
