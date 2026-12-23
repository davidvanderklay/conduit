package media.conduit.mobile

import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.dp
import coil3.SingletonImageLoader
import coil3.compose.LocalPlatformContext
import coil3.request.ImageRequest
import coil3.size.Scale
import coil3.size.Size
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import media.conduit.mobile.account.CatalogItem
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.InstalledAddonSummary
import media.conduit.mobile.account.MetaItem
import media.conduit.mobile.account.titleKey

/** Loads a title's page: its details, and then the pictures they name. Asking again joins the load in progress. */
internal class TitlePreloader(
    private val scope: CoroutineScope,
    private val api: ConduitApi,
    private val addons: List<InstalledAddonSummary>,
    private val loadPictures: (MetaItem) -> Unit,
) {
    private val loading = mutableMapOf<String, Deferred<Result<MetaItem>>>()

    fun load(item: CatalogItem): Deferred<Result<MetaItem>> {
        val key = titleKey(item.type, item.id)
        loading[key]?.takeIf { it.isActive }?.let { return it }
        return scope.async {
            runCatching { api.loadMeta(addons, item.type, item.id) }.onSuccess(loadPictures)
        }.also { loading[key] = it }
    }
}

internal val LocalTitlePreloader = staticCompositionLocalOf<TitlePreloader?> { null }

@Composable
internal fun rememberTitlePreloader(api: ConduitApi, addons: List<InstalledAddonSummary>): TitlePreloader {
    val scope = rememberCoroutineScope()
    val context = LocalPlatformContext.current
    val width = LocalWindowInfo.current.containerSize.width.coerceAtLeast(1)
    val heroSize = Size(width, with(LocalDensity.current) { HeroHeight.roundToPx() })
    return remember(api, addons, context, heroSize) {
        TitlePreloader(scope, api, addons) { meta ->
            val images = SingletonImageLoader.get(context)
            meta.background?.let { images.enqueue(ImageRequest.Builder(context).data(it).size(heroSize).scale(Scale.FILL).build()) }
            meta.logo?.takeIf(String::isNotBlank)?.let { images.enqueue(ImageRequest.Builder(context).data(it).size(Size.ORIGINAL).build()) }
        }
    }
}

/** A press is almost always a tap, and it starts about 100 ms before the page opens. */
@Composable
internal fun PreloadOnPress(item: CatalogItem, interactions: InteractionSource) {
    val titles = LocalTitlePreloader.current ?: return
    LaunchedEffect(titles, item.type, item.id, interactions) {
        interactions.interactions.collect { if (it is PressInteraction.Press) titles.load(item) }
    }
}

/** Height of the artwork at the top of a title's page. */
internal val HeroHeight = 326.dp
