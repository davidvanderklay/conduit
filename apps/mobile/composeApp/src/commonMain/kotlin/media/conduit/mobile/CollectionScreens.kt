package media.conduit.mobile

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import media.conduit.mobile.account.*
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

private const val NameLength = 120

@OptIn(ExperimentalUuidApi::class)
internal fun newCollection(name: String = "", sources: List<JsonObject> = emptyList()) =
    MediaCollection(Uuid.random().toString(), name, sources)

/** The profile's collections. Home rows orders and hides them. */
@Composable
internal fun CollectionsSettingsScreen(
    collections: List<MediaCollection>,
    onEdit: (MediaCollection) -> Unit,
    onBack: () -> Unit,
    modifier: Modifier,
) = SettingsPage("Collections", onBack, modifier) {
    if (collections.isEmpty()) {
        Text("Put catalogs and titles together in one row on Home.", color = MaterialTheme.colorScheme.onSurfaceVariant)
    } else {
        SettingsGroup("Your collections") {
            collections.forEach { collection ->
                key(collection.id) { SettingsAction(collection.name, collectionSummary(collection)) { onEdit(collection) } }
            }
        }
    }
    Button(onClick = { onEdit(newCollection()) }, modifier = Modifier.fillMaxWidth().height(PrimaryButtonHeight)) { Text("New collection") }
}

/** Edits one collection locally; Save sends it to the server. */
@Composable
internal fun CollectionEditorScreen(
    collection: MediaCollection,
    isNew: Boolean,
    addons: List<InstalledAddonSummary>,
    /** Searches one of the [TmdbLists]. Null when the server cannot. */
    onFindTmdbLists: (suspend (type: String, query: String) -> List<TmdbList>)?,
    onSave: suspend (MediaCollection) -> Unit,
    onDelete: suspend () -> Unit,
    onBack: () -> Unit,
    modifier: Modifier,
) {
    val scope = rememberCoroutineScope()
    var name by remember(collection.id) { mutableStateOf(collection.name) }
    var sources by remember(collection.id) { mutableStateOf(collection.sources) }
    var adding by remember { mutableStateOf(false) }
    var addingList by remember { mutableStateOf<String?>(null) }
    var deleting by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    fun change(action: suspend () -> Unit) {
        scope.launch {
            saving = true
            error = null
            runCatching { action() }.onSuccess { onBack() }.onFailure { error = it.message ?: "Unable to save the collection" }
            saving = false
        }
    }
    fun move(index: Int, offset: Int) {
        sources = sources.toMutableList().apply { add(index + offset, removeAt(index)) }
    }

    SettingsPage(if (isNew) "New collection" else "Edit collection", onBack, modifier) {
        OutlinedTextField(name, { name = it.take(NameLength) }, singleLine = true, label = { Text("Name") }, modifier = Modifier.fillMaxWidth())
        SettingsGroup("Catalogs and titles") {
            sources.forEachIndexed { index, source ->
                val (title, detail) = remember(source, addons) { collectionSourceLabel(source, addons) }
                Row(Modifier.fillMaxWidth().heightIn(min = 60.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { move(index, -1) }, enabled = index > 0) { Icon(Icons.Rounded.ArrowUpward, "Move $title up") }
                    IconButton(onClick = { move(index, 1) }, enabled = index < sources.lastIndex) { Icon(Icons.Rounded.ArrowDownward, "Move $title down") }
                    TwoLines(title, detail, Modifier.weight(1f).padding(vertical = 8.dp))
                    IconButton(onClick = { sources = sources.filterIndexed { other, _ -> other != index } }) { Icon(Icons.Rounded.Close, "Remove $title") }
                }
            }
            SettingsAction("Add a catalog", "Add single titles by holding their posters") { adding = true }
            if (onFindTmdbLists != null) SettingsAction("Add from TMDB", "A franchise, person, or network") { addingList = TmdbLists.keys.first() }
        }
        error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        Button(
            onClick = { change { onSave(collection.copy(name = name.trim(), sources = sources)) } },
            enabled = !saving && name.isNotBlank() && (isNew || name.trim() != collection.name || sources != collection.sources),
            modifier = Modifier.fillMaxWidth().height(PrimaryButtonHeight),
        ) { if (saving) LoadingIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text("Save") }
        if (!isNew) {
            TextButton(onClick = { deleting = true }, enabled = !saving, modifier = Modifier.fillMaxWidth()) {
                Text("Delete collection", color = MaterialTheme.colorScheme.error)
            }
        }
    }
    if (adding) {
        CatalogPicker(addons, onDismiss = { adding = false }) { source ->
            adding = false
            if (source !in sources) sources = sources + source
        }
    }
    addingList?.let { type ->
        if (onFindTmdbLists != null) TmdbListPicker(type, { addingList = it }, onFindTmdbLists, onDismiss = { addingList = null }) { source ->
            addingList = null
            if (source !in sources) sources = sources + source
        }
    }
    if (deleting) {
        AlertDialog(
            onDismissRequest = { deleting = false },
            title = { Text("Delete ${collection.name}?") },
            confirmButton = { TextButton(onClick = { deleting = false; change(onDelete) }) { Text("Delete", color = MaterialTheme.colorScheme.error) } },
            dismissButton = { TextButton(onClick = { deleting = false }) { Text("Cancel") } },
        )
    }
}

