package io.github.tora2rou.chihayaburu

/**
 * Rustの共有ライブラリ(`crates/pdf_android`)の関数。文書は[open]が返すハンドルで指す。
 * ハンドルの寿命を守る必要があるので、直接は使わず[PdfDocument]を通して使う。
 */
internal object NativePdf {
    init {
        System.loadLibrary("pdf_android")
    }

    /** ファイル記述子からPDFを開く。記述子の所有権はRust側に移る(失敗しても閉じられる)。 */
    @JvmStatic
    external fun open(fd: Int): Long

    @JvmStatic
    external fun close(handle: Long)

    /** 全ページの`[幅, 高さ]`の並び(ポイント単位)。 */
    @JvmStatic
    external fun pageSizes(handle: Long): FloatArray

    /** ページを`scale`倍(1.0 = 72dpi)で描いたRGBA8の画素。画像の幅と高さを`size`に書く。 */
    @JvmStatic
    external fun renderPage(handle: Long, index: Int, scale: Float, size: IntArray): ByteArray

    @JvmStatic
    external fun outlineTitles(handle: Long): Array<String>

    /** 目次の`[深さ, ページ(無ければ-1)]`の並び。 */
    @JvmStatic
    external fun outlineMeta(handle: Long): IntArray

    /** リンクの`[x, y, 幅, 高さ, ページ(URIなら-1)]`の並び。 */
    @JvmStatic
    external fun linkMeta(handle: Long, index: Int): FloatArray

    @JvmStatic
    external fun linkUris(handle: Long, index: Int): Array<String>
}
