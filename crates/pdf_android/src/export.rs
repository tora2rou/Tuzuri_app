//! `pdf_core`の値を、JNIで渡しやすい平らな配列に直す。JNIに依存しないので、手元でテストできる。

use pdf_core::{LinkTarget, OutlineItem, PdfDocument, PdfError, RenderedPage};

/// 1ページの画像の画素数の上限。これを超える倍率は、収まる倍率まで下げて描く
/// (スマートフォンのメモリで、拡大したページ1枚が100MBを超えないようにする)。
pub const MAX_PAGE_PIXELS: f32 = 6_000_000.0;

/// 全ページのサイズ。`[幅, 高さ]`をページ順に並べる(単位はポイント)。
pub fn page_sizes(doc: &PdfDocument) -> Result<Vec<f32>, PdfError> {
    let mut sizes = Vec::with_capacity(doc.page_count() * 2);
    for index in 0..doc.page_count() {
        let (width, height) = doc.page_size(index)?;
        sizes.extend([width, height]);
    }
    Ok(sizes)
}

/// 平らにした目次。`titles[i]`の項目の深さと移動先が`meta[2i]`・`meta[2i + 1]`に入る。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OutlineRows {
    pub titles: Vec<String>,
    /// `[深さ(0始まり), ページ(0始まり。移動先が無ければ-1)]`の並び。
    pub meta: Vec<i32>,
}

/// 目次を、表示する順(親のすぐ後に子)に並べる。
pub fn outline_rows(doc: &PdfDocument) -> OutlineRows {
    let mut rows = OutlineRows::default();
    push_outline(&mut rows, doc.outline(), 0);
    rows
}

fn push_outline(rows: &mut OutlineRows, items: &[OutlineItem], depth: i32) {
    for item in items {
        rows.titles.push(item.title.clone());
        let page = item.page.and_then(|p| i32::try_from(p).ok()).unwrap_or(-1);
        rows.meta.extend([depth, page]);
        push_outline(rows, &item.children, depth + 1);
    }
}

/// 平らにした1ページのリンク。`uris[i]`のリンクの範囲と移動先が`meta[5i..5i + 5]`に入る。
#[derive(Debug, Default, PartialEq)]
pub struct LinkRows {
    /// `[x, y, 幅, 高さ, ページ(0始まり。URIのリンクは-1)]`の並び。範囲はポイント単位・左上原点。
    pub meta: Vec<f32>,
    /// URIのリンクはそのURI、ページへのリンクは空文字列。
    pub uris: Vec<String>,
}

/// ページ`index`のリンク。初回は文字の取り出しを伴うので重いことがある。
pub fn link_rows(doc: &PdfDocument, index: usize) -> Result<LinkRows, PdfError> {
    let mut rows = LinkRows::default();
    for link in doc.page_links(index)? {
        let (page, uri) = match &link.target {
            LinkTarget::Page(page) => (*page as f32, String::new()),
            LinkTarget::Uri(uri) => (-1.0, uri.clone()),
        };
        let rect = link.rect;
        rows.meta
            .extend([rect.x, rect.y, rect.width, rect.height, page]);
        rows.uris.push(uri);
    }
    Ok(rows)
}

/// ページを描く。画素数が`MAX_PAGE_PIXELS`を超える倍率は、収まるところまで下げる。
pub fn render_page(doc: &PdfDocument, index: usize, scale: f32) -> Result<RenderedPage, PdfError> {
    let scale = capped_scale(scale, doc.page_size(index)?);
    doc.render_page(index, scale)
}

