//! 画像ファイルをPDFにする。1つの画像を1ページにし、ページは余白なしで画像の大きさに合わせる。
//!
//! GPUIにもTypstにも依存しない。重い処理なので、アプリからはバックグラウンドで呼ぶ。

use std::{
    fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
};

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, metadata::Orientation};
use krilla::{
    Document,
    geom::{Size, Transform},
    image::Image,
    page::PageSettings,
};

/// 1画素の大きさ(ポイント)。96dpiとして扱う。
const POINTS_PER_PIXEL: f32 = 72.0 / 96.0;
/// PDFのページの一辺の上限(ポイント)。これより大きいページは、開けないビューアがある。
const MAX_PAGE_SIDE: f32 = 14_400.0;

#[derive(Debug, thiserror::Error)]
pub enum ImagePdfError {
    #[error("{} を読み込めません: {source}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{} を画像として読み込めません: {message}", path.display())]
    Decode { path: PathBuf, message: String },
    #[error("PDFを作れません: {0}")]
    Write(String),
}

/// `path`が、PDFにできる種類の画像か(拡張子で判断する)。
pub fn is_supported_image(path: &Path) -> bool {
    ImageFormat::from_path(path).is_ok_and(|format| format.reading_enabled())
}

/// `paths`の画像を、この順に1ページずつ並べたPDFを作る。
pub fn images_to_pdf(paths: &[impl AsRef<Path>]) -> Result<Vec<u8>, ImagePdfError> {
    let mut document = Document::new();
    for path in paths {
        let path = path.as_ref();
        let data = fs::read(path).map_err(|source| ImagePdfError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let page =
            load(data).and_then(|(image, orientation)| add_page(&mut document, image, orientation));
        page.map_err(|message| ImagePdfError::Decode {
            path: path.to_path_buf(),
            message,
        })?;
    }
    document
        .finish()
        .map_err(|error| ImagePdfError::Write(format!("{error:?}")))
}

/// `path`に`bytes`を書く。同じフォルダの一時ファイルに書いてから名前を変えるので、失敗しても
/// 書きかけのファイルは残らず、前の内容のまま(ビューアで開いていても壊れたものを見せない)。
pub fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "ファイル名がありません"))?;
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(file_name);
    temp_name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(temp_name);
    let result = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        fs::remove_file(&temp).ok();
    }
    result
}

/// 画像と、表示するときの向き(スマートフォンの写真などに付いている、EXIFの情報)を読む。
/// 種類は、拡張子ではなく中身で決める。
fn load(data: Vec<u8>) -> Result<(Image, Orientation), String> {
    let reader = ImageReader::new(Cursor::new(&data))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let format = reader.format();
    let mut decoder = reader.into_decoder().map_err(|error| error.to_string())?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let image = match format {
        // JPEGは圧縮されたまま埋め込む(画質が落ちず、展開しないのでメモリも使わない)。
        // PNGは、色の情報(ICCプロファイルや16bit)を保って埋め込む。
        Some(ImageFormat::Jpeg) => {
            drop(decoder);
            Image::from_jpeg(data.into(), true)?
        }
        Some(ImageFormat::Png) => {
            drop(decoder);
            Image::from_png(data.into(), true)?
        }
        _ => {
            let pixels = DynamicImage::from_decoder(decoder)
                .map_err(|error| error.to_string())?
                .into_rgba8();
            let (width, height) = pixels.dimensions();
            Image::from_rgba8(pixels.into_raw(), width, height)
        }
    };
    Ok((image, orientation))
}

/// `image`を`orientation`の向きに直して、ページいっぱいに描いたページを足す。
fn add_page(document: &mut Document, image: Image, orientation: Orientation) -> Result<(), String> {
    let (width, height) = image.size();
    let (width, height) = (width as f32, height as f32);
    let scale = POINTS_PER_PIXEL.min(MAX_PAGE_SIDE / width.max(height));
    // 掛け算の丸めで上限をわずかに超えないよう、最後にも抑える。
    let side = |pixels: f32| (pixels * scale).min(MAX_PAGE_SIDE);
    let (width, height) = (side(width), side(height));
    let (transform, turned) = orient(orientation, width, height);
    let (page_width, page_height) = if turned {
        (height, width)
    } else {
        (width, height)
    };
    let invalid_size = || "画像の大きさが正しくありません".to_string();
    let size = Size::from_wh(width, height).ok_or_else(invalid_size)?;
    let settings = PageSettings::from_wh(page_width, page_height).ok_or_else(invalid_size)?;

    let mut page = document.start_page_with(settings);
    let mut surface = page.surface();
    surface.push_transform(&transform);
    surface.draw_image(image, size);
    surface.pop();
    surface.finish();
    page.finish();
    Ok(())
}

