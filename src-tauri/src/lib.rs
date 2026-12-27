use base64::{engine::general_purpose, Engine as _};
use reqwest::header::{ACCEPT, AUTHORIZATION};
use serde::Serialize;
use serde_json::Value;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

const DEFAULT_REPO: &str = "kfitiongamernoob-create/my-ai-chat";

#[derive(Default)]
struct ProcessState {
    active_pid: Mutex<Option<u32>>,
    cancel_requested: AtomicBool,
}

fn set_active_pid(app: &tauri::AppHandle, pid: Option<u32>) {
    let state = app.state::<ProcessState>();
    if let Ok(mut guard) = state.active_pid.lock() {
        *guard = pid;
    };
}

fn kill_active_process(state: &ProcessState) {
    state.cancel_requested.store(true, Ordering::SeqCst);
    if let Ok(mut guard) = state.active_pid.lock() {
        if let Some(pid) = guard.take() {
            #[cfg(unix)]
            {
                let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
            }
        }
    };
}

fn kill_all_owned_processes(state: &ProcessState) {
    kill_active_process(state);
    #[cfg(unix)]
    {
        let _ = Command::new("pkill").args(["-9", "-f", "MyAIChat/bin/"]).status();
    }
}

fn app_data_dir() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".local/share/MyAIChat")
}

fn read_saved_token() -> Option<String> {
    let path = app_data_dir().join("github_token.txt");
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn find_binary(dir: &Path, name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_binary(&path, name) {
                return Some(found);
            }
        } else if path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return Some(path);
        }
    }
    None
}

fn find_first_file(dir: &Path, keyword: &str, ext: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let fname = path.file_name()?.to_str()?.to_lowercase();
            if fname.contains(&keyword.to_lowercase()) && fname.ends_with(ext) {
                return Some(path);
            }
        }
    }
    None
}

fn replace_and_restart(new_file_path: &Path) -> Result<(), String> {
    let current_app_path = match env::var("APPIMAGE") {
        Ok(path) => PathBuf::from(path),
        Err(_) => env::current_exe().map_err(|e| e.to_string())?,
    };
    let tmp_path = current_app_path.with_extension("AppImage.new");
    fs::copy(new_file_path, &tmp_path).map_err(|e| format!("คัดลอกไฟล์ใหม่ไม่สำเร็จ: {}", e))?;
    #[cfg(unix)]
    {
        let mut perms = fs::metadata(&tmp_path).map_err(|e| e.to_string())?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&tmp_path, perms).map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp_path, &current_app_path)
        .map_err(|e| format!("อัปเดตทับไม่สำเร็จ: {}", e))?;
    Command::new(&current_app_path)
        .spawn()
        .map_err(|e| format!("เปิดเวอร์ชันใหม่ไม่สำเร็จ: {}", e))?;
    std::process::exit(0);
}

#[derive(Serialize, Clone)]
struct ProgressPayload {
    percent: u8,
    stage: String,
}

fn emit_progress(app: &tauri::AppHandle, percent: u8, stage: &str) {
    let _ = app.emit(
        "gen-progress",
        ProgressPayload {
            percent,
            stage: stage.to_string(),
        },
    );
}

#[derive(Serialize)]
struct SetupStatus {
    has_llama: bool,
    has_sd: bool,
    has_llm_model: bool,
    has_edit_model: bool,
    has_token: bool,
    models_dir: String,
    app_version: String,
}

#[derive(Serialize)]
struct UpdateInfo {
    current_version: String,
    latest_version: String,
    has_update: bool,
    asset_name: String,
    download_url: String,
    use_api_asset: bool,
}

#[derive(Serialize)]
struct EditResult {
    english_prompt: String,
    output_path: String,
    image_base64: String,
}