/** Asks for a catalog, and then for one of its genres when it has some. */
@Composable
private fun CatalogPicker(addons: List<InstalledAddonSummary>, onDismiss: () -> Unit, onPick: (JsonObject) -> Unit) {
    val catalogs = remember(addons) { collectionCatalogs(addons) }
    var picked by remember { mutableStateOf<CollectionCatalog?>(null) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(picked?.label ?: "Add a catalog") },
        text = {
            LazyColumn(Modifier.fillMaxWidth()) {
                val catalog = picked
                if (catalog != null) {
                    items(catalog.genres) { genre -> PickerRow(genre ?: "All genres") { onPick(catalog.source(genre)) } }
                } else {
                    if (catalogs.isEmpty()) item { Text("No enabled add-on offers catalogs.") }
                    items(catalogs) { option ->
                        PickerRow(option.label, option.addonName) {
                            if (option.genres.size > 1) picked = option else onPick(option.source(option.genres.firstOrNull()))
                        }
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = { if (picked != null) picked = null else onDismiss() }) { Text(if (picked != null) "Back" else "Cancel") } },
    )
}

/** Searches TMDB for a franchise, person, or network. */
@Composable
private fun TmdbListPicker(
    type: String,
    onType: (String) -> Unit,
    onFind: suspend (type: String, query: String) -> List<TmdbList>,
    onDismiss: () -> Unit,
    onPick: (JsonObject) -> Unit,
) {
    var query by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<Result<List<TmdbList>>?>(null) }
    LaunchedEffect(type, query) {
        found = null
        if (query.isBlank()) return@LaunchedEffect
        delay(350)
        found = try {
            Result.success(onFind(type, query.trim()))
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            Result.failure(cause)
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.dismissKeyboardOnOutsideTouch(),
        title = { Text("Add from TMDB") },
        text = {
            Column(Modifier.fillMaxWidth()) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TmdbLists.forEach { (key, label) -> FilterChip(key == type, { onType(key) }, { Text(label) }) }
                }
                OutlinedTextField(query, { query = it.take(100) }, singleLine = true, label = { Text("Name") }, modifier = Modifier.fillMaxWidth())
                found?.onSuccess { lists ->
                    if (lists.isEmpty()) Text("Nothing found.", Modifier.padding(top = 12.dp))
                    LazyColumn(Modifier.fillMaxWidth()) {
                        items(lists, key = { it.id }) { list ->
                            Row(
                                Modifier.fillMaxWidth().clickable { onPick(list.asCollectionSource(type)) }.padding(vertical = 8.dp),
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                AsyncImage(list.image, null, Modifier.size(width = 56.dp, height = 44.dp))
                                TwoLines(list.name, list.detail, Modifier.weight(1f))
                            }
                        }
                    }
                }?.onFailure { Text(it.message ?: "Unable to search TMDB", color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(top = 12.dp)) }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
private fun PickerRow(title: String, detail: String? = null, onClick: () -> Unit) {
    TwoLines(title, detail, Modifier.fillMaxWidth().clickable(onClick = onClick).padding(vertical = 12.dp))
}

@Composable
private fun TwoLines(title: String, detail: String?, modifier: Modifier) {
    Column(modifier) {
        Text(title, color = MaterialTheme.colorScheme.onSurface, fontWeight = FontWeight.Medium, maxLines = 2, overflow = TextOverflow.Ellipsis)
        detail?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis) }
    }
}

/** Opens the window that puts a title into collections. Null on a TV and on servers without collections, where menus leave it out. */
internal val LocalAddToCollection = compositionLocalOf<((CatalogItem) -> Unit)?> { null }

/** Holds that window. [onSave] answers with all of the profile's collections. */
@Composable
internal fun AddToCollectionHost(
    collections: List<MediaCollection>?,
    onSave: suspend (MediaCollection) -> List<MediaCollection>,
    content: @Composable () -> Unit,
) {
    var item by remember { mutableStateOf<CatalogItem?>(null) }
    val open = remember { { target: CatalogItem -> item = target } }
    CompositionLocalProvider(LocalAddToCollection provides open.takeIf { collections != null }, content = content)
    item?.let { AddToCollectionDialog(it, collections.orEmpty(), onSave, onDismiss = { item = null }) }
}

@Composable
private fun AddToCollectionDialog(
    item: CatalogItem,
    saved: List<MediaCollection>,
    onSave: suspend (MediaCollection) -> List<MediaCollection>,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var collections by remember(saved) { mutableStateOf(saved) }
    var name by remember { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    fun save(collection: MediaCollection, onSaved: () -> Unit = {}) {
        scope.launch {
            saving = true
            error = null
            runCatching { onSave(collection) }
                .onSuccess { collections = it; onSaved() }
                .onFailure { error = it.message ?: "Unable to save the collection" }
            saving = false
        }
    }
    AlertDialog(
        onDismissRequest = { if (!saving) onDismiss() },
        modifier = Modifier.dismissKeyboardOnOutsideTouch(),
        title = { Text("Add ${item.name} to a collection") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                collections.forEach { collection ->
                    val on = collection.sources.any { it.isTitle(item) }
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 48.dp).toggleable(on, enabled = !saving, role = Role.Checkbox) {
                            val others = collection.sources.filterNot { it.isTitle(item) }
                            save(collection.copy(sources = if (on) others else others + item.asCollectionSource()))
                        },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(on, null)
                        Text(collection.name, color = MaterialTheme.colorScheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(start = 12.dp))
                    }
                }
                OutlinedTextField(
                    name, { name = it.take(NameLength) }, singleLine = true, label = { Text("New collection") },
                    trailingIcon = {
                        TextButton(
                            onClick = { save(newCollection(name.trim(), listOf(item.asCollectionSource()))) { name = "" } },
                            enabled = !saving && name.isNotBlank(),
                        ) { Text("Create") }
                    },
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                )
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(top = 8.dp)) }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss, enabled = !saving) { Text("Done") } },
    )
}