/// 大きさ`(w, h)`で描いた画像を、`orientation`の向きに直す変換と、縦横が入れ替わるか。
fn orient(orientation: Orientation, w: f32, h: f32) -> (Transform, bool) {
    // 引数は (sx, ky, kx, sy, tx, ty)。x' = sx·x + kx·y + tx、y' = ky·x + sy·y + ty
    let row = Transform::from_row;
    match orientation {
        Orientation::NoTransforms => (Transform::identity(), false),
        Orientation::FlipHorizontal => (row(-1.0, 0.0, 0.0, 1.0, w, 0.0), false),
        Orientation::FlipVertical => (row(1.0, 0.0, 0.0, -1.0, 0.0, h), false),
        Orientation::Rotate180 => (row(-1.0, 0.0, 0.0, -1.0, w, h), false),
        Orientation::Rotate90 => (row(0.0, 1.0, -1.0, 0.0, h, 0.0), true),
        Orientation::Rotate270 => (row(0.0, -1.0, 1.0, 0.0, 0.0, w), true),
        Orientation::Rotate90FlipH => (row(0.0, 1.0, 1.0, 0.0, 0.0, 0.0), true),
        Orientation::Rotate270FlipH => (row(0.0, -1.0, -1.0, 0.0, h, w), true),
    }
}

#[cfg(test)]
mod tests {
    use image::{ImageEncoder as _, Rgb, RgbImage, codecs::jpeg::JpegEncoder};
    use pdf_core::PdfDocument;

