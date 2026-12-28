//! 文書の書き出し。`tuzuri export`(ウィンドウを出さないコマンド)と、アプリの中の書き出しの両方で使う。

use std::path::PathBuf;

use image_pdf::{images_to_pdf, is_supported_image, write_atomically};

use crate::{Compiled, Diagnostic, Failure, Level, compile_file, pdf_path_for};

/// 書き出す形式。今はPDFだけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Pdf,
}

impl Format {
    fn parse(name: &str) -> Result<Self, String> {
        match name.to_ascii_lowercase().as_str() {
            "pdf" => Ok(Self::Pdf),
            other => Err(format!("対応していない形式です: {other} (使えるのは pdf)")),
        }
    }
}

/// `tuzuri export`の引数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportArgs {
    /// 書き出すファイル。Typstの文書1つか、画像1つ以上(この順にページになる)。
    pub inputs: Vec<PathBuf>,
    /// 省略したら、入力と同じフォルダに拡張子を変えて書く。
    pub output: Option<PathBuf>,
    pub format: Format,
}

impl ExportArgs {
    /// 書き出し先。
    pub fn output_path(&self) -> PathBuf {
        match (&self.output, self.format) {
            (Some(output), _) => output.clone(),
            (None, Format::Pdf) => pdf_path_for(&self.inputs[0]),
        }
    }
}

pub const EXPORT_USAGE: &str = "\
使い方: tuzuri export <入力.typ> [-o <出力>] [--format pdf]
       tuzuri export <画像> [-o <出力>]
       tuzuri export <画像> <画像>... -o <出力>

画像 (PNG・JPEG・WebPなど) は、1つを1ページにします。複数なら、並べた順に1つのPDFにまとめます。

  -o, --output <出力>   書き出すファイル (省略すると、入力の拡張子を .pdf にしたもの)
  -f, --format <形式>   書き出す形式 (今は pdf だけ)
  -h, --help            この説明を出す";

/// `tuzuri export`の後ろの引数を読む。`Ok(None)`は`--help`。
pub fn parse_export_args(
    args: impl IntoIterator<Item = String>,
) -> Result<Option<ExportArgs>, String> {
    let mut inputs = Vec::new();
    let mut output = None;
    let mut format = Format::Pdf;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| {
            args.next()
                .ok_or_else(|| format!("{name} の後ろに値がありません"))
        };
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "-o" | "--output" => output = Some(PathBuf::from(value(&arg)?)),
            "-f" | "--format" => format = Format::parse(&value(&arg)?)?,
            _ if arg.starts_with("--output=") => {
                output = Some(PathBuf::from(&arg["--output=".len()..]))
            }
            _ if arg.starts_with("--format=") => format = Format::parse(&arg["--format=".len()..])?,
            _ if arg.starts_with('-') && arg != "-" => {
                return Err(format!("知らないオプションです: {arg}"));
            }
            _ => inputs.push(PathBuf::from(arg)),
        }
    }
    if inputs.is_empty() {
        return Err("入力のファイルを指定してください".to_string());
    }
    if inputs.len() > 1 {
        if let Some(other) = inputs.iter().find(|input| !is_supported_image(input)) {
            return Err(format!(
                "複数指定できるのは画像だけです: {}",
                other.display()
            ));
        }
        if output.is_none() {
            return Err("画像を複数指定するときは、-o で出力を指定してください".to_string());
        }
    }
    if let Some(output) = output.as_ref().filter(|output| inputs.contains(output)) {
        return Err(format!(
            "出力が入力と同じファイルです: {}",
            output.display()
        ));
    }
    Ok(Some(ExportArgs {
        inputs,
        output,
        format,
    }))
}

/// 書き出しに成功した結果。
#[derive(Debug)]
pub struct Exported {
    pub output: PathBuf,
    pub warnings: Vec<Diagnostic>,
}

