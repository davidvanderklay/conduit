package media.conduit.mobile.tv

import android.annotation.SuppressLint
import android.graphics.Color
import android.view.ViewGroup
import android.webkit.WebChromeClient
import android.webkit.WebView
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import kotlinx.coroutines.delay
import media.conduit.mobile.account.MetaItem

/** Some TVs have no web view, and YouTube's player needs one. */
internal val tvPlaysTrailers: Boolean by lazy { runCatching { WebView.getCurrentWebViewPackage() }.getOrNull() != null }

/** The YouTube id of a title's first trailer. */
internal fun trailerId(meta: MetaItem?): String? =
    (meta?.trailerStreams.orEmpty().map { it.youtubeId } + meta?.trailers.orEmpty().map { it.source })
        .firstNotNullOfOrNull { id -> id?.trim()?.takeIf { it.isNotEmpty() && it.all { char -> char.isLetterOrDigit() || char == '-' || char == '_' } } }

/** Plays the trailer [id], muted, once the viewer has stayed on its title for a moment. */
@Composable
internal fun TvTrailer(id: String?, modifier: Modifier = Modifier) {
    var playing by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(id) {
        playing = null
        delay(1_500)
        playing = id
    }
    val lifecycle by LocalLifecycleOwner.current.lifecycle.currentStateAsState()
    val current = playing?.takeIf { it == id && lifecycle == Lifecycle.State.RESUMED } ?: return
    androidx.compose.runtime.key(current) { TrailerPlayer(current, modifier) }
}

/** YouTube's own player. It stays out of sight until it plays, so a trailer that cannot play never shows. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun TrailerPlayer(id: String, modifier: Modifier) {
    var visible by remember { mutableStateOf(false) }
    AndroidView(
        factory = { context ->
            WebView(context).apply {
                // Without this the page takes its height from its content, and the player has none.
                layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
                // The remote stays on the posters.
                isFocusable = false
                descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
                setBackgroundColor(Color.BLACK)
                settings.javaScriptEnabled = true
                settings.mediaPlaybackRequiresUserGesture = false
                webChromeClient = object : WebChromeClient() {
                    override fun onReceivedTitle(view: WebView, title: String?) {
                        if (title == "playing") visible = true
                    }
                }
                // YouTube asks apps to name themselves this way, and refuses to play without it.
                loadDataWithBaseURL("https://${context.packageName}", trailerPage(id), "text/html", "utf-8", null)
            }
        },
        onRelease = WebView::destroy,
        // YouTube's player has to be at least 200 points high.
        modifier = modifier.size(356.dp, 200.dp).alpha(if (visible) 1f else 0f).clip(RoundedCornerShape(12.dp)),
    )
}

private const val Player = "https://www.youtube-nocookie.com"

private fun trailerPage(id: String) = """
    <!doctype html><meta name="viewport" content="width=device-width"><meta name="referrer" content="strict-origin-when-cross-origin">
    <style>body{margin:0;background:#000}iframe{display:block;width:100vw;height:100vh;border:0}</style>
    <iframe allow="autoplay; encrypted-media" src="$Player/embed/$id?autoplay=1&mute=1&controls=0&playsinline=1&rel=0&enablejsapi=1"></iframe>
    <script>
      const frame = document.querySelector("iframe")
      frame.onload = () => frame.contentWindow.postMessage('{"event":"listening"}', "$Player")
      onmessage = ({ data, origin }) => {
        if (origin !== "$Player") return
        try {
          const { info } = JSON.parse(data)
          if (info === 1 || info?.playerState === 1) document.title = "playing"
        } catch {}
      }
    </script>
""".trimIndent()
