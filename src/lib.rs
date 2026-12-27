use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use zed_extension_api::serde_json::{json, Value};
use zed_extension_api::settings::LspSettings;
use zed_extension_api::{self as zed, LanguageServerId, Result};

const DEFINITIONS_URL: &str =
    "https://codeload.github.com/IIYAMA12/mta-annotations-for-lua-language-server/tar.gz/refs/heads/main";
const DEFINITIONS_DIR: &str = "mta-annotations";
const DEFINITIONS_TMP_DIR: &str = "mta-annotations.tmp";
const DEFINITIONS_BACKUP_DIR: &str = "mta-annotations.old";
const DEFINITIONS_STAMP_FILE: &str = "mta-annotations.stamp";
const DEFINITIONS_MARKER_FILE: &str = "__shared_definitions.lua";
const DEFINITIONS_REFRESH_SECS: u64 = 24 * 60 * 60;
const LUA_LS_RELEASE_REPO: &str = "LuaLS/lua-language-server";
const LUA_LS_DIR_PREFIX: &str = "lua-language-server-";

fn build_lua_configuration(definitions_path: &str) -> Value {
    json!({
        "Lua": {
            "runtime": { "version": "Lua 5.1" },
            "workspace": {
                "library": [definitions_path],
                "checkThirdParty": false
            },
            "hint": { "enable": true }
        }
    })
}

fn find_definitions_root(dir: &Path) -> Option<PathBuf> {
    if dir.join(DEFINITIONS_MARKER_FILE).is_file() {
        return Some(dir.to_path_buf());
    }

    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if is_dir {
            if let Some(root) = find_definitions_root(&entry.path()) {
                return Some(root);
            }
        }
    }
    None
}

fn stamp_is_fresh(stamp_path: &Path, now: u64, max_age: u64) -> bool {
    fs::read_to_string(stamp_path)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .is_some_and(|written_at| now.saturating_sub(written_at) < max_age)
}

fn current_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn exe_suffix(platform: zed::Os) -> &'static str {
    match platform {
        zed::Os::Windows => ".exe",
        zed::Os::Mac | zed::Os::Linux => "",
    }
}

fn archive_extension(platform: zed::Os) -> &'static str {
    match platform {
        zed::Os::Windows => "zip",
        zed::Os::Mac | zed::Os::Linux => "tar.gz",
    }
}

fn asset_os_name(platform: zed::Os) -> &'static str {
    match platform {
        zed::Os::Windows => "win32",
        zed::Os::Mac => "darwin",
        zed::Os::Linux => "linux",
    }
}