#[tauri::command]
fn check_setup(app: tauri::AppHandle) -> SetupStatus {
    let base = app_data_dir();
    let bin_dir = base.join("bin");
    let models_dir = base.join("models");
    let _ = fs::create_dir_all(&bin_dir);
    let _ = fs::create_dir_all(&models_dir);

    SetupStatus {
        has_llama: find_binary(&bin_dir, "llama-cli").is_some(),
        has_sd: find_binary(&bin_dir, "sd-cli").is_some(),
        has_llm_model: find_first_file(&models_dir, "chat", ".gguf").is_some(),
        has_edit_model: find_first_file(&models_dir, "qwen_image", ".gguf").is_some(),
        has_token: read_saved_token().is_some(),
        models_dir: models_dir.to_string_lossy().to_string(),
        app_version: app.package_info().version.to_string(),
    }
}

#[tauri::command]
fn save_github_token(token: String) -> Result<String, String> {
    let base = app_data_dir();
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let path = base.join("github_token.txt");
    let clean = token.trim();
    if clean.is_empty() {
        let _ = fs::remove_file(&path);
        Ok("ลบ GitHub Token แล้ว (ใช้โหมด Public)".to_string())
    } else {
        fs::write(&path, clean).map_err(|e| e.to_string())?;
        Ok("บันทึก GitHub Token เรียบร้อยแล้ว".to_string())
    }
}

#[tauri::command]
fn stop_generation(state: tauri::State<'_, ProcessState>) -> Result<String, String> {
    kill_active_process(&state);
    Ok("หยุดการทำงานและคืนหน่วยความจำ GPU เรียบร้อยแล้ว".to_string())
}

#[tauri::command]
async fn check_app_update(app: tauri::AppHandle) -> Result<UpdateInfo, String> {
    let current = app.package_info().version.to_string();
    let token = read_saved_token();

    let client = reqwest::Client::builder()
        .user_agent("MyAIChat-Updater/0.3")
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let api_url = format!("https://api.github.com/repos/{}/releases/latest", DEFAULT_REPO);
    let mut req = client.get(&api_url);
    if let Some(ref t) = token {
        req = req.header(AUTHORIZATION, format!("Bearer {}", t));
    }

    let res = req.send().await.map_err(|e| format!("เชื่อมต่อ GitHub ไม่ได้: {}", e))?;
    if !res.status().is_success() {
        return Err(format!(
            "เช็กอัปเดตไม่ได้ (HTTP {}) — ถ้า Repo เป็น Private กรุณาใส่ GitHub Token ในหน้าตั้งค่าระบบก่อนครับ",
            res.status()
        ));
    }

    let release: Value = res.json().await.map_err(|e| e.to_string())?;
    let tag = release["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    let assets = release["assets"].as_array().ok_or("ไม่พบไฟล์ใน Release ล่าสุด")?;

    let asset = assets
        .iter()
        .find(|a| a["name"].as_str().unwrap_or("").to_lowercase().ends_with(".appimage"))
        .ok_or("ยังไม่มีไฟล์ .AppImage ใน Release ล่าสุด (อาจกำลัง Build อยู่)")?;

    let asset_name = asset["name"].as_str().unwrap_or("MyAIChat.AppImage").to_string();
    let use_api_asset = token.is_some();
    let download_url = if use_api_asset {
        asset["url"].as_str().unwrap_or("").to_string()
    } else {
        asset["browser_download_url"].as_str().unwrap_or("").to_string()
    };

    Ok(UpdateInfo {
        has_update: !tag.is_empty() && tag != current,
        current_version: current,
        latest_version: tag,
        asset_name,
        download_url,
        use_api_asset,
    })
}

#[tauri::command]
async fn download_and_self_update(download_url: String, use_api_asset: bool) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .user_agent("MyAIChat-Updater/0.3")
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| e.to_string())?;

    let mut req = client.get(&download_url);
    if use_api_asset {
        if let Some(t) = read_saved_token() {
            req = req
                .header(AUTHORIZATION, format!("Bearer {}", t))
                .header(ACCEPT, "application/octet-stream");
        }
    }

    let res = req.send().await.map_err(|e| format!("ดาวน์โหลดไฟล์อัปเดตไม่สำเร็จ: {}", e))?;
    if !res.status().is_success() {
        return Err(format!("ดาวน์โหลดไม่สำเร็จ (HTTP {})", res.status()));
    }

    let bytes = res.bytes().await.map_err(|e| e.to_string())?;
    let dl_path = app_data_dir().join("update_download.AppImage");
    fs::write(&dl_path, &bytes).map_err(|e| e.to_string())?;

    replace_and_restart(&dl_path)
}

