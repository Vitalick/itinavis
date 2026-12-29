#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod actions;
mod addons;
mod administrator;
mod bookmarks;
mod commands;
mod controls;
mod editor;
mod file_slot;
mod icons;
mod launch;
mod linked;
mod menus;
mod migration;
mod plugin_settings;
mod preferences;
mod properties;
mod quick_view;
mod remote;
mod selection_tree;
mod settings;
mod sidebar_tree;
mod sql;
mod startup;
mod tabs;
mod terminal;
#[cfg(test)]
mod tests;
mod text_font;
mod transfer;
mod updates;
mod versions;
mod view;
#[cfg(all(test, target_os = "windows"))]
mod visual_check;
#[cfg(all(test, target_os = "linux"))]
mod visual_check {
    mod fonts;
}
mod workspace;

use actions::bind_keys;
use file_slot::FileSlot;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName, Selectable, Sizable, WindowExt,
        button::ButtonVariants,
        input::{InputEvent, InputState},
    },
    prelude::FluentBuilder,
    *,
};
use itinavis::{Axis as SplitAxis, Layout, PaneId, label};
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::{FilePane, PaneEvent};
use itinavis_ui_components::{Button, Input};
use itinavis_viewer::{Viewer, ViewerPlugin};
use itinavis_viewer_ui::PreviewPane;
use settings::Settings;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use terminal::Shell;
use workspace::{Workspace, workspace_options};

fn main() {
    updates::run_helper();
    itinavis_network_tls::install();
    itinavis_viewer::run_plugin_host();
    let mut restart = administrator::incoming().unwrap_or_else(|_| std::process::exit(2));
    let launch = match restart.as_ref() {
        Some(restart) => restart.configure().map(|path| (path, None)),
        None => startup::configure(),
    };
    let (path, expected_update) = launch.unwrap_or_else(|error| {
        eprintln!("Itinavis [--portable | --workspace DIR] [--server ID | [--] FOLDER]\n{error}");
        std::process::exit(2)
    });
    let instance = if restart.is_some() {
        None
    } else {
        match startup::Instance::launch(&path) {
            Ok(Some(instance)) => Some(instance),
            Ok(None) => return,
            Err(error) => {
                eprintln!("Itinavis: {error}");
                std::process::exit(2);
            }
        }
    };
    application().with_assets(icons::Icons).run(move |cx| {
        gpui_kit::init(cx);
        icons::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        startup::after_unlock(cx, move |gate, cx| {
            let initial_error = startup::initialize_profile().err().map(|e| e.to_string());
            terminal::ssh_log::start_cleanup(cx);
            itinavis_plugins::registry();
            bind_keys(cx);
            let (bounds, display_id) = restart
                .as_ref()
                .and_then(|r| r.bounds(cx))
                .unwrap_or_else(|| tabs::initial_bounds(cx));
            let startup_window = tabs::StartupWindow::new(bounds);
            let options = workspace_options(startup_window.bounds, display_id);
            gpui_kit::open_window(options, cx, move |window, cx| {
                let folder = Location {
                    source: Arc::new(LocalFiles),
                    path,
                };
                cx.activate(true);
                let (workspace, acknowledge) = if let Some(restart) = restart.take() {
                    restart.open(folder, window, cx)
                } else {
                    (cx.new(|cx| Workspace::new(folder, window, cx)), None)
                };
                if let Some(error) = initial_error {
                    workspace.update(cx, |w, _| w.settings_error = Some(error));
                }
                updates::set_automatic_checks(
                    workspace.read(cx).settings.automatic_update_checks,
                    cx,
                );
                updates::check_at_startup(expected_update, cx);
                let closing = workspace.downgrade();
                window.on_window_should_close(cx, move |win, cx| {
                    closing
                        .update(cx, |w, cx| w.request_exit(win, cx))
                        .unwrap_or(true)
                });
                let owner = workspace.downgrade();
                window.on_next_frame(move |win, cx| {
                    if let Some(gate) = gate {
                        let _ = gate.update(cx, |_, prompt, _| prompt.remove_window());
                    }
                    startup_window.restore_after_first_frame(win, cx);
                    if let Some(ack) = acknowledge {
                        let _ = owner.update(cx, |w, cx| {
                            w.resume_admin_open(win, cx);
                            if ack.ready().is_err() || startup::Instance::after_restart(cx).is_err()
                            {
                                cx.quit();
                            }
                        });
                        return;
                    }
                    if let Some(instance) = instance {
                        instance.listen(cx);
                    }
                    let _ = owner.update(cx, |w, cx| w.startup(win, cx));
                });
                workspace
            })
            .detach_and_log_err(cx);
        });
    });
}
