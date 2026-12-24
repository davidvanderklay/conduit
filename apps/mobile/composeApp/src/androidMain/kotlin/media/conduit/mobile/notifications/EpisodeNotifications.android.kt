package media.conduit.mobile.notifications

import android.Manifest
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import kotlinx.serialization.json.Json
import media.conduit.mobile.MainActivity
import media.conduit.mobile.R
import media.conduit.mobile.foundation.AndroidSecureStore
import java.time.Instant
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset

private const val CHANNEL_ID = "new_episodes"
private const val NOTIFICATION_ID = 0x4E45
private const val SCHEDULED = "episode-notifications.scheduled.v1"
private const val EXTRA_TAP = "media.conduit.mobile.extra.EPISODE_NOTIFICATION"

/**
 * One alarm waits for the soonest notification. The others are stored, because Android forgets alarms
 * when it restarts. Runs on the main thread, like [EpisodeNotificationReceiver].
 */
internal class AndroidEpisodeNotifier(private val context: Context) : EpisodeNotifier {
    private val store = AndroidSecureStore(context.getSharedPreferences("conduit_secure_values", 0))
    private val notifications = context.getSystemService(NotificationManager::class.java)

    override fun schedule(notifications: List<EpisodeNotification>) {
        // Alarms can be late. What is due and no longer waiting was shown before.
        val waiting = scheduled().mapTo(mutableSetOf()) { it.id }
        val now = clockTime()
        showDue(notifications.filter { it.at > now || it.id in waiting })
    }

    override fun clear() {
        save(emptyList())
        notifications.activeNotifications.filter { it.id == NOTIFICATION_ID }.forEach { notifications.cancel(it.tag, it.id) }
    }

    fun showDue(scheduled: List<EpisodeNotification> = scheduled()) {
        val now = clockTime()
        // A phone that was off can start at night.
        val (due, later) = scheduled.partition { it.at <= now && notAtNight(now) == now }
        due.forEach(::show)
        save(later)
    }

    private fun scheduled(): List<EpisodeNotification> = store.get(SCHEDULED)
        ?.let { runCatching { Json.decodeFromString<List<EpisodeNotification>>(it) }.getOrNull() }.orEmpty()

    private fun save(scheduled: List<EpisodeNotification>) {
        if (scheduled.isEmpty()) store.remove(SCHEDULED) else store.put(SCHEDULED, Json.encodeToString(scheduled))
        val receiver = ComponentName(context, EpisodeNotificationReceiver::class.java)
        // Without notifications to restore, the app does not start with the phone.
        context.packageManager.setComponentEnabledSetting(
            receiver,
            if (scheduled.isEmpty()) PackageManager.COMPONENT_ENABLED_STATE_DEFAULT else PackageManager.COMPONENT_ENABLED_STATE_ENABLED,
            PackageManager.DONT_KILL_APP,
        )
        val alarm = PendingIntent.getBroadcast(
            context, 0, Intent().setComponent(receiver), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val alarms = context.getSystemService(AlarmManager::class.java)
        val next = scheduled.minOfOrNull { it.at } ?: return alarms.cancel(alarm)
        val due = LocalDateTime.ofInstant(Instant.ofEpochMilli(notAtNight(maxOf(next, clockTime()))), ZoneOffset.UTC).atZone(ZoneId.systemDefault())
        // Inexact, which needs no permission, but not held back until the phone is next picked up.
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, due.toInstant().toEpochMilli(), alarm)
    }

    private fun show(episode: EpisodeNotification) {
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL_ID, "New episodes", NotificationManager.IMPORTANCE_DEFAULT),
        )
        val open = Intent(context, MainActivity::class.java)
            // Tells the intents of different notifications apart.
            .setData(Uri.fromParts("conduit-episode", episode.id, null))
            .putExtra(EXTRA_TAP, Json.encodeToString(episode.tap))
        val notification = Notification.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification_playback)
            .setContentTitle(episode.title)
            .setContentText(episode.text)
            .setStyle(Notification.BigTextStyle().bigText(episode.text))
            .setContentIntent(PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
            .setAutoCancel(true)
            .build()
        notifications.notify(episode.id, NOTIFICATION_ID, notification)
    }
}

/** Runs when a notification is due, and after a restart or a new time zone to set the alarm again. */
class EpisodeNotificationReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = AndroidEpisodeNotifier(context).showDue()
}

internal fun captureEpisodeNotificationTap(intent: Intent?) {
    EpisodeNotificationTaps.capture(intent?.getStringExtra(EXTRA_TAP))
}

@Composable
internal actual fun rememberEpisodeNotifier(): EpisodeNotifier {
    val context = LocalContext.current.applicationContext
    return remember(context) { AndroidEpisodeNotifier(context) }
}

internal actual fun utcOffsetMillis(epochMillis: Long): Long =
    ZoneId.systemDefault().rules.getOffset(Instant.ofEpochMilli(epochMillis)).totalSeconds * 1_000L

private class AndroidNotificationAccess(private val context: Context) : NotificationAccess {
    lateinit var launcher: ActivityResultLauncher<String>
    override var allowed by mutableStateOf<Boolean?>(null)
        private set

    fun read() {
        val notifications = context.getSystemService(NotificationManager::class.java)
        allowed = notifications.areNotificationsEnabled() &&
            notifications.getNotificationChannel(CHANNEL_ID)?.importance != NotificationManager.IMPORTANCE_NONE
    }

    override suspend fun refresh() = read()

    override suspend fun ask() {
        if (Build.VERSION.SDK_INT >= 33) launcher.launch(Manifest.permission.POST_NOTIFICATIONS) else read()
    }

    override fun openSystemSettings() {
        context.startActivity(
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
        )
    }
}

@Composable
internal actual fun rememberNotificationAccess(): NotificationAccess {
    val context = LocalContext.current
    val access = remember(context) { AndroidNotificationAccess(context) }
    access.launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { access.read() }
    return access
}
