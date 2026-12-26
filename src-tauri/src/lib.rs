use base64::{engine::general_purpose, Engine as _};
use reqwest::multipart;
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[tauri::command]
fn read_image_preview(image_path: String) -> Result<String, String> {
    let bytes = fs::read(&image_path).map_err(|e| format!("อ่านรูปไม่สำเร็จ: {}", e))?;
    let ext = PathBuf::from(&image_path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("png")
        .to_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "image/png",
    };
    Ok(format!("data:{};base64,{}", mime, general_purpose::STANDARD.encode(bytes)))
}

#[tauri::command]
fn self_update_linux(new_file_path: String) -> Result<(), String> {
    let current_app_path = match env::var("APPIMAGE") {
        Ok(path) => PathBuf::from(path),
        Err(_) => env::current_exe().map_err(|e| e.to_string())?,
    };

    let tmp_path = current_app_path.with_extension("AppImage.new");
    fs::copy(&new_file_path, &tmp_path).map_err(|e| format!("คัดลอกไฟล์ใหม่ไม่สำเร็จ: {}", e))?;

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

#[tauri::command]
async fn edit_image(
    image_path: String,
    user_prompt: String,
    ollama_url: String,
    ollama_model: String,
    comfy_url: String,
) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;

    // ขั้นที่ 1: แปลคำสั่งภาษาไทยด้วย Local Uncensored LLM และสั่ง keep_alive: 0 เพื่อคืน VRAM 8GB ทันที
    let sys_instruction = format!(
        "Translate this image editing request into a short, clear English instruction for an image editing AI. Output ONLY the English prompt.\nRequest: {}",
        user_prompt
    );
    let llm_res = client
        .post(format!("{}/api/generate", ollama_url.trim_end_matches('/')))
        .json(&json!({
            "model": ollama_model,
            "prompt": sys_instruction,
            "stream": false,
            "keep_alive": 0
        }))
        .send()
        .await
        .map_err(|e| format!("เชื่อมต่อ Ollama ไม่ได้ (เปิด Ollama อยู่ไหมครับ?): {}", e))?;

    let llm_json: Value = llm_res.json().await.map_err(|e| e.to_string())?;
    let english_prompt = llm_json["response"]
        .as_str()
        .unwrap_or(&user_prompt)
        .trim()
        .to_string();

    // ขั้นที่ 2: อัปโหลดรูปต้นฉบับไปที่ ComfyUI
    let img_bytes = fs::read(&image_path).map_err(|e| format!("อ่านรูปไม่ได้: {}", e))?;
    let file_name = PathBuf::from(&image_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("input.png")
        .to_string();

    let part = multipart::Part::bytes(img_bytes).file_name(file_name.clone());
    let form = multipart::Form::new().part("image", part);

    let upload_res = client
        .post(format!("{}/upload/image", comfy_url.trim_end_matches('/')))
        .multipart(form)
        .send()
        .await
        .map_err(|e| {
            format!(
                "แปลคำสั่งเสร็จแล้ว: \"{}\"\nแต่เชื่อมต่อ ComfyUI ไม่ได้: {}",
                english_prompt, e
            )
        })?;

    let upload_json: Value = upload_res.json().await.map_err(|e| e.to_string())?;
    let uploaded_name = upload_json["name"].as_str().unwrap_or(&file_name);

    // ขั้นที่ 3: โหลด Workflow JSON จาก ~/.local/share/MyAIChat/edit_workflow.json แล้วส่งยิงงาน
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let wf_path = PathBuf::from(home).join(".local/share/MyAIChat/edit_workflow.json");

    if !wf_path.exists() {
        return Ok(format!(
            "แปลคำสั่งสำเร็จ: \"{}\"\nอัปโหลดรูปเข้า ComfyUI แล้ว ({})\n\nกรุณานำไฟล์ Workflow (API Format) ไปวางที่: {}",
            english_prompt,
            uploaded_name,
            wf_path.display()
        ));
    }

    let wf_text = fs::read_to_string(&wf_path)
        .map_err(|e| format!("อ่าน Workflow ไม่ได้: {}", e))?
        .replace("{{PROMPT}}", &english_prompt.replace('"', "\\\""))
        .replace("{{IMAGE_NAME}}", uploaded_name);

    let wf_json: Value = serde_json::from_str(&wf_text)
        .map_err(|e| format!("ไฟล์ edit_workflow.json รูปแบบไม่ถูกต้อง: {}", e))?;

    let prompt_res = client
        .post(format!("{}/prompt", comfy_url.trim_end_matches('/')))
        .json(&json!({ "prompt": wf_json }))
        .send()
        .await
        .map_err(|e| format!("ส่งงานเข้า ComfyUI ไม่สำเร็จ: {}", e))?;

    let prompt_json: Value = prompt_res.json().await.map_err(|e| e.to_string())?;
    Ok(format!(
        "ส่งงานสร้างภาพแล้ว!\nPrompt: \"{}\"\nComfyUI Prompt ID: {}",
        english_prompt,
        prompt_json["prompt_id"].as_str().unwrap_or("unknown")
    ))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            read_image_preview,
            self_update_linux,
            edit_image
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
