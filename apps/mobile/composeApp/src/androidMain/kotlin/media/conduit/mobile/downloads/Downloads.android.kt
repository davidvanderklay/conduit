package media.conduit.mobile.downloads

import android.Manifest
import android.content.Context
import android.net.Uri
import android.os.Build
import android.security.NetworkSecurityPolicy
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import media.conduit.mobile.foundation.AndroidSecureStore
import media.conduit.mobile.tv.isTelevision
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

internal object AndroidDownloads {
    @Volatile private var instance: Downloads? = null

    fun files(context: Context) = DownloadFiles(context.applicationContext)

    fun get(context: Context): Downloads = instance ?: synchronized(this) {
        instance ?: Downloads(
            AndroidSecureStore(context.applicationContext.getSharedPreferences("conduit_secure_values", 0)),
            files(context),
            CoroutineScope(SupervisorJob() + Dispatchers.Default),
        ).also { instance = it }
    }
}

/** Private to the app and left out of backups and device transfers. */
internal class DownloadFiles(private val context: Context) : DownloadPlatform {
    private val root = File(context.noBackupFilesDir, "downloads")

    fun file(id: String, name: String) = File(File(root, id), name)

    override fun savedBytes(id: String) = file(id, Downloads.VideoFile).length()
    override fun fileUrl(id: String, name: String): String = Uri.fromFile(file(id, name)).toString()
    override fun deleteFiles(id: String) { File(root, id).deleteRecursively() }
    override fun deleteFilesExcept(ids: Set<String>) { root.listFiles().orEmpty().filterNot { it.name in ids }.forEach(File::deleteRecursively) }
    override fun freeBytes(): Long = context.noBackupFilesDir.usableSpace
    override fun allows(url: String): Boolean {
        val target = url.toHttpUrlOrNull() ?: return false
        return target.isHttps || NetworkSecurityPolicy.getInstance().isCleartextTrafficPermitted(target.host)
    }
    override fun transferQueued() = DownloadWorker.start(context)
}

@Composable
actual fun rememberDownloads(): Downloads? {
    val context = LocalContext.current
    return remember { if (context.isTelevision()) null else AndroidDownloads.get(context) }
}

@Composable
internal actual fun rememberDownloadPermission(): () -> Unit {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return {}
    // Downloads work without it. Android only shows the question until it has been answered.
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    return { launcher.launch(Manifest.permission.POST_NOTIFICATIONS) }
}
