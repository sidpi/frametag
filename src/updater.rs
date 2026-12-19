use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

pub const CURRENT_TAG: &str = match option_env!("FRAMETAG_RELEASE_TAG") {
    Some(tag) => tag,
    None => concat!("v", env!("CARGO_PKG_VERSION")),
};

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/sidpi/frametag/releases/latest";
const UPDATE_ASSET_NAME: &str = "frametag-update-windows-x64.zip";
const PORTABLE_ASSET_NAME: &str = "frametag-portable-windows-x64.zip";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseUpdate {
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
}

pub fn parse_version(tag: &str) -> Option<Vec<u64>> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    if core.is_empty() {
        return None;
    }

    let mut parts = Vec::new();
    for segment in core.split('.') {
        if segment.is_empty() {
            return None;
        }
        parts.push(segment.parse::<u64>().ok()?);
    }
    Some(parts)
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(current_parts), Some(candidate_parts)) =
        (parse_version(current), parse_version(candidate))
    else {
        return false;
    };

    let len = current_parts.len().max(candidate_parts.len());
    for index in 0..len {
        let cur = *current_parts.get(index).unwrap_or(&0);
        let cand = *candidate_parts.get(index).unwrap_or(&0);
        if cand != cur {
            return cand > cur;
        }
    }
    false
}

pub fn parse_release_json(current_tag: &str, json: &str) -> Result<Option<ReleaseUpdate>, String> {
    let root: Value = serde_json::from_str(json)
        .map_err(|error| format!("Could not parse release response: {error}"))?;

    let Some(tag) = root["tag_name"].as_str() else {
        return Ok(None);
    };

    if !is_newer_version(current_tag, tag) {
        return Ok(None);
    }

    let Some(assets) = root["assets"].as_array() else {
        return Ok(None);
    };

    let mut fallback: Option<ReleaseUpdate> = None;
    for asset in assets {
        let Some(name) = asset["name"].as_str() else {
            continue;
        };
        let Some(url) = asset["browser_download_url"].as_str() else {
            continue;
        };

        if name == UPDATE_ASSET_NAME {
            return Ok(Some(ReleaseUpdate {
                tag: tag.to_string(),
                asset_name: name.to_string(),
                download_url: url.to_string(),
            }));
        }

        if name == PORTABLE_ASSET_NAME && fallback.is_none() {
            fallback = Some(ReleaseUpdate {
                tag: tag.to_string(),
                asset_name: name.to_string(),
                download_url: url.to_string(),
            });
        }
    }

    Ok(fallback)
}

fn user_agent() -> String {
    format!("frametag/{CURRENT_TAG}")
}

pub fn check_latest() -> Result<Option<ReleaseUpdate>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into();

    let response = agent
        .get(LATEST_RELEASE_URL)
        .header("User-Agent", &user_agent())
        .header("Accept", "application/vnd.github+json")
        .call();

    let mut response = match response {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(error) => return Err(format!("Update check failed: {error}")),
    };

    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| format!("Could not read update check response: {error}"))?;

    parse_release_json(CURRENT_TAG, &body)
}

pub fn should_extract_entry(
    entry_name: &str,
    has_ffmpeg: bool,
    has_ffprobe: bool,
) -> Option<&'static str> {
    let file_name = entry_name.replace('\\', "/");
    let base = file_name.rsplit('/').next().unwrap_or("");
    match base {
        "frametag.exe" => Some("frametag.exe"),
        "README.md" => Some("README.md"),
        "LICENSE" => Some("LICENSE"),
        "ffmpeg.exe" if !has_ffmpeg => Some("ffmpeg.exe"),
        "ffprobe.exe" if !has_ffprobe => Some("ffprobe.exe"),
        _ => None,
    }
}

pub fn extract_update_archive(
    archive_path: &Path,
    stage_dir: &Path,
    target_dir: &Path,
) -> Result<Vec<&'static str>, String> {
    let has_ffmpeg = target_dir.join("ffmpeg.exe").exists();
    let has_ffprobe = target_dir.join("ffprobe.exe").exists();

    fs::create_dir_all(stage_dir)
        .map_err(|error| format!("Could not create update staging directory: {error}"))?;

    let file = File::open(archive_path)
        .map_err(|error| format!("Could not open downloaded archive: {error}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| format!("Could not read update archive: {error}"))?;

    let mut extracted = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("Could not read archive entry: {error}"))?;
        if entry.is_dir() {
            continue;
        }
        let Ok(entry_name) = entry.name() else {
            continue;
        };
        let Some(target_name) = should_extract_entry(&entry_name, has_ffmpeg, has_ffprobe) else {
            continue;
        };

        let destination = stage_dir.join(target_name);
        let mut out = File::create(&destination)
            .map_err(|error| format!("Could not stage {target_name}: {error}"))?;
        io::copy(&mut entry, &mut out)
            .map_err(|error| format!("Could not write staged {target_name}: {error}"))?;
        extracted.push(target_name);
    }

    if !extracted.contains(&"frametag.exe") {
        return Err("Update archive did not contain frametag.exe.".to_string());
    }

    Ok(extracted)
}

