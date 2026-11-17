package io.github.tora2rou.chihayaburu

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.rememberScrollableState
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import java.util.concurrent.Executors
import kotlin.math.roundToInt
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** ページの間の隙間。 */
private val PAGE_GAP = 8.dp

/** 倍率が変わってから描き直すまでの待ち時間。ピンチの途中では描き直さず、今の画像を伸ばして見せる。 */
private const val RERENDER_DELAY_MS = 200L

/** ページの描画とリンクの読み取りを行うスレッド。重いので、画面のスレッドでは行わない。 */
private val RenderDispatcher = Executors.newFixedThreadPool(2).asCoroutineDispatcher()

/**
 * ページを縦に並べて表示する。幅は表示領域に合わせ、ピンチで拡大する。
 * 拡大中は、横にもドラッグで動かせる。
 */
@Composable
fun PageList(
    loaded: ViewerState.Loaded,
    listState: LazyListState,
    onLink: (PdfLink) -> Unit,
    modifier: Modifier = Modifier,
) {
    var zoom by rememberSaveable { mutableFloatStateOf(MIN_ZOOM) }
    var panX by rememberSaveable { mutableFloatStateOf(0f) }

    BoxWithConstraints(
        modifier = modifier
            .fillMaxSize()
            .clipToBounds()
            .background(MaterialTheme.colorScheme.surfaceContainerHighest),
    ) {
        val viewportWidth = constraints.maxWidth.toFloat()
        // 回転で表示領域が狭くなっても、はみ出さないようにする。
        val pan = panX.coerceIn(0f, maxPan(viewportWidth, zoom))
        val pageWidth = (viewportWidth * zoom).roundToInt()

        val panState = rememberScrollableState { delta ->
            val limit = maxPan(viewportWidth, zoom)
            val before = panX.coerceIn(0f, limit)
            val after = (before - delta).coerceIn(0f, limit)
            panX = after
            before - after
        }

        LazyColumn(
            state = listState,
            verticalArrangement = Arrangement.spacedBy(PAGE_GAP),
            modifier = Modifier
                .fillMaxSize()
                .pinchToZoom(key = viewportWidth) { centroid, factor ->
                    val newZoom = (zoom * factor).coerceIn(MIN_ZOOM, MAX_ZOOM)
                    val applied = newZoom / zoom
                    if (applied != 1f) {
                        // 指の間の点が、拡大のあとも同じ内容を指すように、縦横の位置を合わせる。
                        val before = panX.coerceIn(0f, maxPan(viewportWidth, zoom))
                        panX = anchoredOffset(before, centroid.x, applied)
                            .coerceIn(0f, maxPan(viewportWidth, newZoom))
                        listState.requestScrollToItem(
                            index = listState.firstVisibleItemIndex,
                            scrollOffset = anchoredOffset(
                                listState.firstVisibleItemScrollOffset.toFloat(),
                                centroid.y,
                                applied,
                            ).roundToInt(),
                        )
                        zoom = newZoom
                    }
                }
                .scrollable(
                    state = panState,
                    orientation = Orientation.Horizontal,
                    enabled = zoom > MIN_ZOOM,
                )
                // 一覧そのものは拡大した幅で測り、表示領域の中で左へずらして置く。
                .layout { measurable, constraints ->
                    val placeable = measurable.measure(
                        constraints.copy(minWidth = pageWidth, maxWidth = pageWidth),
                    )
                    layout(constraints.maxWidth, placeable.height) {
                        placeable.place(-pan.roundToInt(), 0)
                    }
                },
        ) {
            items(count = loaded.document.pageCount, key = { it }) { index ->
                PdfPage(loaded, index, pageWidth, onLink)
            }
        }
    }
}

/**
 * 2本指のピンチを倍率の変化として知らせる。`onZoom`には、指の間の点と、前回からの倍率の変化が渡る。
 * 2本指の間は、子(一覧のスクロール)に操作を渡さない。1本指の操作はそのまま通す。
 */
private fun Modifier.pinchToZoom(key: Any?, onZoom: (centroid: Offset, factor: Float) -> Unit): Modifier =
    pointerInput(key) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            do {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                if (event.changes.count { it.pressed } >= 2) {
                    val factor = event.calculateZoom()
                    if (factor.isFinite() && factor > 0f && factor != 1f) {
                        onZoom(event.calculateCentroid(useCurrent = true), factor)
                    }
                    event.changes.forEach { it.consume() }
                }
            } while (event.changes.any { it.pressed })
        }
    }

/** 1ページ。幅`widthPx`に合わせた大きさで場所を取り、描けたら画像を出す。 */
@Composable
private fun PdfPage(
    loaded: ViewerState.Loaded,
    index: Int,
    widthPx: Int,
    onLink: (PdfLink) -> Unit,
) {
    val pageSize = loaded.document.pageSizes[index]
    val heightPx = pageHeightPx(pageSize, widthPx)
    var page by remember { mutableStateOf(loaded.cache[index]) }

    LaunchedEffect(widthPx) {
        val shown = page
        if (shown?.requestedWidth == widthPx) return@LaunchedEffect
        // すでに画像があるときは、倍率が落ち着くまで待つ(待つ間に倍率が変われば、やり直しになる)。
        if (shown != null) delay(RERENDER_DELAY_MS)
        val bitmap = withContext(RenderDispatcher) {
            runCatching { loaded.document.render(index, widthPx / pageSize.width) }.getOrNull()
        }
        if (bitmap != null) {
            val rendered = RenderedPage(bitmap, widthPx)
            loaded.cache.put(index, rendered)
            page = rendered
        }
    }

    val links by produceState(emptyList<PdfLink>()) {
        value = withContext(RenderDispatcher) {
            runCatching { loaded.document.links(index) }.getOrNull()
        }.orEmpty()
    }

    val density = LocalDensity.current
    Box(
        modifier = Modifier
            .size(with(density) { widthPx.toDp() }, with(density) { heightPx.toDp() })
            .background(Color.White)
            .pointerInput(links, widthPx) {
                detectTapGestures { position ->
                    // 画面の画素から、PDFのポイントへ。
                    val toPoints = pageSize.width / widthPx
                    linkAt(links, position.x * toPoints, position.y * toPoints)?.let(onLink)
                }
            },
    ) {
        val image = remember(page) { page?.bitmap?.asImageBitmap() }
        if (image != null) {
            Image(
                bitmap = image,
                contentDescription = null,
                contentScale = ContentScale.FillBounds,
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}
