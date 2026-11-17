package io.github.tora2rou.chihayaburu

import android.app.Application
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import java.io.IOException
import kotlin.concurrent.thread
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

sealed interface ViewerState {
    data object Empty : ViewerState

    data object Loading : ViewerState

    data class Failed(val message: String) : ViewerState

    /** 開いた文書。[id]は開くたびに変わる(画面の状態を、文書ごとに作り直すために使う)。 */
    class Loaded(
        val id: Long,
        val name: String,
        val document: PdfDocument,
        val outline: List<OutlineEntry>,
    ) : ViewerState {
        val cache = PageBitmapCache()
    }
}

/** 開いている文書を持つ。画面の回転では作り直されない。 */
class ViewerViewModel(application: Application) : AndroidViewModel(application) {
    var state: ViewerState by mutableStateOf(ViewerState.Empty)
        private set

    /** 最後に頼まれた「開く」の番号。読み込みの途中で別のファイルを頼まれたら、古い結果は捨てる。 */
    private var generation = 0L
    private var cleared = false

    fun open(uri: Uri) {
        val id = ++generation
        val previous = state
        state = ViewerState.Loading
        viewModelScope.launch {
            // 読み込みの途中でキャンセルされると、開いた文書を閉じる人がいなくなるので、最後まで行う。
            val result = withContext(Dispatchers.IO + NonCancellable) {
                (previous as? ViewerState.Loaded)?.document?.close()
                try {
                    load(id, uri)
                } catch (e: Exception) {
                    ViewerState.Failed(e.message ?: e.toString())
                }
            }
            if (id == generation && !cleared) {
                state = result
            } else if (result is ViewerState.Loaded) {
                closeInBackground(result.document)
            }
        }
    }

    private fun load(id: Long, uri: Uri): ViewerState {
        val resolver = getApplication<Application>().contentResolver
        val descriptor = resolver.openFileDescriptor(uri, "r")
            ?: throw IOException("openFileDescriptor returned null")
        val document = PdfDocument.open(descriptor.detachFd())
        return ViewerState.Loaded(
            id = id,
            name = displayName(uri),
            document = document,
            outline = document.outline().orEmpty(),
        )
    }

    /** 表示用のファイル名。提供元が教えてくれなければ、URIの末尾を使う。 */
    private fun displayName(uri: Uri): String {
        val resolver = getApplication<Application>().contentResolver
        val fromProvider = runCatching {
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { cursor ->
                    if (cursor.moveToFirst() && !cursor.isNull(0)) cursor.getString(0) else null
                }
        }.getOrNull()
        return fromProvider ?: uri.lastPathSegment.orEmpty()
    }

    override fun onCleared() {
        cleared = true
        (state as? ViewerState.Loaded)?.let { closeInBackground(it.document) }
    }

    /** 閉じる処理は実行中の描画を待つので、画面のスレッドでは行わない。 */
    private fun closeInBackground(document: PdfDocument) {
        thread(name = "pdf-close") { document.close() }
    }
}