/// `args`のとおりに書き出す。
pub fn export(args: &ExportArgs) -> Result<Exported, Failure> {
    let output = args.output_path();
    match args.format {
        Format::Pdf => {
            let compiled = if is_supported_image(&args.inputs[0]) {
                compile_images(&args.inputs)?
            } else {
                compile_file(&args.inputs[0])?
            };
            write_atomically(&output, &compiled.pdf).map_err(|error| Failure {
                errors: vec![Diagnostic::error(format!(
                    "{} に書き込めません: {error}",
                    output.display()
                ))],
                warnings: compiled.warnings.clone(),
                dependencies: compiled.dependencies.clone(),
            })?;
            Ok(Exported {
                output,
                warnings: compiled.warnings,
            })
        }
    }
}

fn compile_images(images: &[PathBuf]) -> Result<Compiled, Failure> {
    let dependencies = images.to_vec();
    match images_to_pdf(images) {
        Ok(pdf) => Ok(Compiled {
            pdf,
            warnings: Vec::new(),
            dependencies,
        }),
        Err(error) => Err(Failure {
            errors: vec![Diagnostic::error(error.to_string())],
            warnings: Vec::new(),
            dependencies,
        }),
    }
}

/// エラー・警告を、端末に出す形にする (`file:line:column: error: message` とヒント)。
pub fn format_diagnostic(diagnostic: &Diagnostic) -> String {
    let level = match diagnostic.severity {
        Level::Error => "error",
        Level::Warning => "warning",
    };
    let mut out = String::new();
    if let Some(file) = &diagnostic.file {
        out.push_str(file);
        if let (Some(line), Some(column)) = (diagnostic.line, diagnostic.column) {
            out.push_str(&format!(":{line}:{column}"));
        }
        out.push_str(": ");
    }
    out.push_str(&format!("{level}: {}", diagnostic.message));
    for hint in &diagnostic.hints {
        out.push_str(&format!("\n  hint: {hint}"));
    }
    out
}

