// Copyright 2026 Dora Lee
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::{collections::HashMap, fs};

use zed_extension_api::{
    self as zed,
    settings::{CommandSettings, LspSettings},
    LanguageServerId, LanguageServerInstallationStatus as Status, Result,
};

const SERVER_NAME: &str = "gn-language-server";
const SERVER_REPOSITORY: &str = "google/gn-language-server";
const DEFAULT_SERVER_ARGS: &[&str] = &["--stdio"];

struct GnLanguageServerBinary {
    path: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
}

struct GnExtension {
    cached_binary_path: Option<String>,
}

impl GnExtension {
    fn language_server_binary(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<GnLanguageServerBinary> {
        let settings = LspSettings::for_worktree(language_server_id.as_ref(), worktree).ok();
        let binary_settings = settings.as_ref().and_then(|settings| settings.binary.as_ref());

        let args = binary_settings
            .and_then(|binary| binary.arguments.clone())
            .unwrap_or_else(|| DEFAULT_SERVER_ARGS.iter().map(|arg| arg.to_string()).collect());
        let env = env_from_settings(binary_settings);

        if let Some(path) = binary_settings.and_then(|binary| binary.path.clone()) {
            return Ok(GnLanguageServerBinary { path, args, env });
        }

        if let Some(path) = worktree.which(SERVER_NAME) {
            return Ok(GnLanguageServerBinary { path, args, env });
        }

        Ok(GnLanguageServerBinary {
            path: self.zed_managed_binary_path(language_server_id)?,
            args,
            env,
        })
    }

    fn zed_managed_binary_path(&mut self, language_server_id: &LanguageServerId) -> Result<String> {
        if let Some(path) = &self.cached_binary_path {
            if fs::metadata(path).is_ok_and(|metadata| metadata.is_file()) {
                return Ok(path.clone());
            }
        }

        zed::set_language_server_installation_status(
            language_server_id,
            &Status::CheckingForUpdate,
        );

        let release = zed::latest_github_release(
            SERVER_REPOSITORY,
            zed::GithubReleaseOptions {
                require_assets: true,
                pre_release: false,
            },
        )?;

        let asset_name = platform_asset_name(&release.version)?;
        let asset = release
            .assets
            .iter()
            .find(|asset| asset.name == asset_name)
            .ok_or_else(|| format!("no {SERVER_NAME} release asset found matching {asset_name}"))?;

        let version_dir = format!("{SERVER_NAME}-{}", release.version);
        let binary_path = format!("{version_dir}/{asset_name}");

        if !fs::metadata(&binary_path).is_ok_and(|metadata| metadata.is_file()) {
            fs::create_dir_all(&version_dir)
                .map_err(|error| format!("failed to create {version_dir}: {error}"))?;

            zed::set_language_server_installation_status(language_server_id, &Status::Downloading);
            zed::download_file(
                &asset.download_url,
                &binary_path,
                zed::DownloadedFileType::Uncompressed,
            )
            .map_err(|error| format!("failed to download {asset_name}: {error}"))?;

            if zed::current_platform().0 != zed::Os::Windows {
                zed::make_file_executable(&binary_path)
                    .map_err(|error| format!("failed to mark {asset_name} executable: {error}"))?;
            }

            cleanup_old_server_dirs(&version_dir);
        }

        zed::set_language_server_installation_status(language_server_id, &Status::None);
        self.cached_binary_path = Some(binary_path.clone());
        Ok(binary_path)
    }
}

impl zed::Extension for GnExtension {
    fn new() -> Self {
        Self {
            cached_binary_path: None,
        }
    }

    fn language_server_command(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<zed::Command> {
        let binary = self.language_server_binary(language_server_id, worktree)?;
        Ok(zed::Command {
            command: binary.path,
            args: binary.args,
            env: binary.env,
        })
    }

    fn language_server_initialization_options(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<Option<zed::serde_json::Value>> {
        let mut options = LspSettings::for_worktree(language_server_id.as_ref(), worktree)
            .ok()
            .and_then(|settings| settings.initialization_options)
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();

        options.insert("vscode_extension".to_string(), zed::serde_json::Value::Bool(false));
        Ok(Some(zed::serde_json::Value::Object(options)))
    }

    fn language_server_workspace_configuration(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<Option<zed::serde_json::Value>> {
        let settings = LspSettings::for_worktree(language_server_id.as_ref(), worktree)
            .ok()
            .and_then(|settings| settings.settings)
            .unwrap_or_else(|| zed::serde_json::json!({}));

        Ok(Some(settings))
    }
}

fn platform_asset_name(version: &str) -> Result<String> {
    let version = version.trim_start_matches('v');
    let (os, arch) = zed::current_platform();

    let platform = match (os, arch) {
        (zed::Os::Mac, zed::Architecture::Aarch64) => "darwin-aarch64",
        (zed::Os::Mac, zed::Architecture::X8664) => "darwin-x86_64",
        (zed::Os::Windows, zed::Architecture::X8664) => "windows-x86_64.exe",
        (zed::Os::Linux, zed::Architecture::Aarch64) => "linux-aarch64",
        (zed::Os::Linux, zed::Architecture::X8664) => "linux-x86_64",
        (zed::Os::Windows, zed::Architecture::Aarch64) => {
            return Err("gn-language-server does not publish a Windows ARM64 binary".to_string());
        }
        (_, zed::Architecture::X86) => {
            return Err("gn-language-server does not publish 32-bit binaries".to_string());
        }
    };

    Ok(format!("{SERVER_NAME}-{version}-{platform}"))
}

fn env_from_settings(binary_settings: Option<&CommandSettings>) -> Vec<(String, String)> {
    let mut env = binary_settings
        .and_then(|binary| binary.env.clone())
        .unwrap_or_else(HashMap::new);

    env.entry("RUST_BACKTRACE".to_string())
        .or_insert_with(|| "1".to_string());

    env.into_iter().collect()
}

fn cleanup_old_server_dirs(current_dir: &str) {
    let Ok(entries) = fs::read_dir(".") else {
        return;
    };

    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };

        if file_name.starts_with(&format!("{SERVER_NAME}-")) && file_name != current_dir {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

zed::register_extension!(GnExtension);