async fn download_github_asset(repo: &str, patterns: &[&[&str]], out_dir: &Path) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent("MyAIChat-App/0.3")
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| e.to_string())?;

    let api_url = format!("https://api.github.com/repos/{}/releases?per_page=10", repo);
    let mut req = client.get(&api_url);
    if let Some(t) = read_saved_token() {
        req = req.header(AUTHORIZATION, format!("Bearer {}", t));
    }

    let res = req
        .send()
        .await
        .map_err(|e| format!("เช็กเวอร์ชัน {} ไม่ได้: {}", repo, e))?;
    if !res.status().is_success() {
        return Err(format!("เช็กเวอร์ชัน {} ไม่ได้ (HTTP {})", repo, res.status()));
    }

    let releases: Value = res.json().await.map_err(|e| e.to_string())?;
    let release_list = releases.as_array().ok_or("ไม่พบรายการ Release")?;

    let mut matched: Option<(&str, &str)> = None;
    'outer: for rel in release_list {
        let Some(assets) = rel["assets"].as_array() else { continue };
        for keys in patterns {
            if let Some(a) = assets.iter().find(|a| {
                let name = a["name"].as_str().unwrap_or("").to_lowercase();
                let is_archive = name.ends_with(".zip")
                    || name.ends_with(".tar.gz")
                    || name.ends_with(".tgz")
                    || name.ends_with(".tar.xz");
                let is_other_arch = name.contains("arm64")
                    || name.contains("aarch64")
                    || name.contains("s390x")
                    || name.contains("riscv")
                    || name.contains("ppc64");
                is_archive && !is_other_arch && keys.iter().all(|k| name.contains(k))
            }) {
                if let (Some(n), Some(u)) = (a["name"].as_str(), a["browser_download_url"].as_str()) {
                    matched = Some((n, u));
                    break 'outer;
                }
            }
        }
    }

    let (name, dl_url) = matched.ok_or_else(|| {
        format!("ไม่พบไฟล์ Linux ที่รองรับใน 10 Release ล่าสุดของ {}", repo)
    })?;

    let bytes = client
        .get(dl_url)
        .send()
        .await
        .map_err(|e| format!("ดาวน์โหลด {} ไม่สำเร็จ: {}", name, e))?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;

    let archive_path = out_dir.join(name);
    fs::write(&archive_path, &bytes).map_err(|e| e.to_string())?;

    let status = if name.ends_with(".zip") {
        Command::new("unzip").args(["-o", "-q"]).arg(&archive_path).arg("-d").arg(out_dir).status()
    } else {
        Command::new("tar").args(["-xf"]).arg(&archive_path).arg("-C").arg(out_dir).status()
    }
    .map_err(|e| format!("แตกไฟล์ {} ไม่สำเร็จ: {}", name, e))?;

    let _ = fs::remove_file(&archive_path);
    if !status.success() {
        return Err(format!("แตกไฟล์ {} ล้มเหลว", name));
    }
    Ok(name.to_string())
}

