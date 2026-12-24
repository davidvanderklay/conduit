//! Exports and imports a profile. Follows `DataSettings` in the web app.

use super::{SettingsEvent, SettingsPage, migrate::MigrateSettings, problem, sections};
use crate::{
    api::{Api, ImportPreview, Profile},
    page::{card, section},
    preferences,
    select::select,
    theme::{self, alpha, icon},
    zoom::px,
};
use anyhow::{Context as _, Result, bail};
use gpui::{
    Context, Div, Entity, IntoElement, PathPromptOptions, Render, SharedString, WeakEntity, Window,
    div, prelude::*,
};
use serde_json::Value;
use std::{fs, path::Path, sync::Arc};

const MAX_IMPORT: u64 = 10 * 1024 * 1024;

pub struct DataSettings {
    api: Api,
    page: WeakEntity<SettingsPage>,
    profile: Arc<Profile>,
    migrate: Entity<MigrateSettings>,
    include_secrets: bool,
    import: Option<Import>,
    replace: bool,
    busy: bool,
    error: Option<SharedString>,
}

/// A file that was chosen and checked but not imported yet.
struct Import {
    file: String,
    data: Value,
    preview: ImportPreview,
}

impl DataSettings {
    pub fn new(
        api: Api,
        page: WeakEntity<SettingsPage>,
        profile: Arc<Profile>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (this, target) = (cx.weak_entity(), profile.clone());
        let migrate = {
            let (api, page) = (api.clone(), page.clone());
            cx.new(|cx| MigrateSettings::new(api, page, this, target, cx))
        };
        Self {
            api,
            page,
            profile,
            migrate,
            include_secrets: false,
            import: None,
            replace: false,
            busy: false,
            error: None,
        }
    }

    /// Runs `task` and shows its error. Leaving the page does not stop it.
    fn run<T: 'static>(
        &mut self,
        task: impl Future<Output = Result<T>> + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(value) => done(this, value, cx),
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn export(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let home = std::env::home_dir().unwrap_or_default();
        let name = file_name(&self.profile.name);
        let path = cx.prompt_for_new_path(&home, Some(&name));
        let (api, profile) = (self.api.clone(), self.profile.id.clone());
        let secrets = self.include_secrets;
        let files = cx.background_executor().clone();
        let task = async move {
            let Some(path) = path.await?? else {
                return Ok(());
            };
            let mut data = api.export(&profile, secrets).await?;
            data["preferences"] = serde_json::to_value(preferences::get())?;
            let write = move || {
                fs::write(&path, serde_json::to_vec_pretty(&data)?)
                    .with_context(|| format!("Could not write {}", path.display()))
            };
            files.spawn(async move { write() }).await
        };
        self.run(task, |_, (), _| {}, cx);
    }

    fn choose_import(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let (api, profile) = (self.api.clone(), self.profile.id.clone());
        let files = cx.background_executor().clone();
        let task = async move {
            let paths = paths.await??.unwrap_or_default();
            let Some(path) = paths.into_iter().next() else {
                return Ok(None);
            };
            let file = path.file_name().unwrap_or_default();
            let file = file.to_string_lossy().into_owned();
            let data = files.spawn(async move { read_import(&path) }).await?;
            let preview = api.preview_import(&profile, &data).await?;
            Ok(Some(Import {
                file,
                data,
                preview,
            }))
        };
        let done = |this: &mut Self, import: Option<Import>, _: &mut Context<Self>| {
            if import.is_some() {
                this.import = import;
            }
        };
        self.run(task, done, cx);
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        let Some(import) = &self.import else { return };
        let (api, profile) = (self.api.clone(), self.profile.id.clone());
        let data = import.data.clone();
        let mode = if self.replace { "replace" } else { "merge" };
        let task = async move {
            api.import(&profile, mode, &data).await?;
            Ok((api.accounts().await?, data))
        };
        // The app must hear of the change even when this page is gone.
        let page = self.page.upgrade();
        let done = move |this: &mut Self, (accounts, data): (_, Value), cx: &mut Context<Self>| {
            this.import = None;
            if let Some(values) = data["preferences"].as_object() {
                preferences::update(|preferences| preferences.import(values));
                cx.background_executor()
                    .spawn(async { preferences::save() })
                    .detach();
                cx.refresh_windows();
            }
            if let Some(page) = page {
                page.update(cx, |page, cx| {
                    page.profiles_changed(Arc::new(accounts), cx);
                    cx.emit(SettingsEvent::Imported);
                });
                // It may have another name now.
                this.profile = page.read(cx).profile.clone();
                let profile = this.profile.clone();
                this.migrate
                    .update(cx, |migrate, cx| migrate.set_profile(profile, cx));
            }
        };
        self.run(task, done, cx);
    }