    use super::*;

    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 255, 0];
    const BLUE: [u8; 3] = [0, 0, 255];
    const BLACK: [u8; 3] = [0, 0, 0];

    /// 四隅の区画の色がすべて違う、横長の画像(80x40)。
    fn quadrants() -> RgbImage {
        RgbImage::from_fn(80, 40, |x, y| {
            Rgb(match (x < 40, y < 20) {
                (true, true) => RED,
                (false, true) => GREEN,
                (true, false) => BLUE,
                (false, false) => BLACK,
            })
        })
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("image_pdf_{name}_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// PDFのページ`index`を元の画素数で描き、4つの区画の中心の色を、左上・右上・左下・右下の順に返す。
    fn drawn_quadrants(document: &PdfDocument, index: usize) -> [[u8; 3]; 4] {
        let page = document.render_page(index, 1.0 / POINTS_PER_PIXEL).unwrap();
        let at = |x: u32, y: u32| {
            let start = ((y * page.width + x) * 4) as usize;
            [0, 1, 2].map(|i| page.rgba[start + i])
        };
        let (w, h) = (page.width, page.height);
        [
            at(w / 4, h / 4),
            at(w * 3 / 4, h / 4),
            at(w / 4, h * 3 / 4),
            at(w * 3 / 4, h * 3 / 4),
        ]
    }

    #[track_caller]
    fn assert_close(actual: [[u8; 3]; 4], expected: [[u8; 3]; 4]) {
        let close = actual
            .iter()
            .flatten()
            .zip(expected.iter().flatten())
            .all(|(a, b)| a.abs_diff(*b) < 16);
        assert!(close, "{actual:?} != {expected:?}");
    }

    /// 向きの変換が、画像を実際に回したもの(`apply_orientation`)と一致する。
    #[test]
    fn every_orientation_matches_the_turned_pixels() {
        for exif in 1..=8 {
            let orientation = Orientation::from_exif(exif).unwrap();
            let mut turned = DynamicImage::ImageRgb8(quadrants());
            turned.apply_orientation(orientation);
            let turned = turned.into_rgb8();
            let (w, h) = turned.dimensions();
            let expected = [
                (w / 4, h / 4),
                (w * 3 / 4, h / 4),
                (w / 4, h * 3 / 4),
                (w * 3 / 4, h * 3 / 4),
            ]
            .map(|(x, y)| turned.get_pixel(x, y).0);

            let pixels = DynamicImage::ImageRgb8(quadrants()).into_rgba8();
            let mut document = Document::new();
            let image = Image::from_rgba8(pixels.into_raw(), 80, 40);
            add_page(&mut document, image, orientation).unwrap();
            let pdf = PdfDocument::from_bytes(document.finish().unwrap()).unwrap();
            assert_eq!(
                pdf.page_size(0).unwrap(),
                (w as f32 * POINTS_PER_PIXEL, h as f32 * POINTS_PER_PIXEL),
                "EXIF {exif}"
            );
            assert_close(drawn_quadrants(&pdf, 0), expected);
        }
    }

    #[test]
    fn a_photo_is_embedded_as_is_and_shown_upright() {
        // EXIFの向きだけを持つ、最小のTIFF構造。6は「時計回りに90度回して表示する」。
        let exif = [
            b"II*\0".as_slice(),
            &[8, 0, 0, 0],
            &[1, 0],
            &[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0],
            &[0, 0, 0, 0],
        ]
        .concat();
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut jpeg, 95);
        encoder.set_exif_metadata(exif).unwrap();
        encoder
            .write_image(&quadrants(), 80, 40, image::ExtendedColorType::Rgb8)
            .unwrap();
        let path = temp_dir("photo").join("photo.jpg");
        fs::write(&path, &jpeg).unwrap();

        let bytes = images_to_pdf(&[path]).unwrap();
        assert!(
            bytes.windows(jpeg.len()).any(|window| window == jpeg),
            "the JPEG was re-encoded"
        );
        let pdf = PdfDocument::from_bytes(bytes).unwrap();
        assert_eq!(pdf.page_size(0).unwrap(), (30.0, 60.0));
        assert_close(drawn_quadrants(&pdf, 0), [BLUE, RED, BLACK, GREEN]);
    }

    #[test]
    fn several_images_become_pages_in_order() {
        let dir = temp_dir("several");
        let mut paths = Vec::new();
        for (i, extension) in ["png", "bmp", "gif", "webp", "tiff"].iter().enumerate() {
            let path = dir.join(format!("{i}.{extension}"));
            let width = 80 + i as u32 * 20;
            let image = image::imageops::resize(
                &quadrants(),
                width,
                40,
                image::imageops::FilterType::Nearest,
            );
            image.save(&path).unwrap();
            assert!(is_supported_image(&path));
            paths.push(path);
        }
        let pdf = PdfDocument::from_bytes(images_to_pdf(&paths).unwrap()).unwrap();
        assert_eq!(pdf.page_count(), paths.len());
        for i in 0..paths.len() {
            let width = (80 + i * 20) as f32 * POINTS_PER_PIXEL;
            assert_eq!(pdf.page_size(i).unwrap(), (width, 30.0));
            assert_close(drawn_quadrants(&pdf, i), [RED, GREEN, BLUE, BLACK]);
        }
    }

    #[test]
    fn huge_images_fit_the_largest_page() {
        let mut document = Document::new();
        let image = Image::from_rgba8(vec![0; 40_000 * 4], 40_000, 1);
        add_page(&mut document, image, Orientation::NoTransforms).unwrap();
        let pdf = PdfDocument::from_bytes(document.finish().unwrap()).unwrap();
        let (width, _) = pdf.page_size(0).unwrap();
        assert!(width <= MAX_PAGE_SIDE, "{width}");
    }

    #[test]
    fn unreadable_files_are_named_in_the_error() {
        let path = temp_dir("broken").join("broken.png");
        fs::write(&path, "not an image").unwrap();
        let error = images_to_pdf(&[&path]).unwrap_err();
        assert!(matches!(error, ImagePdfError::Decode { .. }), "{error}");
        assert!(error.to_string().contains("broken.png"));

        let error = images_to_pdf(&[path.with_file_name("missing.png")]).unwrap_err();
        assert!(matches!(error, ImagePdfError::Read { .. }), "{error}");
    }

    #[test]
    fn writing_replaces_the_file_without_leaving_temporaries() {
        let dir = temp_dir("atomic");
        let path = dir.join("out.pdf");
        write_atomically(&path, b"one").unwrap();
        write_atomically(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["out.pdf"]);
        // 書けない場所なら、エラーになり一時ファイルも残らない。
        assert!(write_atomically(&dir.join("missing/out.pdf"), b"x").is_err());
    }

    #[test]
    fn only_readable_image_types_are_supported() {
        for name in [
            "a.png", "a.JPG", "a.jpeg", "a.webp", "a.gif", "a.bmp", "a.tif",
        ] {
            assert!(is_supported_image(Path::new(name)), "{name}");
        }
        for name in ["a.typ", "a.pdf", "a.svg", "a", "png"] {
            assert!(!is_supported_image(Path::new(name)), "{name}");
        }
    }
}
