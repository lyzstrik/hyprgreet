use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::config::{default_config_template, upsert_theme_in_toml, user_config_file, Config};
use crate::theme::{
    discover_themes, find_theme_dir, is_safe_theme_name, user_config_dir, ThemeSource,
};

pub fn run_init(args: &[String]) -> ExitCode {
    let force = args.iter().any(|a| a == "--force" || a == "-f");
    let Some(cfg_path) = user_config_file() else {
        eprintln!("hyprgreet init: could not determine config directory (HOME / XDG_CONFIG_HOME)");
        return ExitCode::FAILURE;
    };

    if cfg_path.exists() && !force {
        println!(
            "Config already exists at {} (pass --force to overwrite).",
            cfg_path.display()
        );
        return ExitCode::SUCCESS;
    }

    if let Some(parent) = cfg_path.parent() {
        if let Err(err) = fs::create_dir_all(parent) {
            eprintln!(
                "hyprgreet init: failed to create {}: {err}",
                parent.display()
            );
            return ExitCode::FAILURE;
        }
    }

    let initial_theme = Config::load()
        .effective_theme()
        .unwrap_or_else(|| "default".into());
    if let Err(err) = fs::write(&cfg_path, default_config_template(&initial_theme)) {
        eprintln!(
            "hyprgreet init: failed to write {}: {err}",
            cfg_path.display()
        );
        return ExitCode::FAILURE;
    }

    println!("Created {}", cfg_path.display());
    println!("Next steps:");
    println!("  hyprgreet theme list      # see available themes");
    println!("  hyprgreet --preview       # live preview with automatic hot-reload");
    ExitCode::SUCCESS
}

pub fn run_theme(args: &[String]) -> ExitCode {
    match args.first().map(|s| s.as_str()) {
        Some("list") | None => cmd_theme_list(),
        Some("set") => match args.get(1) {
            Some(name) => cmd_theme_set(name),
            None => {
                eprintln!("Usage: hyprgreet theme set <name>");
                ExitCode::FAILURE
            }
        },
        Some("new") => match args.get(1) {
            Some(name) => {
                let base = args
                    .windows(2)
                    .find(|w| w[0] == "--from")
                    .map(|w| w[1].as_str());
                cmd_theme_new(name, base)
            }
            None => {
                eprintln!("Usage: hyprgreet theme new <name> [--from <base-theme>]");
                ExitCode::FAILURE
            }
        },
        Some("-h") | Some("--help") => {
            println!(
                "Usage:\n  hyprgreet theme list\n  hyprgreet theme set <name>\n  hyprgreet theme new <name> [--from <base>]"
            );
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("hyprgreet theme: unknown subcommand '{other}' (try: list, set, new)");
            ExitCode::FAILURE
        }
    }
}

fn cmd_theme_list() -> ExitCode {
    let themes = discover_themes();
    let active = Config::load()
        .effective_theme()
        .unwrap_or_else(|| "default".into());

    if themes.is_empty() {
        println!("No themes found.");
        return ExitCode::SUCCESS;
    }

    for entry in themes {
        let marker = if entry.name == active { "*" } else { " " };
        let source = match entry.source {
            ThemeSource::User => "user",
            ThemeSource::System => "system",
            ThemeSource::BuiltIn => "built-in",
            ThemeSource::Local => "local",
        };
        println!("{marker} {:<20} ({source})", entry.name);
    }
    ExitCode::SUCCESS
}

fn cmd_theme_set(name: &str) -> ExitCode {
    if !is_safe_theme_name(name) {
        eprintln!(
            "hyprgreet theme set: invalid theme name '{name}' (use ASCII letters, digits, '-' or '_')"
        );
        return ExitCode::FAILURE;
    }

    if find_theme_dir(name).is_none() {
        let available: Vec<String> = discover_themes().into_iter().map(|t| t.name).collect();
        eprintln!("hyprgreet theme set: theme '{name}' not found.");
        if !available.is_empty() {
            eprintln!("Available themes: {}", available.join(", "));
        }
        return ExitCode::FAILURE;
    }

    let Some(cfg_path) = user_config_file() else {
        eprintln!("hyprgreet theme set: could not determine config directory");
        return ExitCode::FAILURE;
    };

    if let Some(parent) = cfg_path.parent() {
        if let Err(err) = fs::create_dir_all(parent) {
            eprintln!(
                "hyprgreet theme set: failed to create {}: {err}",
                parent.display()
            );
            return ExitCode::FAILURE;
        }
    }

    let updated = match fs::read_to_string(&cfg_path) {
        Ok(existing) => upsert_theme_in_toml(&existing, name),
        Err(_) => default_config_template(name),
    };

    if let Err(err) = fs::write(&cfg_path, updated) {
        eprintln!(
            "hyprgreet theme set: failed to write {}: {err}",
            cfg_path.display()
        );
        return ExitCode::FAILURE;
    }

    println!("Active theme set to '{name}' in {}", cfg_path.display());
    if std::env::var_os("HYPRGREET_THEME").is_some() {
        println!("Note: HYPRGREET_THEME is set in your environment and takes precedence.");
    }
    ExitCode::SUCCESS
}

fn cmd_theme_new(name: &str, base_opt: Option<&str>) -> ExitCode {
    if !is_safe_theme_name(name) {
        eprintln!(
            "hyprgreet theme new: invalid theme name '{name}' (use ASCII letters, digits, '-' or '_')"
        );
        return ExitCode::FAILURE;
    }

    let Some(cfg_dir) = user_config_dir() else {
        eprintln!("hyprgreet theme new: could not determine config directory");
        return ExitCode::FAILURE;
    };

    let dst_dir = cfg_dir.join("themes").join(name);
    if dst_dir.exists() {
        eprintln!("hyprgreet theme new: {} already exists", dst_dir.display());
        return ExitCode::FAILURE;
    }

    let base_name = base_opt
        .map(String::from)
        .or_else(|| Config::load().effective_theme())
        .unwrap_or_else(|| "default".into());
    if !is_safe_theme_name(&base_name) {
        eprintln!("hyprgreet theme new: invalid base theme '{base_name}'");
        return ExitCode::FAILURE;
    }

    let src_dir = match find_theme_dir(&base_name).or_else(|| find_theme_dir("default")) {
        Some(d) => d,
        None => {
            eprintln!(
                "hyprgreet theme new: could not locate base theme '{base_name}' or 'default'"
            );
            return ExitCode::FAILURE;
        }
    };

    if let Err(err) = copy_theme_scaffold(&src_dir, &dst_dir) {
        eprintln!("hyprgreet theme new: failed to scaffold theme: {err}");
        return ExitCode::FAILURE;
    }

    // Ensure icons/ exists even if the base theme inherited icons from default.
    if !dst_dir.join("icons").exists() {
        if let Some(def_dir) = find_theme_dir("default") {
            let def_icons = def_dir.join("icons");
            if def_icons.is_dir() {
                let _ = copy_dir_recursive(&def_icons, &dst_dir.join("icons"));
            }
        }
    }

    println!("Created theme '{name}' at {}", dst_dir.display());
    println!(
        "Edit {}/theme.toml and style.css, then run:",
        dst_dir.display()
    );
    println!("  hyprgreet theme set {name}");
    println!("  hyprgreet --preview");
    ExitCode::SUCCESS
}

fn copy_theme_scaffold(src: &Path, dst: &Path) -> std::io::Result<()> {
    copy_dir_recursive(src, dst)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path: PathBuf = entry.path();
        let target = dst.join(entry.file_name());
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else if ty.is_file() {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}