    fn export_card(&self, cx: &mut Context<Self>) -> Div {
        let secrets = div()
            .id("include-secrets")
            .mt(px(16.))
            .max_w(px(672.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(24.))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.include_secrets = !this.include_secrets;
                cx.notify();
            }))
            .child(
                div()
                    .text_color(theme::zinc_200())
                    .child("Include add-on URLs")
                    .child(
                        div()
                            .mt(px(4.))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(theme::warning_300())
                            .child("URLs can contain credentials. Store this file securely."),
                    ),
            )
            .child(theme::switch(self.include_secrets));
        let label = icon_label("download", theme::zinc_100(), "Export profile");
        card()
            .p(px(20.))
            .text_size(px(14.))
            .line_height(px(20.))
            .child(div().text_color(theme::zinc_400()).child(
                "Exports include the profile, library, watch history, add-on order, and device \
                 preferences.",
            ))
            .child(secrets)
            .child(
                div().mt(px(20.)).flex().child(
                    theme::secondary_button("export", label)
                        .when(self.busy, |button| button.opacity(0.5))
                        .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                ),
            )
    }

    fn import_card(&self, cx: &mut Context<Self>) -> Div {
        let file = self.import.as_ref().map(|import| import.file.clone());
        let picker = div()
            .id("choose-import")
            .max_w(px(768.))
            .p(px(16.))
            .flex()
            .items_center()
            .gap(px(16.))
            .rounded(px(12.))
            .border_1()
            .border_dashed()
            .border_color(theme::zinc_700())
            .bg(alpha(theme::zinc_950(), 0.5))
            .cursor_pointer()
            .hover(|picker| {
                picker
                    .border_color(alpha(theme::amber_400(), 0.5))
                    .bg(alpha(theme::amber_400(), 0.03))
            })
            .on_click(cx.listener(|this, _, _, cx| this.choose_import(cx)))
            .child(
                div()
                    .size(px(44.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .bg(theme::zinc_800())
                    .child(icon("upload", px(19.)).text_color(theme::zinc_300())),
            )
            .child(
                super::labeled(
                    file.unwrap_or_else(|| "Choose a conduit export".into()),
                    "JSON files up to 10 MiB · changes are previewed first",
                    2.,
                )
                .flex_1(),
            )
            .child(
                div()
                    .px(px(16.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(theme::zinc_800())
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_200())
                    .child("Browse"),
            );
        let preview = self.import.as_ref().map(|import| {
            let ImportPreview {
                profile,
                counts,
                importable_addons,
                warnings,
            } = &import.preview;
            let collections = counts.collections;
            let collections = collections.map(|count| format!(" · {count} collections"));
            let summary = format!(
                "{} library · {} history · {importable_addons}/{} add-ons importable{}",
                counts.library,
                counts.progress,
                counts.addons,
                collections.unwrap_or_default()
            );
            let this = cx.entity();
            let modes = vec!["Merge with existing".into(), "Replace existing".into()];
            let chosen = usize::from(self.replace);
            let mode = select(
                "import-mode",
                modes,
                chosen,
                self.busy,
                move |index, _, cx| {
                    this.update(cx, |this, cx| {
                        this.replace = index == 1;
                        cx.notify();
                    });
                },
            );
            let label = |color| icon_label("upload", color, "Import profile");
            let button = if self.replace {
                theme::destructive_button("import", label(theme::red_200()))
            } else {
                theme::button("import", label(theme::zinc_950()))
            };
            let warnings = warnings.iter().map(|warning| {
                div()
                    .mt(px(8.))
                    .text_color(theme::warning_300())
                    .child(warning.clone())
            });
            div()
                .mt(px(20.))
                .max_w(px(768.))
                .p(px(16.))
                .rounded(px(12.))
                .border_1()
                .border_color(theme::zinc_800())
                .bg(theme::zinc_950())
                .text_size(px(14.))
                .line_height(px(20.))
                .child(div().font_weight(theme::MEDIUM).child(profile.name.clone()))
                .child(
                    div()
                        .mt(px(4.))
                        .text_color(theme::zinc_400())
                        .child(summary),
                )
                .children(warnings)
                .child(
                    div()
                        .mt(px(16.))
                        .flex()
                        .gap(px(12.))
                        .child(mode.flex_none())
                        .child(
                            button
                                .when(self.busy, |button| button.opacity(0.5))
                                .on_click(cx.listener(|this, _, _, cx| this.import(cx))),
                        ),
                )
        });
        card().p(px(20.)).child(picker).children(preview)
    }
}

/// What a button with an icon before its text holds. GPUI's icons do not take
/// over the color of the text around them.
pub fn icon_label(glyph: &'static str, color: gpui::Rgba, label: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon(glyph, px(15.)).text_color(color))
        .child(label)
}

/// `Movie night!` becomes `conduit-Movie-night.json`.
fn file_name(profile: &str) -> String {
    let mut name = String::new();
    for c in profile.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            name.push(c);
        } else if !name.ends_with('-') {
            name.push('-');
        }
    }
    let name = name.trim_matches('-');
    let name = if name.is_empty() { "profile" } else { name };
    format!("conduit-{name}.json")
}

fn read_import(path: &Path) -> Result<Value> {
    let size = fs::metadata(path).context("Could not read the file")?.len();
    if size > MAX_IMPORT {
        bail!("Import exceeds the 10 MiB limit");
    }
    let text = fs::read(path).context("Could not read the file")?;
    serde_json::from_slice(&text).context("This is not a JSON file")
}

impl Render for DataSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sections([
            section(
                "Migrate",
                "Bring a Stremio account or Nuvio profile into this profile.",
                div(),
                card().child(self.migrate.clone()),
            ),
            section(
                "Export",
                "Move this profile between conduit servers.",
                div(),
                self.export_card(cx),
            ),
            section(
                "Import",
                "Preview changes before applying them.",
                div(),
                self.import_card(cx),
            ),
        ])
        .children(self.error.as_ref().map(problem))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_are_named_after_the_profile() {
        assert_eq!(file_name("Sam"), "conduit-Sam.json");
        assert_eq!(file_name(" Movie night! "), "conduit-Movie-night.json");
        assert_eq!(file_name("Élise"), "conduit-lise.json");
        assert_eq!(file_name("日本"), "conduit-profile.json");
    }
}
