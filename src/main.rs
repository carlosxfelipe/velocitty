mod ai;
mod app_state;
mod assets;
mod config;
mod custom_tabs;
mod dialogs;
mod fonts;
mod i18n;
mod native_menu;
mod palette;
mod preferences;
mod shell;
mod split_pane;
mod terminal_backend;
mod terminal_view;
mod text_input;
mod window;

use gpui::{App, AppContext, Menu, MenuItem, SystemMenuType, prelude::*};
use gpui_platform::application;

use crate::app_state::{
    APP_ID, AppState, CloseTab, NewTab, NewWindow, OpenAbout, OpenPreferences, OpenShortcuts,
    OpenSkillLauncher, QuitApp, apply_app_appearance, register_keybindings, spawn_new_window,
    term_window_options,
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
    workspace_roots: Vec<String>,
    context: Option<String>,
    agent: Option<String>,
}

fn resolve_cli_path(raw: &str) -> String {
    let p = crate::ai::projects::expand_tilde(raw);
    if p.is_absolute() {
        p.to_string_lossy().into_owned()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| home_dir())
            .join(p)
            .to_string_lossy()
            .into_owned()
    }
}

fn parse_cli(args: &[String]) -> CliOptions {
    let mut cwd: Option<String> = None;
    let mut title: Option<String> = None;
    let mut command: Option<Vec<String>> = None;
    let mut new_window = false;
    let mut new_tab = false;
    let mut workspace_roots: Vec<String> = Vec::new();
    let mut context: Option<String> = None;
    let mut agent: Option<String> = None;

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
        } else if (arg == "--workspace-root" || arg == "--contexts-root") && i + 1 < args.len() {
            workspace_roots.push(resolve_cli_path(&args[i + 1]));
            i += 2;
            continue;
        } else if let Some(val) = arg
            .strip_prefix("--workspace-root=")
            .or_else(|| arg.strip_prefix("--contexts-root="))
        {
            workspace_roots.push(resolve_cli_path(val));
        } else if (arg == "--context" || arg == "--project") && i + 1 < args.len() {
            context = Some(args[i + 1].clone());
            i += 2;
            continue;
        } else if let Some(val) = arg
            .strip_prefix("--context=")
            .or_else(|| arg.strip_prefix("--project="))
        {
            context = Some(val.to_string());
        } else if arg == "--agent" && i + 1 < args.len() {
            agent = Some(args[i + 1].clone());
            i += 2;
            continue;
        } else if let Some(val) = arg.strip_prefix("--agent=") {
            agent = Some(val.to_string());
        } else if arg == "--new-window" {
            new_window = true;
        } else if arg == "--tab" {
            new_tab = true;
        }
        i += 1;
    }

    let resolved_cwd = cwd.map(|c| resolve_cli_path(&c));

    CliOptions {
        cwd: resolved_cwd,
        title,
        command,
        new_window,
        new_tab,
        workspace_roots,
        context,
        agent,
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
            MenuItem::action(tr("Skill Launcher"), OpenSkillLauncher),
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
    let options = term_window_options(cols, rows, cx);

    cx.open_window(options, move |window, cx| {
        app_state::apply_window_text_scale(window, cx);
        let entity = cx.new(|cx| {
            let mut win = window::TermWindow::new(win_id, window, cx);
            win.open_startup_entries(&entries, window, cx);
            win
        });
        cx.global_mut::<AppState>().windows.push(entity.downgrade());
        entity
    })
    .detach_and_log_err(cx);
    true
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("agent-hook") {
        std::process::exit(ai::hooks::run_agent_hook_cli(&args));
    }
    let cli = parse_cli(&args);

    let app = application().with_assets(VelocittyAssets);
    app.on_reopen(|cx| {
        let windows = cx.windows();
        if windows.is_empty() {
            spawn_new_window(None, None, None, cx);
        } else {
            for handle in windows {
                let _ = handle.update(cx, |_, window, _| {
                    app_state::activate_and_deminiaturize(window);
                });
            }
        }
        cx.activate(true);
    });
    app.run(move |cx: &mut App| {
        cx.set_app_identity(APP_ID, "Velocitty");
        fonts::setup(cx);
        let mut state = AppState::new();
        state.cli_workspace_roots = cli.workspace_roots;
        state.cli_project_query = cli.context;
        state.cli_agent_override = cli.agent.as_deref().and_then(ai::AgentProfile::parse);
        if !state.cli_workspace_roots.is_empty() || state.cli_project_query.is_some() {
            state.settings.ai_enabled = true;
            state.settings.ai_sidebar_enabled = true;
            state.settings.ai_sidebar_open = true;
        }
        cx.set_global(state);
        #[cfg(not(target_os = "macos"))]
        cx.set_prompt_builder(dialogs::render_themed_prompt);
        apply_app_appearance(cx);
        let (tx, rx) = async_channel::unbounded();
        preferences::observe_system_colors(tx);
        cx.spawn(async move |cx| {
            while let Ok(event) = rx.recv().await {
                let _ = cx.update(|cx| match event {
                    preferences::SystemAppearanceEvent::AccentColorChanged => {
                        #[cfg(target_os = "macos")]
                        app_state::refresh_system_accent_windows(cx);
                    }
                    preferences::SystemAppearanceEvent::TextScaleChanged => {
                        app_state::refresh_all_windows_text_scale(cx);
                    }
                });
            }
        })
        .detach();
        cx.on_text_scale_factor_change(|cx| {
            #[cfg(target_os = "linux")]
            preferences::set_cached_text_scale_factor(cx.text_scale_factor());
            app_state::refresh_all_windows_text_scale(cx);
        })
        .detach();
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
        if !opened_startup
            || cli.new_window
            || cli.new_tab
            || cli.command.is_some()
            || cli.cwd.is_some()
        {
            spawn_new_window(cli.command, cli.cwd, cli.title, cx);
        }
        cx.activate(true);
    });
}
