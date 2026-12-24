package media.conduit.mobile.downloads

import androidx.compose.runtime.Composable
import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.usePinned
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import media.conduit.mobile.foundation.appleSecureStore
import platform.Foundation.NSData
import platform.Foundation.NSFileManager
import platform.Foundation.NSFileSize
import platform.Foundation.NSFileSystemFreeSize
import platform.Foundation.NSHomeDirectory
import platform.Foundation.NSNumber
import platform.Foundation.NSURL
import platform.Foundation.NSURLIsExcludedFromBackupKey
import platform.Foundation.NSURLSessionConfiguration
import platform.Foundation.NSURLVolumeAvailableCapacityForImportantUsageKey
import platform.Foundation.create
import platform.Foundation.writeToFile

/** Offline videos on this device. The app host also opens it when iOS wakes the app for a finished transfer. */
object IosDownloads {
    private const val SessionId = "media.conduit.mobile.downloads"
    private val files = DownloadFiles()
    private var eventsHandled: (() -> Unit)? = null

    val downloads: Downloads by lazy {
        Downloads(appleSecureStore(), files, CoroutineScope(SupervisorJob() + Dispatchers.Default)).also {
            IosTransfers(it, files, transferSession(SessionId)) {
                eventsHandled?.invoke()
                eventsHandled = null
            }
        }
    }

    /** iOS holds the app awake until [completion] is called, once everything that happened has been handled. */
    fun handleEvents(identifier: String, completion: () -> Unit) {
        if (identifier != SessionId) return completion()
        eventsHandled = completion
        downloads
    }
}

/** A background session, except in the simulator. */
internal expect fun transferSession(id: String): NSURLSessionConfiguration

/** Private to the app and left out of backups. */
@OptIn(ExperimentalForeignApi::class, BetaInteropApi::class)
internal class DownloadFiles : DownloadPlatform {
    private val manager get() = NSFileManager.defaultManager
    private val root = "${NSHomeDirectory()}/Library/downloads"

    fun path(id: String, name: String) = "$root/$id/$name"

    fun prepare(id: String) {
        manager.createDirectoryAtPath("$root/$id", withIntermediateDirectories = true, attributes = null, error = null)
        NSURL.fileURLWithPath(root).setResourceValue(true, forKey = NSURLIsExcludedFromBackupKey, error = null)
    }

    /** Moves a finished transfer into place. iOS deletes [location] as soon as its callback returns. */
    fun keep(id: String, location: NSURL): Boolean {
        prepare(id)
        val target = path(id, Downloads.VideoFile)
        manager.removeItemAtPath(target, error = null)
        return manager.moveItemAtURL(location, toURL = NSURL.fileURLWithPath(target), error = null)
    }

    fun write(id: String, name: String, data: ByteArray) {
        prepare(id)
        val saved = data.usePinned { NSData.create(bytes = it.addressOf(0), length = data.size.toULong()) }
            .writeToFile(path(id, name), atomically = true)
        check(saved) { "The file could not be written" }
    }

    override fun savedBytes(id: String): Long = size(path(id, Downloads.VideoFile))

    fun size(path: String): Long = (manager.attributesOfItemAtPath(path, error = null)?.get(NSFileSize) as? NSNumber)?.longLongValue ?: 0L

    override fun fileUrl(id: String, name: String): String = NSURL.fileURLWithPath(path(id, name)).absoluteString.orEmpty()

    override fun deleteFiles(id: String) { manager.removeItemAtPath("$root/$id", error = null) }

    override fun deleteFilesExcept(ids: Set<String>) {
        manager.contentsOfDirectoryAtPath(root, error = null).orEmpty()
            .filterIsInstance<String>().filterNot(ids::contains).forEach(::deleteFiles)
    }

    /** Counts what iOS would clear to make room, as Settings does. */
    override fun freeBytes(): Long {
        val home = NSURL.fileURLWithPath(NSHomeDirectory())
        val available = home.resourceValuesForKeys(listOf(NSURLVolumeAvailableCapacityForImportantUsageKey), error = null)
            ?.get(NSURLVolumeAvailableCapacityForImportantUsageKey) as? NSNumber
        return available?.longLongValue?.takeIf { it > 0 }
            ?: (manager.attributesOfFileSystemForPath(NSHomeDirectory(), error = null)?.get(NSFileSystemFreeSize) as? NSNumber)?.longLongValue
            ?: 0L
    }

    /** iOS only lets the app open unencrypted links on this device. */
    override fun allows(url: String): Boolean {
        val target = NSURL.URLWithString(url) ?: return false
        return target.scheme?.lowercase() == "https" || target.host == "localhost"
    }

    /** [IosTransfers] follows the list by itself. */
    override fun transferQueued() = Unit
}

@Composable
actual fun rememberDownloads(): Downloads? = IosDownloads.downloads

/** iOS shows no notification for transfers. */
@Composable
internal actual fun rememberDownloadPermission(): () -> Unit = {}