/// 描いた画像が`MAX_PAGE_PIXELS`に収まる倍率。収まっていればそのまま。
fn capped_scale(scale: f32, (width, height): (f32, f32)) -> f32 {
    let pixels = width * height * scale * scale;
    if pixels.is_finite() && pixels > MAX_PAGE_PIXELS {
        (MAX_PAGE_PIXELS / (width * height)).sqrt()
    } else {
        scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PdfDocument {
        let path = format!(
            "{}/../pdf_core/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        PdfDocument::open(path).unwrap()
    }

    #[test]
    fn page_sizes_has_two_values_per_page() {
        let doc = fixture("two_pages.pdf");
        let sizes = page_sizes(&doc).unwrap();
        assert_eq!(sizes.len(), 4);
        assert_eq!((sizes[0], sizes[1]), doc.page_size(0).unwrap());
        assert_eq!((sizes[2], sizes[3]), doc.page_size(1).unwrap());
    }

    #[test]
    fn outline_rows_are_empty_without_an_outline() {
        assert_eq!(
            outline_rows(&fixture("two_pages.pdf")),
            OutlineRows::default()
        );
    }

    #[test]
    fn outline_rows_follow_display_order_with_depth() {
        let doc = fixture("with_outline.pdf");
        let rows = outline_rows(&doc);
        assert!(!rows.titles.is_empty());
        assert_eq!(rows.meta.len(), rows.titles.len() * 2);

        // 木をたどった結果と同じ順・同じ深さになる。
        fn walk(items: &[OutlineItem], depth: i32, out: &mut Vec<(String, i32, i32)>) {
            for item in items {
                let page = item.page.map_or(-1, |p| p as i32);
                out.push((item.title.clone(), depth, page));
                walk(&item.children, depth + 1, out);
            }
        }
        let mut expected = Vec::new();
        walk(doc.outline(), 0, &mut expected);
        let actual: Vec<_> = rows
            .titles
            .iter()
            .zip(rows.meta.chunks(2))
            .map(|(title, meta)| (title.clone(), meta[0], meta[1]))
            .collect();
        assert_eq!(actual, expected);
        assert!(
            rows.meta.chunks(2).any(|m| m[0] > 0),
            "the fixture has nested items"
        );
    }

    #[test]
    fn link_rows_match_the_links_of_the_page() {
        let doc = fixture("with_links.pdf");
        let mut seen_page = false;
        let mut seen_uri = false;
        for index in 0..doc.page_count() {
            let links = doc.page_links(index).unwrap();
            let rows = link_rows(&doc, index).unwrap();
            assert_eq!(rows.uris.len(), links.len());
            assert_eq!(rows.meta.len(), links.len() * 5);
            for ((link, meta), uri) in links.iter().zip(rows.meta.chunks(5)).zip(&rows.uris) {
                assert_eq!(meta[0], link.rect.x);
                assert_eq!(meta[3], link.rect.height);
                match &link.target {
                    LinkTarget::Page(page) => {
                        seen_page = true;
                        assert_eq!(meta[4], *page as f32);
                        assert!(uri.is_empty());
                    }
                    LinkTarget::Uri(target) => {
                        seen_uri = true;
                        assert_eq!(meta[4], -1.0);
                        assert_eq!(uri, target);
                    }
                }
            }
        }
        assert!(seen_page && seen_uri, "the fixture has both kinds of links");
    }

    #[test]
    fn link_rows_out_of_range_is_an_error() {
        let doc = fixture("two_pages.pdf");
        assert!(matches!(
            link_rows(&doc, 2),
            Err(PdfError::PageOutOfRange { .. })
        ));
    }

    #[test]
    fn capped_scale_keeps_small_scales() {
        assert_eq!(capped_scale(2.0, (600.0, 800.0)), 2.0);
    }

    #[test]
    fn capped_scale_lowers_large_scales_to_the_pixel_limit() {
        let size = (600.0, 800.0);
        let scale = capped_scale(10.0, size);
        assert!(scale < 10.0);
        let pixels = size.0 * size.1 * scale * scale;
        assert!((pixels - MAX_PAGE_PIXELS).abs() < 1000.0);
    }

    #[test]
    fn render_page_stays_within_the_pixel_limit() {
        let doc = fixture("two_pages.pdf");
        let page = render_page(&doc, 0, 20.0).unwrap();
        // 端数の切り上げの分だけ余裕を見る。
        assert!((page.width * page.height) as f32 <= MAX_PAGE_PIXELS * 1.01);
        assert_eq!(page.rgba.len(), (page.width * page.height * 4) as usize);
    }
}
