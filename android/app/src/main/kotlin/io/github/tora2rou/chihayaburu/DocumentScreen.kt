package io.github.tora2rou.chihayaburu

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlin.math.min
import kotlinx.coroutines.launch

/** 目次の字下げを、これより深くはしない(深い階層で題が読めなくなるのを防ぐ)。 */
private const val MAX_OUTLINE_INDENT = 6

/** 開いた文書の画面。上の帯に、目次・ファイル名・ページ番号・「開く」を置く。 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DocumentScreen(loaded: ViewerState.Loaded, onOpen: () -> Unit) {
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val snackbar = remember { SnackbarHostState() }
    var showOutline by rememberSaveable { mutableStateOf(false) }
    var showGoToPage by rememberSaveable { mutableStateOf(false) }

    val pageCount = loaded.document.pageCount
    val currentPage by remember { derivedStateOf { listState.firstVisibleItemIndex } }

    val goToPage: (Int) -> Unit = { page ->
        if (pageCount > 0) {
            scope.launch { listState.scrollToItem(page.coerceIn(0, pageCount - 1)) }
        }
    }
    val onLink: (PdfLink) -> Unit = { link ->
        when (val target = link.target) {
            is LinkTarget.Page -> goToPage(target.index)
            is LinkTarget.Uri -> if (!openExternally(context, target.uri)) {
                scope.launch {
                    snackbar.showSnackbar(context.getString(R.string.link_not_openable, target.uri))
                }
            }
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(loaded.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = {
                    if (loaded.outline.isNotEmpty()) {
                        IconButton(onClick = { showOutline = true }) {
                            Icon(Icons.Filled.Menu, contentDescription = stringResource(R.string.outline))
                        }
                    }
                },
                actions = {
                    if (pageCount > 0) {
                        TextButton(onClick = { showGoToPage = true }) {
                            Text(stringResource(R.string.page_indicator, currentPage + 1, pageCount))
                        }
                    }
                    TextButton(onClick = onOpen) {
                        Text(stringResource(R.string.open))
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        PageList(loaded, listState, onLink, Modifier.padding(padding))
    }

    if (showOutline) {
        OutlineSheet(
            outline = loaded.outline,
            onSelect = { page ->
                showOutline = false
                goToPage(page)
            },
            onDismiss = { showOutline = false },
        )
    }
    if (showGoToPage) {
        GoToPageDialog(
            pageCount = pageCount,
            onGo = { page ->
                showGoToPage = false
                goToPage(page)
            },
            onDismiss = { showGoToPage = false },
        )
    }
}

/** URIを外部のアプリで開く。開いてよいスキームでない・開けるアプリが無いときはfalse。 */
private fun openExternally(context: Context, uri: String): Boolean {
    if (!isOpenableUri(uri)) return false
    return try {
        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(uri)))
        true
    } catch (e: ActivityNotFoundException) {
        false
    }
}

/** 目次。階層は字下げで表す。移動先の無い項目は押せない。 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun OutlineSheet(
    outline: List<OutlineEntry>,
    onSelect: (Int) -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        LazyColumn(modifier = Modifier.fillMaxWidth()) {
            items(count = outline.size) { index ->
                val entry = outline[index]
                val page = entry.page
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable(enabled = page != null) { page?.let(onSelect) }
                        .padding(
                            start = 16.dp + 16.dp * min(entry.depth, MAX_OUTLINE_INDENT),
                            end = 16.dp,
                            top = 12.dp,
                            bottom = 12.dp,
                        ),
                ) {
                    Text(
                        text = entry.title,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    if (page != null) {
                        Text(
                            text = (page + 1).toString(),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(start = 12.dp),
                        )
                    }
                }
            }
        }
    }
}

/** ページ番号(1始まり)を入力して移動する。 */
@Composable
private fun GoToPageDialog(pageCount: Int, onGo: (Int) -> Unit, onDismiss: () -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    val target = parsePageNumber(text, pageCount)

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.go_to_page)) },
        text = {
            OutlinedTextField(
                value = text,
                onValueChange = { input -> text = input.filter(Char::isDigit).take(9) },
                singleLine = true,
                placeholder = { Text(stringResource(R.string.page_number_hint, pageCount)) },
                isError = text.isNotEmpty() && target == null,
                keyboardOptions = KeyboardOptions(
                    keyboardType = KeyboardType.Number,
                    imeAction = ImeAction.Go,
                ),
                keyboardActions = KeyboardActions(onGo = { target?.let(onGo) }),
            )
        },
        confirmButton = {
            TextButton(enabled = target != null, onClick = { target?.let(onGo) }) {
                Text(stringResource(R.string.move))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.cancel))
            }
        },
    )
}
