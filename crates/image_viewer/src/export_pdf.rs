//! Writes image files out as a PDF, one image per page.

use std::path::{Path, PathBuf};

use anyhow::Result;
use gpui::{
    AppContext as _, AsyncWindowContext, Context, PromptLevel, TaskExt as _, WeakEntity, Window,
};
use image_pdf::{images_to_pdf, write_atomically};
use workspace::{Toast, Workspace, notifications::NotificationId};

use crate::{ExportPdf, ImageView};

pub(crate) fn register(workspace: &mut Workspace) {
    workspace.register_action(|workspace, _: &ExportPdf, window, cx| {
        let path = workspace
            .active_item_as::<ImageView>(cx)
            .and_then(|view| view.read(cx).image_item.read(cx).abs_path(cx));
        if let Some(path) = path.filter(|path| can_export(path)) {
            export_images(vec![path], window, cx);
        }
    });
}

/// Whether the image at `path` can be turned into a PDF (judged by its extension).
pub fn can_export(path: &Path) -> bool {
    image_pdf::is_supported_image(path)
}

/// Writes `images` out as one PDF, a page for each in this order, next to the first image and
/// named after it. Asks before replacing an existing file, and tells the user how it went.
pub fn export_images(images: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(output) = images.first().map(|first| first.with_extension("pdf")) else {
        return;
    };
    cx.spawn_in(window, async move |workspace, cx| {
        let toast = match write_pdf(images, output.clone(), cx).await {
            Ok(false) => return,
            Ok(true) => exported_toast(output, workspace.clone()),
            Err(error) => Toast::new(toast_id(), format!("Export failed: {error}")),
        };
        workspace
            .update(cx, |workspace, cx| workspace.show_toast(toast, cx))
            .ok();
    })
    .detach();
}

/// Returns `false` if the user chose to keep the existing file.
async fn write_pdf(
    images: Vec<PathBuf>,
    output: PathBuf,
    cx: &mut AsyncWindowContext,
) -> Result<bool> {
    let exists = cx
        .background_spawn({
            let output = output.clone();
            async move { output.exists() }
        })
        .await;
    if exists {
        let answer = cx.update(|window, cx| {
            window.prompt(
                PromptLevel::Warning,
                &format!("{} already exists. Replace it?", output.display()),
                None,
                &["Replace", "Cancel"],
                cx,
            )
        })?;
        if answer.await != Ok(0) {
            return Ok(false);
        }
    }
    cx.background_spawn(async move {
        write_atomically(&output, &images_to_pdf(&images)?)?;
        Ok(true)
    })
    .await
}

fn toast_id() -> NotificationId {
    NotificationId::unique::<ExportPdf>()
}

fn exported_toast(output: PathBuf, workspace: WeakEntity<Workspace>) -> Toast {
    Toast::new(toast_id(), format!("Exported {}", output.display()))
        .on_click("Open", move |window, cx| {
            workspace
                .update(cx, |workspace, cx| {
                    workspace
                        .open_abs_path(output.clone(), Default::default(), window, cx)
                        .detach_and_log_err(cx);
                })
                .ok();
        })
        .autohide()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use gpui::{Entity, TestAppContext, VisualTestContext};
    use project::Project;
    use workspace::AppState;

    use super::*;

    const PIXEL: &str = "P3\n1 1\n255\n255 0 0\n";

    /// A folder on the real disk (the PDF is written there) with two images in it.
    fn images(name: &str) -> Vec<PathBuf> {
        let dir = std::env::temp_dir().join(format!("export_images_{name}_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::remove_file(dir.join("a.pdf")).ok();
        ["a.ppm", "b.ppm"]
            .map(|file| {
                fs::write(dir.join(file), PIXEL).unwrap();
                dir.join(file)
            })
            .to_vec()
    }

    async fn open_workspace(
        cx: &mut TestAppContext,
    ) -> (Entity<Workspace>, &mut VisualTestContext) {
        let app_state = cx.update(|cx| {
            let app_state = AppState::test(cx);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            app_state
        });
        let project = Project::test(app_state.fs.clone(), [], cx).await;
        cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx))
    }

    fn export(workspace: &Entity<Workspace>, images: &[PathBuf], cx: &mut VisualTestContext) {
        workspace.update_in(cx, |_, window, cx| {
            export_images(images.to_vec(), window, cx)
        });
        cx.run_until_parked();
    }

    fn notified(workspace: &Entity<Workspace>, cx: &VisualTestContext) -> bool {
        workspace.read_with(cx, |workspace, _| workspace.has_notification(&toast_id()))
    }

    #[gpui::test]
    async fn images_become_one_pdf_next_to_the_first(cx: &mut TestAppContext) {
        let images = images("new");
        let (workspace, cx) = open_workspace(cx).await;
        export(&workspace, &images, cx);
        assert!(!cx.has_pending_prompt());
        let pdf = fs::read(images[0].with_extension("pdf")).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(notified(&workspace, cx));
    }

    #[gpui::test]
    async fn an_existing_pdf_is_replaced_only_after_asking(cx: &mut TestAppContext) {
        let images = images("existing");
        let output = images[0].with_extension("pdf");
        fs::write(&output, "previous").unwrap();
        let (workspace, cx) = open_workspace(cx).await;

        export(&workspace, &images, cx);
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(fs::read(&output).unwrap(), b"previous");
        assert!(!notified(&workspace, cx));

        export(&workspace, &images, cx);
        cx.simulate_prompt_answer("Replace");
        cx.run_until_parked();
        assert!(fs::read(&output).unwrap().starts_with(b"%PDF-"));
        assert!(notified(&workspace, cx));
    }

    #[gpui::test]
    async fn a_broken_image_is_reported(cx: &mut TestAppContext) {
        let images = images("broken");
        fs::write(&images[1], "nope").unwrap();
        let (workspace, cx) = open_workspace(cx).await;
        export(&workspace, &images, cx);
        assert!(!images[0].with_extension("pdf").exists());
        assert!(notified(&workspace, cx));
    }
}
