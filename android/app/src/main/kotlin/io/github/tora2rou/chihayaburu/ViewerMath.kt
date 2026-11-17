package io.github.tora2rou.chihayaburu

import kotlin.math.max
import kotlin.math.roundToInt

/** 画面の計算。Androidのクラスに依存しないので、JVMの単体テストで確かめられる。 */

const val MIN_ZOOM = 1f
const val MAX_ZOOM = 5f

/**
 * 拡大・縮小のあとも、指の下(`focus`: 表示領域の端からの距離)の内容が動かないスクロール位置。
 * `offset`は今のスクロール位置、`factor`は倍率の変化(新しい倍率 / 今の倍率)。
 */
fun anchoredOffset(offset: Float, focus: Float, factor: Float): Float =
    (offset + focus) * factor - focus

/** 倍率`zoom`のとき、横にずらせる最大の距離。 */
fun maxPan(viewportWidth: Float, zoom: Float): Float = max(0f, viewportWidth * zoom - viewportWidth)

/** 幅を`widthPx`に合わせたときのページの高さ。壊れたサイズ(幅0など)でも1以上を返す。 */
fun pageHeightPx(size: PageSize, widthPx: Int): Int {
    if (!(size.width > 0f) || !(size.height > 0f)) return max(1, widthPx)
    return max(1, (widthPx * size.height / size.width).roundToInt())
}

/** 点(ポイント単位)にあるリンク。重なっていれば先のものを返す。 */
fun linkAt(links: List<PdfLink>, x: Float, y: Float): PdfLink? = links.firstOrNull {
    x >= it.x && x < it.x + it.width && y >= it.y && y < it.y + it.height
}

/**
 * 外部のアプリで開いてよいURIか。PDFのURIはどんなスキームでも書けるので、
 * Webとメールだけを通す(`file:`や`intent:`などは開かない)。
 */
fun isOpenableUri(uri: String): Boolean {
    val scheme = uri.substringBefore(':', missingDelimiterValue = "").lowercase()
    return scheme == "http" || scheme == "https" || scheme == "mailto"
}

/** 入力されたページ番号(1始まり)を、ページの位置(0始まり)にする。範囲外・数字以外はnull。 */
fun parsePageNumber(text: String, pageCount: Int): Int? {
    val number = text.trim().toIntOrNull() ?: return null
    return if (number in 1..pageCount) number - 1 else null
}
