package io.github.tora2rou.chihayaburu

import android.graphics.Bitmap
import android.util.LruCache
import kotlin.math.min

/** 描いたページ。[requestedWidth]は描くときに求めた幅(画素数の上限で、実際の画像はそれより小さいことがある)。 */
class RenderedPage(val bitmap: Bitmap, val requestedWidth: Int)

/**
 * 描いたページを、使った順に[maxBytes]まで持つ(1ページにつき最新の1枚)。
 * 追い出した画像は、まだ画面に出ていることがあるので、ここでは解放しない(GCに任せる)。
 */
class PageBitmapCache(maxBytes: Long = defaultBudget()) {
    private val cache = object : LruCache<Int, RenderedPage>((maxBytes / 1024).toInt()) {
        override fun sizeOf(key: Int, value: RenderedPage): Int =
            value.bitmap.allocationByteCount / 1024
    }

    operator fun get(page: Int): RenderedPage? = cache.get(page)

    fun put(page: Int, rendered: RenderedPage) {
        cache.put(page, rendered)
    }

    private companion object {
        const val MAX_BUDGET = 192L * 1024 * 1024

        fun defaultBudget(): Long = min(Runtime.getRuntime().maxMemory() / 3, MAX_BUDGET)
    }
}