fn download_archive_with_progress(
    url: &str,
    destination: &Path,
    report: &impl Fn(f64),
) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();

    let mut response = agent
        .get(url)
        .header("User-Agent", &user_agent())
        .call()
        .map_err(|error| format!("Update download failed: {error}"))?;

    let total_bytes = response
        .headers()
        .get("Content-Length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);

    let mut file = File::create(destination)
        .map_err(|error| format!("Could not create update download file: {error}"))?;

    let mut reader = response.body_mut().as_reader();
    let mut buffer = [0u8; 32 * 1024];
    let mut downloaded = 0u64;

    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| format!("Update download failed: {error}"))?;
        if count == 0 {
            break;
        }
        io::Write::write_all(&mut file, &buffer[..count])
            .map_err(|error| format!("Could not write update download file: {error}"))?;
        downloaded += count as u64;
        if total_bytes > 0 {
            let fraction = (downloaded as f64 / total_bytes as f64) * 0.85;
            report(fraction.clamp(0.0, 0.85));
        }
    }

    report(0.85);
    Ok(())
}

fn ps_quote(path: &Path) -> String {
    let escaped = path.to_string_lossy().replace('\'', "''");
    format!("'{escaped}'")
}

fn spawn_swap_script(
    work_dir: &Path,
    stage_dir: &Path,
    target_dir: &Path,
    exe_path: &Path,
) -> Result<(), String> {
    let pid = std::process::id();
    let script_path = work_dir.join("apply-update.ps1");
    let script = format!(
        "\
$pidToWait = {pid}
$stageDir = {stage}
$targetDir = {target}
$workDir = {work}
$exePath = {exe}
for ($i = 0; $i -lt 120; $i++) {{
    if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) {{ break }}
    Start-Sleep -Milliseconds 250
}}
Start-Sleep -Milliseconds 200
$copied = $false
for ($attempt = 0; $attempt -lt 20; $attempt++) {{
    try {{
        Copy-Item -Path (Join-Path $stageDir '*') -Destination $targetDir -Force -ErrorAction Stop
        $copied = $true
        break
    }} catch {{
        Start-Sleep -Milliseconds 250
    }}
}}
Remove-Item -Path $workDir -Recurse -Force -ErrorAction SilentlyContinue
if ($copied) {{
    Start-Process -FilePath $exePath
}}
",
        stage = ps_quote(stage_dir),
        target = ps_quote(target_dir),
        work = ps_quote(work_dir),
        exe = ps_quote(exe_path),
    );

    fs::write(&script_path, script)
        .map_err(|error| format!("Could not write update installer script: {error}"))?;

    let mut command = Command::new("powershell");
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ]);
    command.arg(&script_path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }

    command
        .spawn()
        .map_err(|error| format!("Could not launch update installer: {error}"))?;

    Ok(())
}

fn unique_work_dir() -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("frametag-update-{}-{stamp}", std::process::id()))
}