#[tauri::command]
async fn install_engines() -> Result<String, String> {
    let bin_dir = app_data_dir().join("bin");
    let llama_dir = bin_dir.join("llama");
    let sd_dir = bin_dir.join("sd");
    fs::create_dir_all(&llama_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&sd_dir).map_err(|e| e.to_string())?;

    let mut logs = Vec::new();

    if find_binary(&bin_dir, "llama-cli").is_none() {
        let f = download_github_asset(
            "ggml-org/llama.cpp",
            &[
                &["ubuntu", "vulkan", "x64"],
                &["ubuntu", "x64"],
                &["ubuntu", "x86_64"],
                &["linux", "x64"],
                &["linux", "x86_64"],
                &["ubuntu"],
                &["linux"],
            ],
            &llama_dir,
        )
        .await?;
        logs.push(format!("ติดตั้ง llama-cli สำเร็จ ({})", f));
    }
    if find_binary(&bin_dir, "sd-cli").is_none() {
        let f = download_github_asset(
            "leejet/stable-diffusion.cpp",
            &[
                &["linux", "x86_64", "vulkan"],
                &["linux", "vulkan"],
                &["ubuntu", "vulkan"],
                &["linux", "x86_64"],
                &["ubuntu", "x64"],
                &["linux"],
            ],
            &sd_dir,
        )
        .await?;
        logs.push(format!("ติดตั้ง sd-cli สำเร็จ ({})", f));
    }

    #[cfg(unix)]
    for bin_name in ["llama-cli", "sd-cli"] {
        if let Some(p) = find_binary(&bin_dir, bin_name) {
            if let Ok(meta) = fs::metadata(&p) {
                let mut perms = meta.permissions();
                perms.set_mode(0o755);
                let _ = fs::set_permissions(&p, perms);
            }
        }
    }

    if logs.is_empty() {
        Ok("ตัวรันทั้งหมดติดตั้งเรียบร้อยอยู่แล้วครับ".to_string())
    } else {
        Ok(logs.join("\n"))
    }
}

#[tauri::command]
fn read_image_preview(image_path: String) -> Result<String, String> {
    let bytes = fs::read(&image_path).map_err(|e| format!("อ่านรูปไม่สำเร็จ: {}", e))?;
    let ext = PathBuf::from(&image_path).extension().and_then(|s| s.to_str()).unwrap_or("png").to_lowercase();
    let mime = match ext.as_str() { "jpg" | "jpeg" => "image/jpeg", "webp" => "image/webp", _ => "image/png" };
    Ok(format!("data:{};base64,{}", mime, general_purpose::STANDARD.encode(bytes)))
}

#[tauri::command]
fn save_output_image(source_path: String) -> Result<String, String> {
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let pic_dir = PathBuf::from(home).join("Pictures/MyAIChat");
    fs::create_dir_all(&pic_dir).map_err(|e| e.to_string())?;
    let fname = PathBuf::from(&source_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("edited.png")
        .to_string();
    let dest = pic_dir.join(fname);
    fs::copy(&source_path, &dest).map_err(|e| format!("บันทึกรูปไม่สำเร็จ: {}", e))?;
    Ok(dest.to_string_lossy().to_string())
}

#[tauri::command]
fn self_update_linux(new_file_path: String) -> Result<(), String> {
    replace_and_restart(Path::new(&new_file_path))
}

fn clean_llama_output(raw: &str) -> Option<String> {
    for line in raw.lines() {
        let trimmed = line.trim().trim_matches('"').trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if lower.contains("loading model")
            || lower.contains("eof by user")
            || lower.starts_with("build:")
            || lower.starts_with("main:")
            || lower.starts_with("llama_")
            || lower.starts_with("ggml_")
            || lower.starts_with("> ")
            || lower.starts_with("english:")
        {
            continue;
        }
        return Some(trimmed.to_string());
    }
    None
}

fn parse_step_progress(line: &str) -> Option<(u8, String)> {
    let clean = line.trim();
    if clean.is_empty() {
        return None;
    }
    let lower = clean.to_lowercase();
    if lower.contains("loading") {
        return Some((32, "กำลังโหลดโมเดลเข้าหน่วยความจำ GPU GTX 1080...".to_string()));
    }
    if lower.contains("decoding") || lower.contains("vae") {
        return Some((92, "กำลังถอดรหัสภาพความละเอียดสูง (VAE)...".to_string()));
    }
    if lower.contains('|') {
        for token in clean.split_whitespace() {
            let t = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '/');
            if let Some((cur_s, tot_s)) = t.split_once('/') {
                if let (Ok(cur), Ok(tot)) = (cur_s.parse::<u32>(), tot_s.parse::<u32>()) {
                    if tot > 0 && cur <= tot && tot <= 50 {
                        let pct = (35 + (cur * 55 / tot)).min(90) as u8;
                        return Some((pct, format!("กำลังสร้างรายละเอียดภาพ (Step {}/{})...", cur, tot)));
                    }
                }
            }
        }
    }
    None
}

