//! ページに描かれたQRコードを読み取り、URLならリンクにする。

use crate::{
    linkify::is_openable_url,
    links::{Link, LinkRect, LinkTarget},
    render::RenderedPage,
};

/// 読み取り用の画像の解像度(dpi)の目安。印刷用の小さなQRコードでも、1マスが数画素になる。
const QR_DPI: f32 = 150.0;
/// 読み取り用の画像の画素数の上限。大きな判のページで、メモリを使いすぎないようにする。
const MAX_PIXELS: f32 = 4_000_000.0;

/// 大きさ`(width, height)`(ポイント)のページを、読み取り用に描画する倍率。
pub(crate) fn render_scale((width, height): (f32, f32)) -> f32 {
    let limit = (MAX_PIXELS / (width * height)).sqrt();
    (QR_DPI / 72.0).min(limit)
}

/// `page`(`scale`は画素 / ポイント)の中の、URLが入ったQRコードを`Link`にして返す。
pub(crate) fn detect_qr_links(page: &RenderedPage, scale: f32) -> Vec<Link> {
    let (width, height) = (page.width as usize, page.height as usize);
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        let start = (y * width + x) * 4;
        luma(&page.rgba[start..start + 3])
    });
    image
        .detect_grids()
        .into_iter()
        .filter_map(|grid| {
            let (_, content) = grid.decode().ok()?;
            let url = content.trim();
            is_openable_url(url).then(|| Link {
                rect: bounding_rect(grid.bounds.map(|p| (p.x as f32, p.y as f32)), scale),
                target: LinkTarget::Uri(url.to_string()),
            })
        })
        .collect()
}

/// RGBの明るさ(BT.601の係数の整数近似)。
fn luma(rgb: &[u8]) -> u8 {
    let [r, g, b] = [rgb[0], rgb[1], rgb[2]].map(u32::from);
    ((r * 77 + g * 150 + b * 29) >> 8) as u8
}

/// 4つの角(画素)を覆う矩形を、表示座標(倍率1.0、ポイント)で返す。
fn bounding_rect(corners: [(f32, f32); 4], scale: f32) -> LinkRect {
    let mut min = (f32::INFINITY, f32::INFINITY);
    let mut max = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for (x, y) in corners {
        min = (min.0.min(x), min.1.min(y));
        max = (max.0.max(x), max.1.max(y));
    }
    LinkRect {
        x: min.0 / scale,
        y: min.1 / scale,
        width: (max.0 - min.0) / scale,
        height: (max.1 - min.1) / scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_pages_are_rendered_within_the_pixel_limit() {
        assert_eq!(render_scale((595.0, 842.0)), QR_DPI / 72.0);
        let (width, height) = (5000.0, 8000.0);
        let scale = render_scale((width, height));
        assert!(width * scale * height * scale <= MAX_PIXELS * 1.001);
    }

    #[test]
    fn tilted_corners_are_covered_in_points() {
        let rect = bounding_rect(
            [(20.0, 10.0), (40.0, 20.0), (30.0, 40.0), (10.0, 30.0)],
            2.0,
        );
        assert_eq!(
            (rect.x, rect.y, rect.width, rect.height),
            (5.0, 5.0, 15.0, 15.0)
        );
    }

    #[test]
    fn a_blank_page_has_no_qr_links() {
        let page = RenderedPage {
            width: 60,
            height: 40,
            rgba: vec![255; 60 * 40 * 4],
        };
        assert!(detect_qr_links(&page, 1.0).is_empty());
    }
}
