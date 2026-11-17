//! Kotlinの`NativePdf`から呼ばれる関数。文書は`open`が返すハンドル(ポインタ)で指す。
//!
//! 失敗はJavaの例外にして返す(読み込みの失敗は`IOException`、それ以外は`RuntimeException`)。
//! ハンドルを`close`したあとに使わないこと・`close`と他の呼び出しを同時に行わないことは、
//! Kotlin側(`PdfDocument`)が保証する。

use std::{
    any::Any,
    fs::File,
    os::fd::FromRawFd,
    panic::{AssertUnwindSafe, catch_unwind},
};

use jni::{
    JNIEnv,
    objects::{JClass, JIntArray, JObject},
    sys::{jbyteArray, jfloatArray, jint, jintArray, jlong, jobjectArray},
};
use pdf_core::{PdfDocument, PdfError};

use crate::export;

/// 呼び出しの失敗。
enum Failure {
    Pdf(PdfError),
    /// JNIの呼び出しの失敗。Java側の例外がすでに立っていることがある。
    Jni(jni::errors::Error),
    Message(&'static str),
}

impl From<PdfError> for Failure {
    fn from(error: PdfError) -> Self {
        Self::Pdf(error)
    }
}

impl From<jni::errors::Error> for Failure {
    fn from(error: jni::errors::Error) -> Self {
        Self::Jni(error)
    }
}

/// `body`を実行し、失敗やパニックをJavaの例外に変える。そのときは`fallback`を返す
/// (例外が立っているので、Java側はこの値を見ない)。
fn guard<'local, T>(
    env: &mut JNIEnv<'local>,
    fallback: T,
    body: impl FnOnce(&mut JNIEnv<'local>) -> Result<T, Failure>,
) -> T {
    let (class, message) = match catch_unwind(AssertUnwindSafe(|| body(env))) {
        Ok(Ok(value)) => return value,
        Ok(Err(Failure::Pdf(error))) => {
            let class = match error {
                PdfError::Io(_) | PdfError::Load(_) => "java/io/IOException",
                _ => "java/lang/RuntimeException",
            };
            (class, error.to_string())
        }
        Ok(Err(Failure::Jni(error))) => ("java/lang/RuntimeException", error.to_string()),
        Ok(Err(Failure::Message(message))) => ("java/lang/IllegalStateException", message.into()),
        Err(panic) => ("java/lang/RuntimeException", panic_message(panic.as_ref())),
    };
    // すでに例外が立っているとき(JNIの呼び出しが投げたとき)は、それをそのまま返す。
    if !env.exception_check().unwrap_or(false) {
        let _ = env.throw_new(class, message);
    }
    fallback
}

fn panic_message(panic: &(dyn Any + Send)) -> String {
    let detail = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown");
    format!("pdf_android panicked: {detail}")
}

/// ハンドルから文書を取り出す。
///
/// # Safety
/// `handle`は`open`が返した値で、まだ`close`されていないこと。
unsafe fn document<'a>(handle: jlong) -> Result<&'a PdfDocument, Failure> {
    // SAFETY: 呼び出し側の約束により、nullでなければ生きている`PdfDocument`を指す。
    unsafe { (handle as *const PdfDocument).as_ref() }.ok_or(Failure::Message("document is closed"))
}

fn page_index(index: jint) -> Result<usize, Failure> {
    usize::try_from(index).map_err(|_| Failure::Message("negative page index"))
}

/// 文字列の配列を作る。目次は数万項目になりうるので、ローカル参照は1つずつ手放す。
fn string_array(env: &mut JNIEnv<'_>, strings: &[String]) -> Result<jobjectArray, Failure> {
    let length = jint::try_from(strings.len()).map_err(|_| Failure::Message("too many strings"))?;
    let array = env.new_object_array(length, "java/lang/String", JObject::null())?;
    for (index, string) in strings.iter().enumerate() {
        let value = env.new_string(string)?;
        env.set_object_array_element(&array, index as jint, &value)?;
        env.delete_local_ref(value)?;
    }
    Ok(array.into_raw())
}

fn float_array(env: &mut JNIEnv<'_>, values: &[f32]) -> Result<jfloatArray, Failure> {
    let length = jint::try_from(values.len()).map_err(|_| Failure::Message("too many values"))?;
    let array = env.new_float_array(length)?;
    env.set_float_array_region(&array, 0, values)?;
    Ok(array.into_raw())
}

fn int_array(env: &mut JNIEnv<'_>, values: &[i32]) -> Result<jintArray, Failure> {
    let length = jint::try_from(values.len()).map_err(|_| Failure::Message("too many values"))?;
    let array = env.new_int_array(length)?;
    env.set_int_array_region(&array, 0, values)?;
    Ok(array.into_raw())
}

/// ファイル記述子からPDFを開き、ハンドルを返す。記述子の所有権を受け取る(失敗しても閉じる)。
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_tora2rou_chihayaburu_NativePdf_open<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    fd: jint,
) -> jlong {
    guard(&mut env, 0, |_| {
        if fd < 0 {
            return Err(Failure::Message("invalid file descriptor"));
        }
        // SAFETY: Kotlin側が`detachFd`で手放した記述子で、ほかに持ち主はいない。
        let file = unsafe { File::from_raw_fd(fd) };
        let document = PdfDocument::from_file(file)?;
        Ok(Box::into_raw(Box::new(document)) as jlong)
    })
}

