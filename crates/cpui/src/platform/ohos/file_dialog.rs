//! OpenHarmony 系统文件选择器适配。
//!
//! 文件对话框由 `@ohos.file.picker` 提供，ArkTS 侧已经通过
//! `openharmony-ability-plugin-files` 注册 `ohos.files` 插件；CPUI 只负责把
//! `FileDialog` 转成稳定的桥接请求，并把选择结果回送到自己的事件循环。

use std::{path::PathBuf, thread};

use futures_lite::future::block_on;
use napi_derive_ohos::napi;
use napi_ohos::Error;
use openharmony_ability::{AsyncBridge, BridgeCallOptions, BridgePlugin, impl_bridge_napi_type};
use winit::{platform::ohos::WindowExtOpenHarmony, window::Window};

use crate::{file_dialog::FileDialog, platform::Done};

#[napi(object)]
#[derive(Clone)]
struct DialogFilter {
    pub name: Option<String>,
    pub pattern: Option<String>,
}

#[napi(object)]
#[derive(Clone)]
struct DialogOptions {
    #[napi(js_name = "dialogType")]
    pub dialog_type: String,
    #[napi(js_name = "allowMany")]
    pub allow_many: bool,
    #[napi(js_name = "defaultLocation")]
    pub default_location: Option<String>,
    #[napi(js_name = "suggestedName")]
    pub suggested_name: Option<String>,
    pub filters: Vec<DialogFilter>,
    #[napi(js_name = "parentWindowId")]
    pub parent_window_id: Option<i64>,
}

#[napi(object)]
#[derive(Clone)]
struct DialogResponse {
    pub files: Vec<String>,
    pub filter: i32,
}

impl_bridge_napi_type!(DialogOptions, "ohos.files.DialogOptions");
impl_bridge_napi_type!(DialogResponse, "ohos.files.DialogResponse");

/// 将 CPUI 的扩展名列表转换成文件插件约定的分号分隔后缀。
///
/// `FileFilter` 对调用方暴露的是不带点的扩展名，而
/// `@ohos-rs/ability-plugin-files` 接收的同样是后缀（例如 `toml;yaml`），
/// 再由 ArkTS 侧转换为系统选择器的语法。这里不把 Windows 风格的
/// `*.toml` 传过桥，避免鸿蒙选择器把它当成字面量后缀。
fn picker_pattern(extensions: &[String]) -> Option<String> {
    let suffixes = extensions
        .iter()
        .filter_map(|extension| {
            let extension = extension.trim();
            let extension = extension
                .strip_prefix("*.")
                .or_else(|| extension.strip_prefix('.'))
                .unwrap_or(extension)
                .trim();
            (!extension.is_empty() && extension != "*").then_some(extension)
        })
        .collect::<Vec<_>>();
    (!suffixes.is_empty()).then(|| suffixes.join(";"))
}

struct FilesPlugin;

impl BridgePlugin for FilesPlugin {
    type Mode = AsyncBridge;

    const ID: &'static str = "ohos.files";
    const REQUIRED_CONTEXTS: &'static [openharmony_ability::BridgeContextRequirement] =
        &[openharmony_ability::BridgeContextRequirement::Ability];
}

pub(crate) fn show_file_dialog(window: &Window, dialog: FileDialog, done: Done) {
    let app = window.openharmony_app().clone();
    let Ok(bridge) = app.bridge() else {
        done(None);
        return;
    };
    let request = DialogOptions {
        dialog_type: match dialog.kind {
            crate::file_dialog::FileDialogKind::OpenFile => "open-file",
            crate::file_dialog::FileDialogKind::OpenFiles => "open-file",
            crate::file_dialog::FileDialogKind::OpenFolder => "open-folder",
            crate::file_dialog::FileDialogKind::SaveFile => "save-file",
        }
        .to_owned(),
        allow_many: dialog.kind == crate::file_dialog::FileDialogKind::OpenFiles,
        default_location: dialog.directory.map(|path| path.to_string_lossy().into_owned()),
        suggested_name: dialog.file_name,
        filters: dialog
            .filters
            .into_iter()
            .map(|filter| DialogFilter {
                name: Some(filter.name),
                pattern: picker_pattern(&filter.extensions),
            })
            .collect(),
        parent_window_id: Some(u64::from(window.id()) as i64),
    };
    thread::spawn(move || {
        let result = block_on(bridge.call_async::<FilesPlugin, _, DialogResponse>(
            "file-dialog",
            request,
            BridgeCallOptions::for_user_interaction(),
        ));
        match result {
            Ok(response) => done(Some(
                response.files.into_iter().map(PathBuf::from).collect(),
            )),
            Err(error) => {
                let _ = Error::from_reason(error.to_string());
                done(None);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::picker_pattern;

    #[test]
    fn picker_pattern_uses_suffixes_without_globs() {
        let extensions = vec!["toml".into(), ".yaml".into(), "*.json".into()];
        assert_eq!(
            picker_pattern(&extensions).as_deref(),
            Some("toml;yaml;json")
        );
    }

    #[test]
    fn picker_pattern_ignores_empty_extensions() {
        let extensions = vec!["".into(), "  ".into(), "*".into()];
        assert_eq!(picker_pattern(&extensions), None);
    }
}