#[tauri::command]
async fn edit_image(
    app: tauri::AppHandle,
    image_path: String,
    user_prompt: String,
    cfg_scale: Option<f32>,
    steps: Option<u32>,
    size: Option<u32>,
) -> Result<EditResult, String> {
    tokio::task::spawn_blocking(move || {
        {
            let state = app.state::<ProcessState>();
            state.cancel_requested.store(false, Ordering::SeqCst);
        }

        let cfg_val = cfg_scale.unwrap_or(3.5).clamp(1.0, 10.0);
        let steps_val = steps.unwrap_or(8).clamp(4, 30);
        let size_val = size.unwrap_or(512).clamp(256, 1024);

        let cfg_str = format!("{:.1}", cfg_val);
        let steps_str = steps_val.to_string();
        let size_str = size_val.to_string();

        let base = app_data_dir();
        let bin_dir = base.join("bin");
        let models_dir = base.join("models");
        let out_dir = base.join("outputs");
        fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

        emit_progress(&app, 6, "กำลังวิเคราะห์คำสั่งและเตรียมระบบ...");

        // ขั้นที่ 1: แปลคำสั่งไทยเป็นอังกฤษด้วย llama-cli (ทำงานเสร็จปิดตัวลง คืน VRAM 8GB ทันที)
        let mut english_prompt = user_prompt.clone();
        if let (Some(llama_bin), Some(chat_model)) = (
            find_binary(&bin_dir, "llama-cli"),
            find_first_file(&models_dir, "chat", ".gguf"),
        ) {
            emit_progress(&app, 14, "กำลังแปลคำสั่งภาษาไทยเป็นอังกฤษ (Uncensored LLM)...");
            let sys_prompt = format!(
                "Translate this Thai image editing request into one concise English editing instruction. Output ONLY the English prompt.\nRequest: {}\nEnglish:",
                user_prompt
            );
            let mut cmd = Command::new(&llama_bin);
            if let Some(parent) = llama_bin.parent() {
                cmd.env("LD_LIBRARY_PATH", parent);
            }
            if let Ok(child) = cmd
                .args(["-m"])
                .arg(&chat_model)
                .args([
                    "-p", &sys_prompt,
                    "-n", "96",
                    "--no-display-prompt",
                    "--simple-io",
                    "--no-cnv",
                    "--log-disable",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            {
                set_active_pid(&app, Some(child.id()));
                if let Ok(output) = child.wait_with_output() {
                    let raw = String::from_utf8_lossy(&output.stdout);
                    if let Some(clean) = clean_llama_output(&raw) {
                        english_prompt = clean;
                    }
                }
                set_active_pid(&app, None);
            }
        }

        if app.state::<ProcessState>().cancel_requested.load(Ordering::SeqCst) {
            return Err("CANCELLED".to_string());
        }

        emit_progress(&app, 25, "คืน VRAM เรียบร้อย — กำลังเริ่มโมเดลบน GTX 1080...");

        // ขั้นที่ 2: รัน sd-cli บน GTX 1080 (8GB VRAM)
        let sd_bin = find_binary(&bin_dir, "sd-cli")
            .ok_or("ยังไม่ได้ติดตั้งตัวรัน sd-cli กรุณากดปุ่ม 'ตั้งค่าระบบ' มุมขวาบนก่อนครับ")?;

        let diff_model = find_first_file(&models_dir, "qwen_image", ".gguf")
            .ok_or_else(|| format!("ไม่พบไฟล์โมเดลแก้ภาพ (qwen_image*.gguf) ในโฟลเดอร์ {}", models_dir.display()))?;
        let vae_model = find_first_file(&models_dir, "vae", ".safetensors")
            .ok_or_else(|| format!("ไม่พบไฟล์ VAE (*vae*.safetensors) ในโฟลเดอร์ {}", models_dir.display()))?;
        let vl_model = find_first_file(&models_dir, "qwen3vl", ".gguf")
            .ok_or_else(|| format!("ไม่พบไฟล์ Text Encoder (Qwen3VL*.gguf) ในโฟลเดอร์ {}", models_dir.display()))?;
        let mmproj_model = find_first_file(&models_dir, "mmproj", ".gguf")
            .ok_or_else(|| format!("ไม่พบไฟล์ Vision (mmproj*.gguf) ในโฟลเดอร์ {}", models_dir.display()))?;

        let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let out_path = out_dir.join(format!("edit_{}.png", ts));

        let mut sd_cmd = Command::new(&sd_bin);
        if let Some(parent) = sd_bin.parent() {
            sd_cmd.env("LD_LIBRARY_PATH", parent);
        }
        sd_cmd.env("GGML_VK_VISIBLE_DEVICES", "0");

        let mut child = sd_cmd
            .arg("--diffusion-model").arg(&diff_model)
            .arg("--vae").arg(&vae_model)
            .arg("--llm").arg(&vl_model)
            .arg("--llm_vision").arg(&mmproj_model)
            .arg("-r").arg(&image_path)
            .arg("-p").arg(&english_prompt)
            .args([
                "-W", &size_str,
                "-H", &size_str,
                "--offload-to-cpu",
                "--vae-tiling",
                "--attn-type", "off,diffusion=flash",
                "--cfg-scale", &cfg_str,
                "--steps", &steps_str,
                "--seed", "-1",
            ])
            .arg("-o").arg(&out_path)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("รัน sd-cli ไม่สำเร็จ: {}", e))?;

        set_active_pid(&app, Some(child.id()));

        let mut err_buf = String::new();
        let mut last_pct: u8 = 25;
        if let Some(mut stderr) = child.stderr.take() {
            let mut chunk = [0u8; 512];
            let mut pending = String::new();
            while let Ok(n) = stderr.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&chunk[..n]);
                err_buf.push_str(&text);
                pending.push_str(&text);
                while let Some(pos) = pending.find(|c| c == '\r' || c == '\n') {
                    let line = pending[..pos].to_string();
                    pending = pending[pos + 1..].to_string();
                    if let Some((pct, msg)) = parse_step_progress(&line) {
                        if pct >= last_pct {
                            last_pct = pct;
                            emit_progress(&app, pct, &msg);
                        }
                    }
                }
            }
        }

        let status = child.wait().map_err(|e| e.to_string())?;
        set_active_pid(&app, None);

        if app.state::<ProcessState>().cancel_requested.load(Ordering::SeqCst) {
            return Err("CANCELLED".to_string());
        }

        if !status.success() || !out_path.exists() {
            return Err(format!(
                "สร้างภาพไม่สำเร็จ:\n{}",
                err_buf.chars().rev().take(600).collect::<String>().chars().rev().collect::<String>()
            ));
        }

        emit_progress(&app, 97, "กำลังเตรียมแสดงผลรูปภาพ...");
        let img_bytes = fs::read(&out_path).map_err(|e| e.to_string())?;
        emit_progress(&app, 100, "เสร็จสมบูรณ์");

        Ok(EditResult {
            english_prompt,
            output_path: out_path.to_string_lossy().to_string(),
            image_base64: format!("data:image/png;base64,{}", general_purpose::STANDARD.encode(img_bytes)),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(ProcessState::default())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                let state = window.state::<ProcessState>();
                kill_all_owned_processes(&state);
            }
        })
        .invoke_handler(tauri::generate_handler![
            check_setup,
            save_github_token,
            check_app_update,
            download_and_self_update,
            install_engines,
            read_image_preview,
            save_output_image,
            self_update_linux,
            stop_generation,
            edit_image
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let state = app_handle.state::<ProcessState>();
                kill_all_owned_processes(&state);
            }
        });
}
// END OF FILE
