package media.conduit.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Bookmark
import androidx.compose.material.icons.rounded.BookmarkBorder
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import kotlinx.coroutines.launch
import media.conduit.mobile.account.CatalogItem
import media.conduit.mobile.account.HomeCatalog
import kotlin.math.roundToInt
import kotlin.time.Clock

/** Whether posters show their IMDb rating. */
internal val LocalPosterRatings = staticCompositionLocalOf { false }

/** Whether Home opens with one large title. */
internal val LocalHomeHero = staticCompositionLocalOf { false }

/** How many titles of the first row take turns, one a day. */
private const val HeroTurns = 10

internal fun heroDay(): Long = Clock.System.now().epochSeconds / 86_400

/**
 * The large title for [day], out of the rows Home already has. [current] is the one on screen. It stays,
 * with the details its row has for it now, so it never changes while the viewer looks at it.
 */
internal fun heroTitle(
    rows: List<HomeCatalog>,
    current: CatalogItem? = null,
    day: Long = heroDay(),
): CatalogItem? {
    val titles = rows.asSequence().map { row -> row.items.filter { !it.background.isNullOrBlank() } }.filter { it.isNotEmpty() }
    if (current != null) return titles.flatten().firstOrNull { it.type == current.type && it.id == current.id } ?: current
    return titles.firstOrNull()?.take(HeroTurns)?.let { it[(day % it.size).toInt()] }
}

/** The large title, or null when the setting is off. It is picked again each time Home opens. */
@Composable
internal fun rememberHeroTitle(rows: List<HomeCatalog>, active: Boolean): CatalogItem? {
    val day = remember(active) { heroDay() }
    var shown by remember(active) { mutableStateOf<CatalogItem?>(null) }
    if (!LocalHomeHero.current) return null
    val title = remember(rows, active) { heroTitle(rows, shown, day) }
    SideEffect { shown = title }
    return title
}

/** An IMDb rating as "8.0". Add-ons send 0 or "N/A" for titles without one. */
internal fun ratingLabel(rating: String?): String? {
    val tenths = ((rating?.trim()?.toDoubleOrNull()?.takeIf { it > 0 && it <= 10 } ?: return null) * 10).roundToInt()
    return "${tenths / 10}.${tenths % 10}"
}

/** The [ratingLabel] in the corner of a poster, when the setting is on. */
@Composable
internal fun PosterRating(label: String?, modifier: Modifier = Modifier) {
    if (label == null || !LocalPosterRatings.current) return
    Row(
        modifier.semantics(mergeDescendants = true) { contentDescription = "IMDb rating $label" }
            .background(Color(0xCC09090B), RoundedCornerShape(6.dp)).height(22.dp).padding(horizontal = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        Icon(Icons.Rounded.Star, null, tint = Color(0xFFD4D4D8), modifier = Modifier.size(12.dp))
        Text(label, color = Color.White, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold)
    }
}

/** One large title at the top of Home, under the floating header. */
@Composable
internal fun HomeHero(item: CatalogItem, saved: Boolean, onOpen: () -> Unit, onSave: suspend () -> Unit) {
    val scope = rememberCoroutineScope()
    val window = LocalWindowInfo.current.containerSize
    val (width, height) = with(LocalDensity.current) { window.width.toDp() to window.height.toDp() }
    // A phone on its side has room for little more than the name and the buttons between its two bars.
    val short = height < 480.dp
    val heroHeight = if (short) 250.dp else (height * .54f).coerceIn(320.dp, 520.dp)
    val wide = width >= 600.dp
    val background = MaterialTheme.colorScheme.background
    Box(Modifier.fillMaxWidth().height(heroHeight)) {
        FadingArtwork(item.background, null, Modifier.fillMaxSize())
        if (wide) Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(0f to Color.Black.copy(.65f), .6f to Color.Transparent)))
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(0f to Color.Black.copy(.4f), .25f to Color.Transparent, .45f to Color.Transparent, .78f to background.copy(alpha = .72f), 1f to background),
            ),
        )
        Column(
            Modifier.align(if (wide) Alignment.BottomStart else Alignment.BottomCenter).widthIn(max = 520.dp).padding(horizontal = PageGutter),
            horizontalAlignment = if (wide) Alignment.Start else Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            HeroName(item, wide, if (short) 48.dp else 84.dp)
            HeroFacts(item)
            item.description?.takeIf { !short }?.let(::tidyTruncatedText)?.takeIf(String::isNotBlank)?.let {
                Text(
                    it,
                    color = Color(0xFFD4D4D8),
                    style = MaterialTheme.typography.bodyMedium.copy(lineHeight = 20.sp),
                    textAlign = if (wide) TextAlign.Start else TextAlign.Center,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Row(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onOpen, Modifier.height(44.dp), shape = RoundedCornerShape(12.dp), contentPadding = PaddingValues(horizontal = 28.dp)) {
                    Text("Details", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                }
                FilledTonalIconButton(
                    onClick = { scope.launch { onSave() } },
                    modifier = Modifier.size(44.dp),
                    shape = RoundedCornerShape(12.dp),
                    colors = IconButtonDefaults.filledTonalIconButtonColors(
                        containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                        contentColor = MaterialTheme.colorScheme.onSurface,
                    ),
                ) {
                    Icon(
                        if (saved) Icons.Rounded.Bookmark else Icons.Rounded.BookmarkBorder,
                        if (saved) "Remove from library" else "Add to library",
                        Modifier.size(20.dp),
                    )
                }
            }
        }
    }
}

/** The title's logo, or its name when it has none. */
@Composable
private fun HeroName(item: CatalogItem, wide: Boolean, logoHeight: Dp) {
    val logo = item.logo?.takeIf(String::isNotBlank)
    var analysis by remember(logo) { mutableStateOf<LogoAnalysis?>(null) }
    var failed by remember(logo) { mutableStateOf(false) }
    if (logo == null || failed) {
        Text(
            item.name,
            style = MaterialTheme.typography.headlineLarge,
            fontWeight = FontWeight.Bold,
            textAlign = if (wide) TextAlign.Start else TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    } else {
        // The logo's height is known only once it loads, so its space is held to keep the title from jumping.
        Box(Modifier.height(logoHeight), contentAlignment = if (wide) Alignment.BottomStart else Alignment.BottomCenter) {
            AsyncImage(
                model = rememberLogoRequest(logo),
                contentDescription = item.name,
                contentScale = ContentScale.Fit,
                colorFilter = if (analysis?.dark == true) ColorFilter.tint(Color.White) else null,
                onSuccess = { analysis = runCatching { it.analyzeLogo() }.getOrNull() },
                onError = { failed = true },
                modifier = Modifier.logoBox(analysis, .66f, logoHeight),
            )
        }
    }
}

@Composable
private fun HeroFacts(item: CatalogItem) {
    val year = item.releaseInfo?.let(::detailYears)?.takeIf(String::isNotBlank)
    val rating = ratingLabel(item.imdbRating)
    if (year == null && rating == null) return
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        year?.let { Text(it, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium) }
        rating?.let {
            Row(
                Modifier.semantics(mergeDescendants = true) { contentDescription = "IMDb rating $it" },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(Icons.Rounded.Star, null, tint = Color(0xFFD4D4D8), modifier = Modifier.size(15.dp))
                Text(it, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
            }
        }
    }
}
