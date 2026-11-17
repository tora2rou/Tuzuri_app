//! Androidアプリから`pdf_core`を使うための共有ライブラリ。
//!
//! JNIの関数は`jni`クレートだけで書いてあり、Android以外(Unix)でもビルド・型検査できる。
//! ファイル記述子を受け取るので、Windowsでは変換の関数だけをビルドする。

#[cfg_attr(not(unix), allow(dead_code))]
mod export;
#[cfg(unix)]
mod jni_api;
