use crate::commands::install::launch_install;
use crate::utils::args::{Args, CliCommand};
use crate::utils::db_manager::{get_installs, get_manifest_info_by_id, get_settings};
use crate::utils::models::{GameManifest, LauncherInstall};
use crate::utils::repo_manager::get_manifest;
use crate::utils::{repo_manager, setup_or_fix_default_paths};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Runtime};

#[derive(Clone)]
struct InstallEntry {
    install: LauncherInstall,
    manifest: Option<GameManifest>,
    manifest_filename: Option<String>,
}

pub fn run<R: Runtime>(app: &AppHandle<R>, args: &Args, data_dir: PathBuf) -> i32 {
    match args.cli_command() {
        Some(CliCommand::Launch(game)) => launch(app, &game),
        Some(CliCommand::List) => list(app),
        Some(CliCommand::Status) => status(app),
        Some(CliCommand::Doctor) => doctor(app, &data_dir),
        Some(CliCommand::Repair) => repair(app, data_dir),
        Some(CliCommand::Invalid(message)) => {
            eprintln!("Erro: {message}");
            print_usage();
            2
        }
        None => 0,
    }
}

fn launch<R: Runtime>(app: &AppHandle<R>, game: &str) -> i32 {
    match resolve_install(app, game) {
        Ok(entry) => {
            let issues = validate_launch_entry(app, &entry);
            if !issues.is_empty() {
                eprintln!("Não foi possível iniciar '{}':", entry.install.name);
                for issue in issues {
                    eprintln!("- {issue}");
                }
                return 1;
            }

            if launch_install(app, &entry.install.id).unwrap_or(false) {
                println!("Iniciando {} ({})", entry.install.name, entry.install.id);
                0
            } else {
                eprintln!("Falha ao iniciar {}", entry.install.name);
                1
            }
        }
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

fn list<R: Runtime>(app: &AppHandle<R>) -> i32 {
    let entries = install_entries(app);
    if entries.is_empty() {
        println!("Nenhum jogo instalado.");
        return 0;
    }

    print_row(&["Nome", "ID", "Região", "Versão", "Diretório", "Runner"]);
    print_separator(6);
    for entry in entries {
        print_row(&[
            &entry.install.name,
            &entry.install.id,
            &entry.install.region_code,
            &entry.install.version,
            &entry.install.directory,
            runner_label(&entry.install).as_str(),
        ]);
    }
    0
}

fn status<R: Runtime>(app: &AppHandle<R>) -> i32 {
    let entries = install_entries(app);
    if entries.is_empty() {
        println!("Nenhum jogo instalado.");
        return 0;
    }

    for entry in entries {
        let exe_exists = game_executable_exists(&entry);
        println!("Nome: {}", entry.install.name);
        println!("Instalado?: {}", if exe_exists { "sim" } else { "não" });
        println!("Runner: {}", runner_label(&entry.install));
        println!("Prefixo: {}", entry.install.runner_prefix);
        println!(
            "Tempo jogado: {}",
            format_playtime(entry.install.total_playtime)
        );
        println!(
            "Última execução: {}",
            format_timestamp(&entry.install.last_played_time)
        );
        println!("Versão: {}", entry.install.version);
        println!();
    }
    0
}

fn doctor<R: Runtime>(app: &AppHandle<R>, data_dir: &Path) -> i32 {
    let mut has_error = false;
    println!("Twintail Launcher Doctor");
    has_error |= check_path("storage.db", &data_dir.join("storage.db"), true);
    has_error |= check_path("manifests", &data_dir.join("manifests"), false);

    if let Some(settings) = get_settings(app) {
        has_error |= check_path(
            "pasta padrão de jogos",
            Path::new(&settings.default_game_path),
            false,
        );
        has_error |= check_path("extras/XXMI", Path::new(&settings.xxmi_path), false);
        has_error |= check_path(
            "extras/FPS Unlock",
            Path::new(&settings.fps_unlock_path),
            false,
        );
        #[cfg(target_os = "linux")]
        {
            has_error |= check_path("runners", Path::new(&settings.default_runner_path), false);
            has_error |= check_path("DXVK", Path::new(&settings.default_dxvk_path), false);
            has_error |= check_path(
                "prefixes",
                Path::new(&settings.default_runner_prefix_path),
                false,
            );
            has_error |= check_path(
                "Steam Runtime 3",
                &Path::new(&settings.default_runner_path).join("steamrt/steamrt3"),
                false,
            );
            has_error |= check_path(
                "Steam Runtime 4",
                &Path::new(&settings.default_runner_path).join("steamrt/steamrt4"),
                false,
            );
        }
    } else {
        println!("ERROR settings: tabela settings indisponível");
        has_error = true;
    }

    for entry in install_entries(app) {
        println!("\n{} ({})", entry.install.name, entry.install.id);
        if entry.manifest.is_none() {
            println!("ERROR manifest: manifest não carregado");
            has_error = true;
        }
        has_error |= check_path("diretório", Path::new(&entry.install.directory), false);
        if let Some(manifest) = &entry.manifest {
            has_error |= check_path(
                "executável",
                &Path::new(&entry.install.directory).join(&manifest.paths.exe_filename),
                true,
            );
        }
        #[cfg(target_os = "linux")]
        {
            has_error |= check_path("runner", Path::new(&entry.install.runner_path), false);
            has_error |= check_path("prefixo", Path::new(&entry.install.runner_prefix), false);
            if !entry.install.dxvk_path.is_empty() {
                has_error |= check_path(
                    "DXVK da instalação",
                    Path::new(&entry.install.dxvk_path),
                    false,
                );
            }
        }
    }

    if has_error { 1 } else { 0 }
}

fn repair<R: Runtime>(app: &AppHandle<R>, data_dir: PathBuf) -> i32 {
    println!("Aplicando reparos seguros...");
    setup_or_fix_default_paths(app, data_dir.clone(), true);
    let manifests = data_dir.join("manifests");
    if !manifests.exists() {
        if let Err(error) = std::fs::create_dir_all(&manifests) {
            eprintln!("Falha ao criar pasta de manifests: {error}");
            return 1;
        }
    }
    repo_manager::setup_official_repository(app, &manifests);
    repo_manager::setup_compatibility_repository(app, &manifests);
    repo_manager::load_manifests(app, data_dir.clone());
    #[cfg(target_os = "linux")]
    crate::utils::sync_installed_runners(app);
    println!("Reparo concluído. Nenhuma instalação do usuário foi apagada.");
    0
}

fn install_entries<R: Runtime>(app: &AppHandle<R>) -> Vec<InstallEntry> {
    get_installs(app)
        .unwrap_or_default()
        .into_iter()
        .map(|install| {
            let db_manifest = get_manifest_info_by_id(app, install.manifest_id.clone());
            let manifest_filename = db_manifest
                .as_ref()
                .map(|manifest| manifest.filename.clone());
            let manifest = manifest_filename
                .as_ref()
                .and_then(|filename| get_manifest(app, filename.clone()));
            InstallEntry {
                install,
                manifest,
                manifest_filename,
            }
        })
        .collect()
}

fn resolve_install<R: Runtime>(app: &AppHandle<R>, query: &str) -> Result<InstallEntry, String> {
    let normalized_query = normalize(query);
    let alias = alias_to_biz(&normalized_query);
    let mut matches = Vec::new();

    for entry in install_entries(app) {
        let mut keys = vec![
            entry.install.id.clone(),
            entry.install.name.clone(),
            entry.install.region_code.clone(),
        ];
        if let Some(filename) = &entry.manifest_filename {
            keys.push(filename.trim_end_matches(".json").to_string());
        }
        if let Some(manifest) = &entry.manifest {
            keys.push(manifest.biz.clone());
            keys.push(manifest.display_name.clone());
        }
        if keys.iter().any(|key| {
            normalize(key) == normalized_query
                || alias.as_ref().is_some_and(|a| normalize(key) == *a)
        }) {
            matches.push(entry);
        }
    }

    match matches.len() {
        0 => Err(format!("Jogo não encontrado: {query}")),
        1 => Ok(matches.remove(0)),
        _ => Err(format!(
            "Mais de uma instalação encontrada para '{query}': {}",
            matches
                .into_iter()
                .map(|e| format!("{} ({})", e.install.name, e.install.id))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

fn validate_launch_entry<R: Runtime>(app: &AppHandle<R>, entry: &InstallEntry) -> Vec<String> {
    let mut issues = Vec::new();
    if !Path::new(&entry.install.directory).exists() {
        issues.push(format!(
            "diretório da instalação não existe: {}",
            entry.install.directory
        ));
    }
    if let Some(manifest) = &entry.manifest {
        let exe = Path::new(&entry.install.directory).join(&manifest.paths.exe_filename);
        if !exe.exists() {
            issues.push(format!("executável não encontrado: {}", exe.display()));
        }
    } else {
        issues.push("manifest não está carregado".to_string());
    }
    #[cfg(target_os = "linux")]
    {
        if !Path::new(&entry.install.runner_path).exists() {
            issues.push(format!("runner não existe: {}", entry.install.runner_path));
        }
        if entry.install.runner_prefix.is_empty() {
            issues.push("prefixo não configurado".to_string());
        } else if !Path::new(&entry.install.runner_prefix).exists() {
            issues.push(format!(
                "prefixo não existe: {}",
                entry.install.runner_prefix
            ));
        }
        if let Some(settings) = get_settings(app) {
            let steamrt = Path::new(&settings.default_runner_path).join("steamrt");
            if !steamrt.exists() {
                issues.push(format!(
                    "Steam Runtime não encontrado: {}",
                    steamrt.display()
                ));
            }
        }
    }
    issues
}

fn game_executable_exists(entry: &InstallEntry) -> bool {
    entry
        .manifest
        .as_ref()
        .map(|manifest| {
            Path::new(&entry.install.directory)
                .join(&manifest.paths.exe_filename)
                .exists()
        })
        .unwrap_or(false)
}

fn check_path(label: &str, path: &Path, file: bool) -> bool {
    let ok = if file { path.is_file() } else { path.is_dir() };
    println!(
        "{} {label}: {}",
        if ok { "OK" } else { "ERROR" },
        path.display()
    );
    !ok
}

fn normalize(value: &str) -> String {
    value.to_ascii_lowercase().replace([' ', '-', '_', ':'], "")
}

fn alias_to_biz(value: &str) -> Option<String> {
    match value {
        "genshin" | "gi" => Some(normalize("hk4e_global")),
        "hsr" | "starrail" => Some(normalize("hkrpg_global")),
        "zzz" | "zenless" => Some(normalize("nap_global")),
        "hi3" | "honkaiimpact" => Some(normalize("bh3_global")),
        _ => None,
    }
}

fn runner_label(install: &LauncherInstall) -> String {
    if install.runner_version.is_empty() {
        install.runner_path.clone()
    } else {
        install.runner_version.clone()
    }
}

fn format_playtime(seconds: i64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    format!("{hours}h {minutes}m")
}

fn format_timestamp(value: &str) -> String {
    if value.is_empty() || value == "0" {
        "Nunca".to_string()
    } else {
        value.to_string()
    }
}

fn print_row(columns: &[&str]) {
    println!(
        "{:<24} {:<24} {:<18} {:<14} {:<40} {}",
        columns[0], columns[1], columns[2], columns[3], columns[4], columns[5]
    );
}

fn print_separator(columns: usize) {
    let row = vec!["-"; columns];
    print_row(&row);
}

fn print_usage() {
    eprintln!("Uso:");
    eprintln!("  twintaillauncher launch <game>");
    eprintln!("  twintaillauncher list");
    eprintln!("  twintaillauncher status");
    eprintln!("  twintaillauncher doctor");
    eprintln!("  twintaillauncher repair");
}

#[cfg(test)]
mod tests {
    use super::{alias_to_biz, normalize};

    #[test]
    fn normalizes_names() {
        assert_eq!(normalize("Genshin Impact"), "genshinimpact");
        assert_eq!(normalize("hk4e_global"), "hk4eglobal");
    }

    #[test]
    fn resolves_aliases() {
        assert_eq!(alias_to_biz("genshin"), Some("hk4eglobal".to_string()));
        assert_eq!(alias_to_biz("zzz"), Some("napglobal".to_string()));
    }
}