fn cached_lua_ls_binary() -> Option<String> {
    let (platform, _) = zed::current_platform();
    let exe = exe_suffix(platform);

    for entry in fs::read_dir(".").ok()?.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(LUA_LS_DIR_PREFIX) {
            continue;
        }
        let candidate = entry
            .path()
            .join("bin")
            .join(format!("lua-language-server{exe}"));
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

fn download_definitions(
    cwd: &Path,
    language_server_id: &LanguageServerId,
    now: u64,
) -> Result<PathBuf> {
    zed::set_language_server_installation_status(
        language_server_id,
        &zed::LanguageServerInstallationStatus::Downloading,
    );

    let tmp_dir = cwd.join(DEFINITIONS_TMP_DIR);
    if tmp_dir.exists() {
        fs::remove_dir_all(&tmp_dir)
            .map_err(|error| format!("failed to clear old MTA:SA definitions download: {error}"))?;
    }

    zed::download_file(
        DEFINITIONS_URL,
        DEFINITIONS_TMP_DIR,
        zed::DownloadedFileType::GzipTar,
    )
    .map_err(|error| format!("failed to download MTA:SA definitions: {error}"))?;

    if find_definitions_root(&tmp_dir).is_none() {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(format!(
            "downloaded MTA:SA definitions are missing {DEFINITIONS_MARKER_FILE}"
        ));
    }

    let cache_dir = cwd.join(DEFINITIONS_DIR);
    let backup_dir = cwd.join(DEFINITIONS_BACKUP_DIR);
    if backup_dir.exists() {
        let _ = fs::remove_dir_all(&backup_dir);
    }
    if cache_dir.exists() {
        fs::rename(&cache_dir, &backup_dir)
            .map_err(|error| format!("failed to move old MTA:SA definitions aside: {error}"))?;
    }
    if let Err(error) = fs::rename(&tmp_dir, &cache_dir) {
        if backup_dir.exists() {
            let _ = fs::rename(&backup_dir, &cache_dir);
        }
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(format!("failed to install MTA:SA definitions: {error}"));
    }
    let _ = fs::remove_dir_all(&backup_dir);

    fs::write(cwd.join(DEFINITIONS_STAMP_FILE), now.to_string())
        .map_err(|error| format!("failed to record MTA:SA definitions update time: {error}"))?;

    find_definitions_root(&cache_dir)
        .ok_or_else(|| "MTA:SA definitions are missing after download".to_string())
}

struct MtasaLuaExtension {
    cached_binary_path: Option<String>,
    cached_definitions_path: Option<String>,
}

impl MtasaLuaExtension {
    fn definitions_root(&mut self, language_server_id: &LanguageServerId) -> Result<String> {
        if let Some(path) = &self.cached_definitions_path {
            if Path::new(path).join(DEFINITIONS_MARKER_FILE).is_file() {
                return Ok(path.clone());
            }
        }

        let cwd = std::env::current_dir()
            .map_err(|error| format!("failed to locate extension working directory: {error}"))?;
        let cached = find_definitions_root(&cwd.join(DEFINITIONS_DIR));
        let now = current_timestamp();
        let stamp_path = cwd.join(DEFINITIONS_STAMP_FILE);
        let needs_refresh =
            cached.is_none() || !stamp_is_fresh(&stamp_path, now, DEFINITIONS_REFRESH_SECS);

        let root = if needs_refresh {
            match download_definitions(&cwd, language_server_id, now) {
                Ok(root) => root,
                Err(error) => match cached {
                    Some(root) => {
                        eprintln!("{error}; using cached MTA:SA definitions");
                        root
                    }
                    None => return Err(error),
                },
            }
        } else {
            cached.ok_or_else(|| "MTA:SA definitions cache is missing".to_string())?
        };

        let path = root.to_string_lossy().into_owned();
        self.cached_definitions_path = Some(path.clone());
        Ok(path)
    }

    fn lua_ls_binary(&mut self, language_server_id: &LanguageServerId) -> Result<String> {
        if let Some(path) = &self.cached_binary_path {
            if fs::metadata(path).is_ok_and(|metadata| metadata.is_file()) {
                return Ok(path.clone());
            }
        }

        zed::set_language_server_installation_status(
            language_server_id,
            &zed::LanguageServerInstallationStatus::CheckingForUpdate,
        );
        let release = match zed::latest_github_release(
            LUA_LS_RELEASE_REPO,
            zed::GithubReleaseOptions {
                require_assets: true,
                pre_release: false,
            },
        ) {
            Ok(release) => release,
            Err(error) => {
                return cached_lua_ls_binary()
                    .ok_or_else(|| format!("failed to check for LuaLS release: {error}"));
            }
        };

        let (platform, arch) = zed::current_platform();
        let arch_name = match arch {
            zed::Architecture::Aarch64 => "arm64",
            zed::Architecture::X8664 => "x64",
            zed::Architecture::X86 => return Err("unsupported platform x86".to_string()),
        };
        let asset_name = format!(
            "lua-language-server-{version}-{os}-{arch}.{extension}",
            version = release.version,
            os = asset_os_name(platform),
            arch = arch_name,
            extension = archive_extension(platform),
        );
        let asset = release
            .assets
            .iter()
            .find(|asset| asset.name == asset_name)
            .ok_or_else(|| format!("no LuaLS release asset found matching {asset_name}"))?;

        let dir_name = format!("{LUA_LS_DIR_PREFIX}{}", release.version);
        let binary_path = format!("{dir_name}/bin/lua-language-server{}", exe_suffix(platform));

        if !fs::metadata(&binary_path).is_ok_and(|metadata| metadata.is_file()) {
            zed::set_language_server_installation_status(
                language_server_id,
                &zed::LanguageServerInstallationStatus::Downloading,
            );
            if Path::new(&dir_name).exists() {
                fs::remove_dir_all(&dir_name).map_err(|error| {
                    format!("failed to remove incomplete LuaLS install: {error}")
                })?;
            }
            zed::download_file(
                &asset.download_url,
                &dir_name,
                match platform {
                    zed::Os::Windows => zed::DownloadedFileType::Zip,
                    zed::Os::Mac | zed::Os::Linux => zed::DownloadedFileType::GzipTar,
                },
            )
            .map_err(|error| format!("failed to download LuaLS: {error}"))?;

            if !fs::metadata(&binary_path).is_ok_and(|metadata| metadata.is_file()) {
                return Err(format!("LuaLS download did not contain {binary_path}"));
            }
            prune_old_lua_ls(&dir_name);
        }

        self.cached_binary_path = Some(binary_path.clone());
        Ok(binary_path)
    }
}

fn prune_old_lua_ls(keep_dir: &str) {
    let Ok(entries) = fs::read_dir(".") else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with(LUA_LS_DIR_PREFIX) && name != keep_dir {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

impl zed::Extension for MtasaLuaExtension {
    fn new() -> Self {
        Self {
            cached_binary_path: None,
            cached_definitions_path: None,
        }
    }

    fn language_server_command(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<zed::Command> {
        let settings = LspSettings::for_worktree(language_server_id.as_ref(), worktree).ok();
        let binary = settings
            .as_ref()
            .and_then(|settings| settings.binary.as_ref());
        let args = binary.and_then(|binary| binary.arguments.clone());

        let command = if let Some(path) = binary.and_then(|binary| binary.path.clone()) {
            path
        } else if let Some(path) = worktree.which("lua-language-server") {
            path
        } else {
            self.lua_ls_binary(language_server_id)?
        };

        Ok(zed::Command {
            command,
            args: args.unwrap_or_default(),
            env: vec![],
        })
    }

    fn language_server_initialization_options(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<Option<Value>> {
        Ok(
            LspSettings::for_worktree(language_server_id.as_ref(), worktree)
                .ok()
                .and_then(|settings| settings.initialization_options),
        )
    }

    fn language_server_workspace_configuration(
        &mut self,
        language_server_id: &LanguageServerId,
        _worktree: &zed::Worktree,
    ) -> Result<Option<Value>> {
        let definitions_path = self.definitions_root(language_server_id)?;
        Ok(Some(build_lua_configuration(&definitions_path)))
    }
}

zed::register_extension!(MtasaLuaExtension);

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "zed-mtasa-lua-{name}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn build_lua_configuration_sets_lua51_workspace_library_and_hints() {
        let config = build_lua_configuration("/ext/mta-annotations");

        assert_eq!(
            config,
            json!({
                "Lua": {
                    "runtime": { "version": "Lua 5.1" },
                    "workspace": {
                        "library": ["/ext/mta-annotations"],
                        "checkThirdParty": false
                    },
                    "hint": { "enable": true }
                }
            })
        );
    }

    #[test]
    fn find_definitions_root_descends_into_extracted_archive_directory() {
        let dir = temp_path("nested");
        let archive_dir = dir.join("mta-annotations-main");
        fs::create_dir_all(&archive_dir).unwrap();
        fs::write(archive_dir.join(DEFINITIONS_MARKER_FILE), "").unwrap();

        assert_eq!(find_definitions_root(&dir), Some(archive_dir));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn find_definitions_root_returns_the_directory_containing_the_marker() {
        let dir = temp_path("top-level");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(DEFINITIONS_MARKER_FILE), "").unwrap();

        assert_eq!(find_definitions_root(&dir), Some(dir.clone()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stamp_is_fresh_only_within_max_age() {
        let dir = temp_path("stamp");
        fs::create_dir_all(&dir).unwrap();
        let stamp = dir.join("stamp");
        fs::write(&stamp, "1000").unwrap();

        assert!(stamp_is_fresh(&stamp, 1000 + 99, 100));
        assert!(!stamp_is_fresh(&stamp, 1000 + 100, 100));
        assert!(!stamp_is_fresh(&dir.join("missing"), 1000, 100));
        fs::remove_dir_all(dir).unwrap();
    }
}