pub fn apply_update_with_progress(
    update: &ReleaseUpdate,
    report: impl Fn(f64),
) -> Result<(), String> {
    let exe_path = std::env::current_exe()
        .map_err(|error| format!("Could not locate current executable: {error}"))?;
    let target_dir = exe_path
        .parent()
        .ok_or_else(|| "Could not determine application directory.".to_string())?;

    let work_dir = unique_work_dir();
    fs::create_dir_all(&work_dir)
        .map_err(|error| format!("Could not create temporary update folder: {error}"))?;

    let archive_path = work_dir.join(&update.asset_name);
    let stage_dir = work_dir.join("stage");

    let outcome = (|| {
        report(0.0);
        download_archive_with_progress(&update.download_url, &archive_path, &report)?;
        report(0.88);
        extract_update_archive(&archive_path, &stage_dir, target_dir)?;
        let _ = fs::remove_file(&archive_path);
        report(0.95);
        spawn_swap_script(&work_dir, &stage_dir, target_dir, &exe_path)?;
        report(1.0);
        Ok(())
    })();

    if outcome.is_err() {
        let _ = fs::remove_dir_all(&work_dir);
    }

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn temp_test_dir(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("frametag-test-{name}-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_and_compares_versions() {
        assert_eq!(parse_version("v0.1.12"), Some(vec![0, 1, 12]));
        assert_eq!(parse_version("V1.2.3-rc1"), Some(vec![1, 2, 3]));
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("v1..2"), None);

        assert!(is_newer_version("v0.1.2", "v0.1.12"));
        assert!(is_newer_version("v0.1.9", "v0.2"));
        assert!(!is_newer_version("v0.1.0", "v0.1"));
        assert!(!is_newer_version("v0.1.12", "v0.1.2"));
    }

    #[test]
    fn selects_update_zip_before_portable_zip() {
        let both = r#"{
            "tag_name": "v0.1.12",
            "assets": [
                {
                    "name": "frametag-portable-windows-x64.zip",
                    "browser_download_url": "https://example.com/portable.zip"
                },
                {
                    "name": "frametag-update-windows-x64.zip",
                    "browser_download_url": "https://example.com/update.zip"
                }
            ]
        }"#;
        let selected = parse_release_json("v0.1.2", both).unwrap().unwrap();
        assert_eq!(selected.tag, "v0.1.12");
        assert_eq!(selected.asset_name, "frametag-update-windows-x64.zip");
        assert_eq!(selected.download_url, "https://example.com/update.zip");

        let portable_only = r#"{
            "tag_name": "v0.1.12",
            "assets": [
                {
                    "name": "frametag-portable-windows-x64.zip",
                    "browser_download_url": "https://example.com/portable.zip"
                }
            ]
        }"#;
        let fallback = parse_release_json("v0.1.2", portable_only)
            .unwrap()
            .unwrap();
        assert_eq!(fallback.asset_name, "frametag-portable-windows-x64.zip");

        assert_eq!(parse_release_json("v0.1.12", both).unwrap(), None);
    }

    #[test]
    fn extracts_selected_entries_and_preserves_existing_ffmpeg() {
        let root = temp_test_dir("zip-extract");
        let zip_path = root.join("release.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = SimpleFileOptions::default();
            for (name, body) in [
                ("frametag-portable/frametag.exe", b"new-exe".as_slice()),
                ("frametag-portable/README.md", b"new-readme".as_slice()),
                ("frametag-portable/LICENSE", b"new-license".as_slice()),
                ("frametag-portable/ffmpeg.exe", b"new-ffmpeg".as_slice()),
                ("frametag-portable/ffprobe.exe", b"new-ffprobe".as_slice()),
                ("frametag-portable/ignored.txt", b"ignored".as_slice()),
            ] {
                writer.start_file(name, options).unwrap();
                writer.write_all(body).unwrap();
            }
            writer.finish().unwrap();
        }

        let target_with_ffmpeg = root.join("target-existing");
        fs::create_dir_all(&target_with_ffmpeg).unwrap();
        fs::write(target_with_ffmpeg.join("ffmpeg.exe"), b"old-ffmpeg").unwrap();
        fs::write(target_with_ffmpeg.join("ffprobe.exe"), b"old-ffprobe").unwrap();

        let stage_existing = root.join("stage-existing");
        let extracted =
            extract_update_archive(&zip_path, &stage_existing, &target_with_ffmpeg).unwrap();
        assert_eq!(extracted, vec!["frametag.exe", "README.md", "LICENSE"]);
        assert!(stage_existing.join("frametag.exe").exists());
        assert!(!stage_existing.join("ffmpeg.exe").exists());
        assert!(!stage_existing.join("ffprobe.exe").exists());
        assert!(!stage_existing.join("ignored.txt").exists());

        let target_missing_ffmpeg = root.join("target-missing");
        fs::create_dir_all(&target_missing_ffmpeg).unwrap();
        let stage_missing = root.join("stage-missing");
        let extracted_missing =
            extract_update_archive(&zip_path, &stage_missing, &target_missing_ffmpeg).unwrap();
        assert_eq!(
            extracted_missing,
            vec![
                "frametag.exe",
                "README.md",
                "LICENSE",
                "ffmpeg.exe",
                "ffprobe.exe"
            ]
        );
        assert!(stage_missing.join("ffmpeg.exe").exists());
        assert!(stage_missing.join("ffprobe.exe").exists());

        let _ = fs::remove_dir_all(&root);
    }
}