/// `tuzuri export ...`を実行する。`args`は`export`の後ろの引数。終了コードを返す
/// (成功は0、文書のエラーは1、引数の誤りは2)。
pub fn run_export_command(args: impl IntoIterator<Item = String>) -> i32 {
    let args = match parse_export_args(args) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{EXPORT_USAGE}");
            return 0;
        }
        Err(message) => {
            eprintln!("{message}\n\n{EXPORT_USAGE}");
            return 2;
        }
    };
    match export(&args) {
        Ok(exported) => {
            for warning in &exported.warnings {
                eprintln!("{}", format_diagnostic(warning));
            }
            println!("{}", exported.output.display());
            0
        }
        Err(failure) => {
            for diagnostic in failure.errors.iter().chain(&failure.warnings) {
                eprintln!("{}", format_diagnostic(diagnostic));
            }
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::*;

    fn parse(args: &[&str]) -> Result<Option<ExportArgs>, String> {
        parse_export_args(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn arguments_are_parsed() {
        let args = parse(&["doc.typ"]).unwrap().unwrap();
        assert_eq!(args.inputs, [Path::new("doc.typ")]);
        assert_eq!(args.output_path(), Path::new("doc.pdf"));

        for options in [
            &["doc.typ", "-o", "out.pdf"][..],
            &["--output", "out.pdf", "doc.typ"],
            &["doc.typ", "--output=out.pdf", "--format=PDF"],
            &["-f", "pdf", "doc.typ", "-o", "out.pdf"],
        ] {
            let args = parse(options).unwrap().unwrap();
            assert_eq!(args.output_path(), Path::new("out.pdf"), "{options:?}");
            assert_eq!(args.format, Format::Pdf);
        }
        assert_eq!(parse(&["--help"]).unwrap(), None);
    }

    #[test]
    fn bad_arguments_are_explained() {
        assert!(parse(&[]).unwrap_err().contains("入力"));
        for inputs in [["a.typ", "b.typ"], ["a.png", "b.typ"]] {
            let error = parse(&[inputs[0], inputs[1], "-o", "out.pdf"]).unwrap_err();
            assert!(error.contains("画像だけ"), "{error}");
        }
        assert!(parse(&["a.png", "b.png"]).unwrap_err().contains("-o"));
        assert!(
            parse(&["a.png", "-o", "a.png"])
                .unwrap_err()
                .contains("同じファイル")
        );
        assert!(
            parse(&["a.typ", "-o"])
                .unwrap_err()
                .contains("値がありません")
        );
        assert!(
            parse(&["a.typ", "--format", "html"])
                .unwrap_err()
                .contains("html")
        );
        assert!(
            parse(&["a.typ", "--verbose"])
                .unwrap_err()
                .contains("--verbose")
        );
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("typst_export_{name}_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_document_is_exported_next_to_the_source() {
        let dir = temp_dir("next_to");
        fs::write(dir.join("doc.typ"), "= Hello").unwrap();
        let args = parse(&[dir.join("doc.typ").to_str().unwrap()])
            .unwrap()
            .unwrap();
        let exported = export(&args).unwrap();
        assert_eq!(exported.output, dir.join("doc.pdf"));
        assert!(fs::read(&exported.output).unwrap().starts_with(b"%PDF-"));
    }

    /// 1x1の画像(PPM)。
    const PIXEL: &str = "P3\n1 1\n255\n255 0 0\n";

    #[test]
    fn images_are_exported_as_one_pdf() {
        let dir = temp_dir("images");
        let (a, b) = (dir.join("a.ppm"), dir.join("b.ppm"));
        fs::write(&a, PIXEL).unwrap();
        fs::write(&b, PIXEL).unwrap();
        let (a, b) = (a.to_str().unwrap(), b.to_str().unwrap());

        let single = export(&parse(&[a]).unwrap().unwrap()).unwrap();
        assert_eq!(single.output, dir.join("a.pdf"));
        assert!(fs::read(&single.output).unwrap().starts_with(b"%PDF-"));

        let output = dir.join("both.pdf");
        let args = parse(&[a, b, "-o", output.to_str().unwrap()]);
        let both = export(&args.unwrap().unwrap()).unwrap();
        assert_eq!(both.output, output);
        assert!(output.is_file());
    }

    #[test]
    fn a_broken_image_is_reported() {
        let path = temp_dir("broken_image").join("bad.png");
        fs::write(&path, "nope").unwrap();
        let args = parse(&[path.to_str().unwrap()]).unwrap().unwrap();
        let failure = export(&args).unwrap_err();
        assert!(failure.errors[0].message.contains("bad.png"));
        assert!(!path.with_extension("pdf").exists());
    }

    #[test]
    fn a_broken_document_keeps_the_previous_output() {
        let dir = temp_dir("broken");
        let input = dir.join("doc.typ");
        let output = dir.join("out.pdf");
        fs::write(&output, b"previous").unwrap();
        fs::write(&input, "#unknown()").unwrap();
        let args = ExportArgs {
            inputs: vec![input],
            output: Some(output.clone()),
            format: Format::Pdf,
        };
        let failure = export(&args).unwrap_err();
        assert_eq!(failure.errors[0].line, Some(1));
        assert_eq!(fs::read(&output).unwrap(), b"previous");
    }

    #[test]
    fn diagnostics_are_printed_with_their_location_and_hints() {
        let diagnostic = Diagnostic {
            file: Some("main.typ".to_string()),
            line: Some(4),
            column: Some(2),
            hints: vec!["did you mean `text`?".to_string()],
            ..Diagnostic::error("unknown variable: txt".to_string())
        };
        assert_eq!(
            format_diagnostic(&diagnostic),
            "main.typ:4:2: error: unknown variable: txt\n  hint: did you mean `text`?"
        );
    }
}