/// 文書を閉じる。以後、このハンドルは使えない。
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_tora2rou_chihayaburu_NativePdf_close<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    guard(&mut env, (), |_| {
        let pointer = handle as *mut PdfDocument;
        if !pointer.is_null() {
            // SAFETY: `open`が`Box::into_raw`で作ったポインタで、Kotlin側が一度だけ閉じる。
            drop(unsafe { Box::from_raw(pointer) });
        }
        Ok(())
    })
}

/// 全ページのサイズ。`[幅, 高さ]`をページ順に並べる(ポイント単位)。
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_tora2rou_chihayaburu_NativePdf_pageSizes<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jfloatArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        // SAFETY: ハンドルの有効性はKotlin側が保証する(モジュールの説明を参照)。
        let document = unsafe { document(handle) }?;
        float_array(env, &export::page_sizes(document)?)
    })
}

/// ページを`scale`倍(1.0 = 72dpi)で描き、RGBA8の画素を返す。画像の幅と高さを`size`に書く。
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_tora2rou_chihayaburu_NativePdf_renderPage<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    index: jint,
    scale: f32,
    size: JIntArray<'local>,
) -> jbyteArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        // SAFETY: ハンドルの有効性はKotlin側が保証する。
        let document = unsafe { document(handle) }?;
        let page = export::render_page(document, page_index(index)?, scale)?;
        env.set_int_array_region(&size, 0, &[page.width as jint, page.height as jint])?;
        Ok(env.byte_array_from_slice(&page.rgba)?.into_raw())
    })
}

/// 目次の題。表示する順に並ぶ。
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_tora2rou_chihayaburu_NativePdf_outlineTitles<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jobjectArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        // SAFETY: ハンドルの有効性はKotlin側が保証する。
        let document = unsafe { document(handle) }?;
        string_array(env, &export::outline_rows(document).titles)
    })
}

/// 目次の`[深さ, ページ(無ければ-1)]`の並び。`outlineTitles`と同じ順。
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_tora2rou_chihayaburu_NativePdf_outlineMeta<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jintArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        // SAFETY: ハンドルの有効性はKotlin側が保証する。
        let document = unsafe { document(handle) }?;
        int_array(env, &export::outline_rows(document).meta)
    })
}

/// ページのリンクの`[x, y, 幅, 高さ, ページ(URIなら-1)]`の並び。
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_tora2rou_chihayaburu_NativePdf_linkMeta<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    index: jint,
) -> jfloatArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        // SAFETY: ハンドルの有効性はKotlin側が保証する。
        let document = unsafe { document(handle) }?;
        float_array(env, &export::link_rows(document, page_index(index)?)?.meta)
    })
}

/// ページのリンクのURI(ページへのリンクは空文字列)。`linkMeta`と同じ順。
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_tora2rou_chihayaburu_NativePdf_linkUris<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    index: jint,
) -> jobjectArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        // SAFETY: ハンドルの有効性はKotlin側が保証する。
        let document = unsafe { document(handle) }?;
        string_array(env, &export::link_rows(document, page_index(index)?)?.uris)
    })
}
