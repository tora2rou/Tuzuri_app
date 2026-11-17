package io.github.tora2rou.chihayaburu

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ViewerMathTest {
    @Test
    fun anchoredOffsetKeepsTheFocusedContentInPlace() {
        // 位置100から、表示領域の50の所(内容の150)を2倍にする → 内容は300になり、位置は250。
        assertEquals(250f, anchoredOffset(offset = 100f, focus = 50f, factor = 2f), 0.001f)
        // 倍率が変わらなければ動かない。
        assertEquals(100f, anchoredOffset(offset = 100f, focus = 50f, factor = 1f), 0.001f)
        // 縮小では負になることがある(前のページ側へ戻る)。
        assertEquals(-25f, anchoredOffset(offset = 0f, focus = 50f, factor = 0.5f), 0.001f)
    }

    @Test
    fun maxPanIsZeroAtFitWidth() {
        assertEquals(0f, maxPan(viewportWidth = 1000f, zoom = 1f), 0.001f)
        assertEquals(1500f, maxPan(viewportWidth = 1000f, zoom = 2.5f), 0.001f)
    }

    @Test
    fun pageHeightFollowsTheAspectRatio() {
        assertEquals(1414, pageHeightPx(PageSize(595f, 841.3f), widthPx = 1000))
        assertEquals(500, pageHeightPx(PageSize(200f, 100f), widthPx = 1000))
    }

    @Test
    fun pageHeightSurvivesBrokenSizes() {
        assertEquals(1000, pageHeightPx(PageSize(0f, 100f), widthPx = 1000))
        assertEquals(1000, pageHeightPx(PageSize(Float.NaN, 100f), widthPx = 1000))
        assertEquals(1, pageHeightPx(PageSize(100f, 100f), widthPx = 0))
    }

    @Test
    fun linkAtFindsTheFirstLinkContainingThePoint() {
        val first = PdfLink(10f, 10f, 50f, 20f, LinkTarget.Page(3))
        val second = PdfLink(10f, 10f, 100f, 100f, LinkTarget.Uri("https://example.com"))
        val links = listOf(first, second)
        assertEquals(first, linkAt(links, 10f, 10f))
        assertEquals(second, linkAt(links, 80f, 80f))
        assertNull(linkAt(links, 110f, 50f))
        assertNull(linkAt(links, 9.9f, 50f))
        assertNull(linkAt(emptyList(), 0f, 0f))
    }

    @Test
    fun onlyWebAndMailUrisAreOpenable() {
        assertTrue(isOpenableUri("https://example.com/a?b=c"))
        assertTrue(isOpenableUri("HTTP://example.com"))
        assertTrue(isOpenableUri("mailto:someone@example.com"))
        assertFalse(isOpenableUri("file:///data/data/x"))
        assertFalse(isOpenableUri("intent://x#Intent;end"))
        assertFalse(isOpenableUri("javascript:alert(1)"))
        assertFalse(isOpenableUri("example.com"))
        assertFalse(isOpenableUri(""))
    }

    @Test
    fun parsePageNumberAcceptsOnlyPagesInRange() {
        assertEquals(0, parsePageNumber("1", pageCount = 10))
        assertEquals(9, parsePageNumber(" 10 ", pageCount = 10))
        assertNull(parsePageNumber("0", pageCount = 10))
        assertNull(parsePageNumber("11", pageCount = 10))
        assertNull(parsePageNumber("abc", pageCount = 10))
        assertNull(parsePageNumber("", pageCount = 10))
        assertNull(parsePageNumber("1", pageCount = 0))
    }
}
