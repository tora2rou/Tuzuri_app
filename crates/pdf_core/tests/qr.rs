use pdf_core::{LinkTarget, PdfDocument, PdfError};

/// URLのQRコードと、ただの文字のQRコードが1つずつ描かれた、画像だけのページ。
const WITH_QR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/with_qr.pdf");
const TWO_PAGES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/two_pages.pdf");

#[test]
fn a_url_qr_code_becomes_a_link_over_the_code() {
    let doc = PdfDocument::open(WITH_QR).unwrap();
    assert!(doc.page_qr_links_if_ready(0).is_none());
    let links = doc.page_qr_links(0).unwrap();
    // 文字だけのQRコードは、開けないのでリンクにしない
    assert_eq!(links.len(), 1, "{links:?}");
    assert_eq!(
        links[0].target,
        LinkTarget::Uri("https://example.com/qr?from=pdf".to_string())
    );
    // 150dpiの画像の(224, 324)画素から150画素四方に描いてある(余白を除く)
    let rect = links[0].rect;
    for (actual, expected) in [
        (rect.x, 224.0 * 0.48),
        (rect.y, 324.0 * 0.48),
        (rect.width, 150.0 * 0.48),
        (rect.height, 150.0 * 0.48),
    ] {
        assert!((actual - expected).abs() < 3.0, "{rect:?}");
    }
    assert_eq!(doc.page_qr_links_if_ready(0), Some(links));
}

#[test]
fn a_page_without_qr_codes_has_no_qr_links() {
    let doc = PdfDocument::open(TWO_PAGES).unwrap();
    assert!(doc.page_qr_links(0).unwrap().is_empty());
}

#[test]
fn an_out_of_range_page_is_an_error() {
    let doc = PdfDocument::open(TWO_PAGES).unwrap();
    assert!(matches!(
        doc.page_qr_links(9),
        Err(PdfError::PageOutOfRange { index: 9, count: 2 })
    ));
    assert!(doc.page_qr_links_if_ready(9).is_none());
}
