package io.github.tora2rou.chihayaburu

import android.graphics.Bitmap
import java.io.Closeable
import java.nio.ByteBuffer
import java.util.concurrent.locks.ReentrantReadWriteLock
import kotlin.concurrent.read
import kotlin.concurrent.write

/** ページのサイズ(ポイント単位。回転・クロップ反映済み)。 */
data class PageSize(val width: Float, val height: Float)

/** 目次の1行。[page]は移動先(0始まり)で、移動先が無ければnull。 */
data class OutlineEntry(val title: String, val depth: Int, val page: Int?)

sealed interface LinkTarget {
    data class Page(val index: Int) : LinkTarget
    data class Uri(val uri: String) : LinkTarget
}

/** ページ上のリンク。範囲はポイント単位・左上原点。 */
data class PdfLink(
    val x: Float,
    val y: Float,
    val width: Float,
    val height: Float,
    val target: LinkTarget,
)

/**
 * 開いたPDF。どのスレッドからでも使える。
 *
 * [close]は実行中の呼び出しが終わるのを待ち、閉じたあとの呼び出しはnullを返す
 * (画面から外れたページの描画が、閉じたあとに走っても安全なようにする)。
 */
class PdfDocument private constructor(
    private var handle: Long,
    val pageSizes: List<PageSize>,
) : Closeable {
    private val lock = ReentrantReadWriteLock()

    val pageCount: Int get() = pageSizes.size

    private inline fun <T> ifOpen(block: (Long) -> T): T? = lock.read {
        if (handle == 0L) null else block(handle)
    }

    /** ページを`scale`倍(1.0 = 72dpi)で描く。大きすぎる倍率は、Rust側で画素数の上限まで下げられる。 */
    fun render(index: Int, scale: Float): Bitmap? = ifOpen { handle ->
        val size = IntArray(2)
        val pixels = NativePdf.renderPage(handle, index, scale, size)
        // ARGB_8888のメモリ上の並びはRGBA。背景が不透明なので、アルファの扱いは関係しない。
        Bitmap.createBitmap(size[0], size[1], Bitmap.Config.ARGB_8888).apply {
            copyPixelsFromBuffer(ByteBuffer.wrap(pixels))
            setHasAlpha(false)
        }
    }

    fun outline(): List<OutlineEntry>? = ifOpen { handle ->
        val titles = NativePdf.outlineTitles(handle)
        val meta = NativePdf.outlineMeta(handle)
        titles.mapIndexed { i, title ->
            OutlineEntry(title, depth = meta[2 * i], page = meta[2 * i + 1].takeIf { it >= 0 })
        }
    }

    /** ページのリンク。初回は文字の取り出しを伴うので、重いことがある。 */
    fun links(index: Int): List<PdfLink>? = ifOpen { handle ->
        val meta = NativePdf.linkMeta(handle, index)
        val uris = NativePdf.linkUris(handle, index)
        uris.mapIndexed { i, uri ->
            val page = meta[5 * i + 4].toInt()
            PdfLink(
                x = meta[5 * i],
                y = meta[5 * i + 1],
                width = meta[5 * i + 2],
                height = meta[5 * i + 3],
                target = if (page >= 0) LinkTarget.Page(page) else LinkTarget.Uri(uri),
            )
        }
    }

    override fun close() = lock.write {
        if (handle != 0L) {
            NativePdf.close(handle)
            handle = 0L
        }
    }

    companion object {
        /** ファイル記述子から開く。記述子の所有権を受け取る。読めなければ`IOException`。 */
        fun open(fd: Int): PdfDocument {
            val handle = NativePdf.open(fd)
            try {
                val sizes = NativePdf.pageSizes(handle)
                val pages = List(sizes.size / 2) { PageSize(sizes[2 * it], sizes[2 * it + 1]) }
                return PdfDocument(handle, pages)
            } catch (e: Throwable) {
                NativePdf.close(handle)
                throw e
            }
        }
    }
}
