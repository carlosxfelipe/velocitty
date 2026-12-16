mod app_state;
mod assets;
mod config;
mod custom_tabs;
mod dialogs;
mod i18n;
mod palette;
mod preferences;
mod shell;
mod terminal_backend;
mod terminal_view;
mod text_input;
mod window;

use std::path::PathBuf;

use gpui::{
    App, AppContext, Bounds, Menu, MenuItem, SystemMenuType, WindowBounds, WindowOptions,
    prelude::*, px, size,
};
use gpui_platform::application;

use crate::app_state::{
    AppState, CloseTab, NewTab, NewWindow, OpenAbout, OpenPreferences, OpenShortcuts, QuitApp,
    apply_app_appearance, register_keybindings, spawn_new_window,
};
use crate::assets::VelocittyAssets;
use crate::config::home_dir;
use crate::custom_tabs::CustomTabEntry;
use crate::i18n::tr;

struct CliOptions {
    cwd: Option<String>,
    title: Option<String>,
    command: Option<Vec<String>>,
    new_window: bool,
    new_tab: bool,
}

fn parse_cli(args: &[String]) -> CliOptions {
    let mut cwd: Option<String> = None;
    let mut title: Option<String> = None;
    let mut command: Option<Vec<String>> = None;
    let mut new_window = false;
    let mut new_tab = false;

    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        if arg == "-e" || arg == "--command" || arg == "--" {
            let rest = &args[i + 1..];
            if !rest.is_empty() {
                if arg != "--" && rest.len() == 1 {
                    command = shell_words::split(&rest[0]).ok().filter(|v| !v.is_empty());
                } else {
                    command = Some(rest.to_vec());
                }
            }
            break;
        } else if let Some(val) = arg.strip_prefix("--command=") {
            let mut cmd = shell_words::split(val).unwrap_or_else(|_| vec![val.to_string()]);
            cmd.extend(args[i + 1..].iter().cloned());
            if !cmd.is_empty() {
                command = Some(cmd);
            }
            break;
        } else if (arg == "-d" || arg == "--working-directory") && i + 1 < args.len() {
            cwd = Some(args[i + 1].clone());
            i += 2;
            continue;
        } else if let Some(val) = arg.strip_prefix("--working-directory=") {
            cwd = Some(val.to_string());
        } else if (arg == "-T" || arg == "--title") && i + 1 < args.len() {
            title = Some(args[i + 1].clone());
            i += 2;
            continue;
        } else if let Some(val) = arg.strip_prefix("--title=") {
            title = Some(val.to_string());
        } else if arg == "--new-window" {
            new_window = true;
        } else if arg == "--tab" {
            new_tab = true;
        }
        i += 1;
    }

    let resolved_cwd = cwd.map(|c| {
        let p = PathBuf::from(&c);
        if p.is_absolute() {
            c
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| home_dir())
                .join(p)
                .to_string_lossy()
                .into_owned()
        }
    });

    CliOptions {
        cwd: resolved_cwd,
        title,
        command,
        new_window,
        new_tab,
    }
}

fn setup_app_menus(cx: &mut App) {
    cx.set_menus([
        Menu::new("Velocitty").items([
            MenuItem::action(tr("About"), OpenAbout),
            MenuItem::separator(),
            MenuItem::action(tr("Preferences"), OpenPreferences),
            MenuItem::action(tr("Keyboard Shortcuts"), OpenShortcuts),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(tr("Quit"), QuitApp),
        ]),
        Menu::new(tr("Shell")).items([
            MenuItem::action(tr("New Tab"), NewTab),
            MenuItem::action(tr("New Window"), NewWindow),
            MenuItem::separator(),
            MenuItem::action(tr("Close Tab"), CloseTab),
        ]),
    ]);
}

fn open_startup_tabs_window(cx: &mut App) -> bool {
    let entries: Vec<CustomTabEntry> = {
        let state = cx.global_mut::<AppState>();
        if state.launched {
            return false;
        }
        state.launched = true;
        state
            .custom_tabs
            .entries
            .iter()
            .filter(|e| e.startup)
            .cloned()
            .collect()
    };
    if entries.is_empty() {
        return false;
    }

    let (cols, rows, win_id) = {
        let state = cx.global_mut::<AppState>();
        (
            state.settings.default_columns,
            state.settings.default_rows,
            state.alloc_window_id(),
        )
    };
    let approx_w = (cols as f32 * 8.4 + 28.0).clamp(520.0, 1400.0);
    let approx_h = (rows as f32 * 18.0 + 82.0).clamp(360.0, 960.0);
    let bounds = Bounds::centered(None, size(px(approx_w), px(approx_h)), cx);

    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("Velocitty".into()),
                appears_transparent: true,
                traffic_light_position: Some(gpui::point(px(12.0), px(12.0))),
            }),
            ..Default::default()
        },
        move |window, cx| {
            let entity = cx.new(|cx| {
                let mut win = window::TermWindow::new(win_id, window, cx);
                win.open_startup_entries(&entries, window, cx);
                win
            });
            cx.global_mut::<AppState>()
                .windows
                .push(entity.downgrade());
            entity
        },
    )
    .detach_and_log_err(cx);
    true
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cli = parse_cli(&args);

    application().with_assets(VelocittyAssets).run(move |cx: &mut App| {
        cx.set_global(AppState::new());
        apply_app_appearance(cx);
        register_keybindings(cx);
        setup_app_menus(cx);

        cx.on_action(|_: &QuitApp, cx| {
            let weak_windows = cx.global::<AppState>().windows.clone();
            for weak in weak_windows {
                let _ = weak.update(cx, |win, cx| {
                    win.record_all_tabs(cx);
                    win.hangup_all_tabs(cx);
                });
            }
            cx.quit();
        });
        cx.on_action(|_: &NewWindow, cx| {
            spawn_new_window(None, None, None, cx);
        });
        cx.on_action(|_: &OpenPreferences, cx| {
            app_state::open_preferences_window(cx);
        });
        cx.on_action(|_: &OpenShortcuts, cx| {
            app_state::open_shortcuts_window(cx);
        });
        cx.on_action(|_: &OpenAbout, cx| {
            app_state::open_about_window(cx);
        });

        let opened_startup = open_startup_tabs_window(cx);
        if !opened_startup || cli.new_window || cli.new_tab || cli.command.is_some() || cli.cwd.is_some() {
            spawn_new_window(cli.command, cli.cwd, cli.title, cx);
        }
        cx.activate(true);
    });
}
