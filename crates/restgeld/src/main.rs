//! restgeld desktop application: argument parsing and startup.
// No console window next to the app on Windows; debug builds keep it for the log (design D13).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

use anyhow::{Context as _, bail};
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use restgeld::{
    app::{APP_ID, APP_NAME, AppEnv, RestgeldApp, requested_decorations},
    assets,
    banking::BankService,
    i18n::Language,
    settings::SettingsFile,
    theme::ThemeId,
};
use restgeld_store::paths;

#[derive(Debug, Default)]
struct Args {
    data_dir: Option<PathBuf>,
    demo: bool,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> anyhow::Result<Args> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => out.data_dir = Some(args.next().context("--data-dir needs a path")?.into()),
            s if s.starts_with("--data-dir=") => out.data_dir = Some(s["--data-dir=".len()..].into()),
            "--demo" => out.demo = true,
            "-V" | "--version" => {
                println!("restgeld {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "-h" | "--help" => {
                println!(
                    "restgeld {}: how much money is free to spend, from your bank account history",
                    env!("CARGO_PKG_VERSION")
                );
                println!();
                println!("restgeld [--data-dir <path>] [--demo]");
                println!();
                println!("  --data-dir <path>  keep the database and settings in <path>");
                println!("  --demo             start with made-up example data in a temporary folder");
                println!("                     (your data stays untouched)");
                println!("  -V, --version      print the version");
                println!();
                println!("Environment: {} overrides the data directory.", paths::DATA_DIR_ENV);
                std::process::exit(0);
            }
            other => bail!("unknown argument {other:?} (try --help)"),
        }
    }
    Ok(out)
}

/// A fresh temporary folder with an unencrypted database full of example data (`--demo`), named
/// in the language the app will start in, and the invented banks it is connected to. The demo
/// never talks to a real bank.
fn demo_dir() -> anyhow::Result<(PathBuf, Arc<dyn BankService>)> {
    let dir = std::env::temp_dir().join(format!("restgeld-demo-{}", std::process::id()));
    let mut store = restgeld_store::Store::create(&dir, None).context("cannot create the demo database")?;
    let language = Language::from_env(|k| std::env::var(k).ok());
    let today = chrono::Local::now().date_naive();
    restgeld::demo::seed_in(&mut store, today, language).context("cannot fill the demo database")?;
    restgeld::demo::seed_bank(&mut store).context("cannot connect the demo bank")?;
    let banks = restgeld::demo::bank_service(&store, today, restgeld::motion::DEMO_BANK_ANSWER)
        .context("cannot set up the demo bank")?;
    eprintln!("restgeld: demo data in {}", dir.display());
    Ok((dir, Arc::new(banks)))
}

/// GNOME/GTK's "enable-animations" switch; other desktops have no common signal yet (design D8).
fn desktop_prefers_reduced_motion() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "false")
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn main() -> anyhow::Result<()> {
    restgeld::logging::init();
    let mut args = parse_args(std::env::args().skip(1))?;
    let mut demo_banks = None;
    if args.demo {
        let (dir, banks) = demo_dir()?;
        args.data_dir = Some(dir);
        demo_banks = Some(banks);
    }
    let data_dir = paths::resolve_data_dir(args.data_dir.as_deref(), std::env::var_os(paths::DATA_DIR_ENV))
        .context("cannot determine a data directory; pass --data-dir")?;
    // With an explicit data directory, settings live next to the data, so test and demo
    // directories never touch (or reset) the real settings.
    let overridden = args.data_dir.is_some() || std::env::var_os(paths::DATA_DIR_ENV).is_some_and(|v| !v.is_empty());
    let config_dir =
        if overridden { data_dir.clone() } else { paths::default_config_dir().unwrap_or_else(|| data_dir.clone()) };
    let settings_file = SettingsFile::new(config_dir.join(paths::SETTINGS_FILE));
    let loaded = settings_file.load_checked();
    let mut env = AppEnv::load(data_dir.clone(), settings_file, loaded.settings)
        .with_context(|| format!("cannot open the database in {}", data_dir.display()))?;
    env.settings_set_aside = loaded.set_aside;
    if let Some(banks) = demo_banks {
        env.banking = banks;
    }
    let reduce_motion = desktop_prefers_reduced_motion();
    // Set when the window cannot open (app-shell: Window cannot open); main then fails with it.
    let window_error: Rc<RefCell<Option<anyhow::Error>>> = Rc::default();
    let window_error_in_app = window_error.clone();

    application().with_assets(assets::Assets).run(move |cx: &mut App| {
        if let Err(e) =
            cx.text_system().add_fonts(assets::FONTS.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect())
        {
            log::warn!("cannot load bundled fonts: {e}");
        }
        cx.set_reduce_motion(reduce_motion);

        let settings = &mut env.settings;
        let first_choice = settings.language.is_none() || settings.theme.is_none();
        settings.language.get_or_insert_with(|| Language::from_env(|k| std::env::var(k).ok()));
        settings.theme.get_or_insert_with(|| ThemeId::default_for(cx.window_appearance()));
        if first_choice && let Err(e) = env.settings_file.save(&env.settings) {
            log::warn!("cannot save settings: {e}");
        }

        let decorations = requested_decorations(env.settings.decorations);
        let bounds = Bounds::centered(None, size(px(1320.), px(860.)), cx);
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Tiling desktops give windows a third or half of the screen; layouts adapt.
                window_min_size: Some(size(px(600.), px(480.))),
                window_decorations: Some(decorations),
                app_id: Some(APP_ID.into()),
                titlebar: Some(gpui::TitlebarOptions { title: Some(APP_NAME.into()), ..Default::default() }),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| RestgeldApp::new(env, window, cx));
                let focus = view.read(cx).focus_handle();
                window.focus(&focus, cx);
                view
            },
        );
        cx.spawn(async move |cx| {
            if let Err(e) = opening.await {
                window_error_in_app.replace(Some(e));
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
    match window_error.take() {
        Some(e) => Err(e.context("cannot open the window")),
        None => Ok(()),
    }
}

#[cfg(test)]
mod arg_tests {
    use super::*;

    fn parse(v: &[&str]) -> anyhow::Result<Args> {
        parse_args(v.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn data_dir_forms() {
        assert_eq!(parse(&["--data-dir", "/tmp/a"]).unwrap().data_dir, Some("/tmp/a".into()));
        assert_eq!(parse(&["--data-dir=/tmp/b"]).unwrap().data_dir, Some("/tmp/b".into()));
        assert!(parse(&["--data-dir"]).is_err());
        assert!(parse(&["--nope"]).is_err());
    }
}
