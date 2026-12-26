const { invoke } = window.__TAURI__.core;
const { getCurrentWebview } = window.__TAURI__.webview;

let selectedImagePath = null, selectedImagePreview = null;
let pendingUpdatePath = null, pendingOnlineUpdate = null;

const chatBox = document.getElementById("chat-box");
const promptInput = document.getElementById("prompt-input");
const previewBar = document.getElementById("preview-bar");
const previewImg = document.getElementById("preview-img");
const previewName = document.getElementById("preview-name");
const updateModal = document.getElementById("update-modal");
const updateTitle = document.getElementById("update-title");
const updateFileLabel = document.getElementById("update-file-label");
const updateSub = document.getElementById("update-sub");
const confirmUpdateBtn = document.getElementById("confirm-update");
const setupModal = document.getElementById("setup-modal");
const setupStatus = document.getElementById("setup-status");
const installLog = document.getElementById("install-log");
const tokenInput = document.getElementById("token-input");

function addMessage(text, role, imgSrc = null) {
  const div = document.createElement("div");
  div.className = `msg ${role}`;
  if (imgSrc) {
    const img = document.createElement("img");
    img.src = imgSrc;
    div.appendChild(img);
  }
  const span = document.createElement("div");
  span.textContent = text;
  div.appendChild(span);
  chatBox.appendChild(div);
  chatBox.scrollTop = chatBox.scrollHeight;
  return div;
}

async function refreshSetup() {
  const st = await invoke("check_setup");
  document.getElementById("ver-badge").textContent = "v" + st.app_version;
  setupStatus.innerHTML = `
    ตัวแปลคำสั่ง (llama-cli): <b>${st.has_llama ? "✅ พร้อมใช้งาน" : "❌ ยังไม่ได้โหลด"}</b><br>
    ตัวสร้างภาพ (sd-cli): <b>${st.has_sd ? "✅ พร้อมใช้งาน" : "❌ ยังไม่ได้โหลด"}</b><br>
    โมเดลแก้ภาพ (Qwen-Image 2.1): <b>${st.has_edit_model ? "✅ พบไฟล์แล้ว" : "⚠️ ยังไม่พบไฟล์"}</b><br>
    โมเดลแปลไทย Uncen (chat*.gguf): <b>${st.has_llm_model ? "✅ พบไฟล์แล้ว" : "ℹ️ ไม่บังคับ"}</b><br>
    GitHub Token: <b>${st.has_token ? "✅ บันทึกไว้แล้ว" : "ยังไม่ได้ใส่ (ใช้โหมด Public)"}</b><br><br>
    โฟลเดอร์เก็บไฟล์โมเดล:<br><code>${st.models_dir}</code>
  `;
}

refreshSetup().catch(() => {});

document.getElementById("open-setup").onclick = async () => {
  installLog.textContent = "";
  setupModal.classList.remove("hidden");
  await refreshSetup();
};
document.getElementById("close-setup").onclick = () => setupModal.classList.add("hidden");

document.getElementById("save-token-btn").onclick = async () => {
  try {
    installLog.textContent = await invoke("save_github_token", { token: tokenInput.value });
    tokenInput.value = "";
    await refreshSetup();
  } catch (err) {
    installLog.textContent = "บันทึก Token ไม่สำเร็จ: " + err;
  }
};

document.getElementById("install-btn").onclick = async () => {
  installLog.textContent = "กำลังดาวน์โหลด llama-cli และ sd-cli จาก GitHub (รอสักครู่)...";
  try {
    installLog.textContent = await invoke("install_engines");
    await refreshSetup();
  } catch (err) {
    installLog.textContent = "เกิดข้อผิดพลาด: " + err;
  }
};

document.getElementById("check-update-btn").onclick = async () => {
  const msg = addMessage("🔄 กำลังเช็กเวอร์ชันใหม่บน GitHub...", "bot");
  try {
    const info = await invoke("check_app_update");
    if (!info.has_update) {
      msg.textContent = `✅ คุณใช้เวอร์ชันล่าสุดอยู่แล้วครับ (v${info.current_version})`;
      return;
    }
    msg.textContent = `🎉 พบเวอร์ชันใหม่ v${info.latest_version} (ปัจจุบัน v${info.current_version})`;
    pendingUpdatePath = null;
    pendingOnlineUpdate = info;
    updateTitle.textContent = `พบเวอร์ชันใหม่ v${info.latest_version}`;
    updateFileLabel.textContent = `ไฟล์: ${info.asset_name} (ปัจจุบัน v${info.current_version})`;
    updateSub.textContent = "กดปุ่มด้านล่างเพื่อดาวน์โหลดและอัปเดตทับอัตโนมัติ (โมเดล AI จะยังอยู่ครบ)";
    confirmUpdateBtn.textContent = "⬇️ ดาวน์โหลดและอัปเดตทันที";
    confirmUpdateBtn.disabled = false;
    updateModal.classList.remove("hidden");
  } catch (err) {
    msg.textContent = "เช็กอัปเดตไม่สำเร็จ:\n" + err;
  }
};

getCurrentWebview().onDragDropEvent(async (event) => {
  if (event.payload.type !== "drop") return;
  const paths = event.payload.paths;
  if (!paths || paths.length === 0) return;
  const filePath = paths[0], lower = filePath.toLowerCase();
  if (lower.endsWith(".appimage")) {
    pendingOnlineUpdate = null;
    pendingUpdatePath = filePath;
    updateTitle.textContent = "พบไฟล์อัปเดตเวอร์ชันใหม่";
    updateFileLabel.textContent = filePath;
    updateSub.textContent = "ระบบจะอัปเดตทับตัวโปรแกรมและรีสตาร์ททันที (โมเดล AI จะยังอยู่ครบ)";
    confirmUpdateBtn.textContent = "อัปเดตทับและรีสตาร์ท";
    confirmUpdateBtn.disabled = false;
    updateModal.classList.remove("hidden");
  } else if (/\.(png|jpg|jpeg|webp)$/.test(lower)) {
    try {
      selectedImagePreview = await invoke("read_image_preview", { imagePath: filePath });
      selectedImagePath = filePath;
      previewImg.src = selectedImagePreview;
      previewName.textContent = filePath.split("/").pop();
      previewBar.classList.remove("hidden");
    } catch (err) { addMessage("โหลดรูปไม่สำเร็จ: " + err, "bot"); }
  } else { addMessage("รองรับเฉพาะรูปภาพ หรือไฟล์ .AppImage ครับ", "bot"); }
});

document.getElementById("clear-img").onclick = () => {
  selectedImagePath = null; selectedImagePreview = null; previewBar.classList.add("hidden");
};
document.getElementById("cancel-update").onclick = () => {
  pendingUpdatePath = null; pendingOnlineUpdate = null; updateModal.classList.add("hidden");
};
confirmUpdateBtn.onclick = async () => {
  try {
    if (pendingOnlineUpdate) {
      confirmUpdateBtn.disabled = true;
      confirmUpdateBtn.textContent = "⏳ กำลังดาวน์โหลดและอัปเดต...";
      await invoke("download_and_self_update", {
        downloadUrl: pendingOnlineUpdate.download_url,
        useApiAsset: pendingOnlineUpdate.use_api_asset,
      });
    } else if (pendingUpdatePath) {
      await invoke("self_update_linux", { newFilePath: pendingUpdatePath });
    }
  } catch (err) {
    updateModal.classList.add("hidden");
    addMessage("อัปเดตไม่สำเร็จ: " + err, "bot");
  }
};

async function handleSend() {
  const prompt = promptInput.value.trim();
  if (!prompt) return;
  if (!selectedImagePath) { addMessage("กรุณาลากรูปภาพเข้ามาใส่ก่อนพิมพ์คำสั่งครับ", "bot"); return; }

  addMessage(prompt, "user", selectedImagePreview);
  promptInput.value = "";
  const statusMsg = addMessage("⏳ กำลังแปลคำสั่งและสร้างภาพบน GPU 8GB (รอประมาณ 30-60 วินาที)...", "bot");

  try {
    const res = await invoke("edit_image", { imagePath: selectedImagePath, userPrompt: prompt });
    statusMsg.innerHTML = "";
    const img = document.createElement("img");
    img.src = res.image_base64;
    img.style.maxWidth = "380px";
    statusMsg.appendChild(img);

    const caption = document.createElement("div");
    caption.style.fontSize = "12px";
    caption.style.color = "#9ca3af";
    caption.textContent = `Prompt: ${res.english_prompt}`;
    statusMsg.appendChild(caption);

    const actions = document.createElement("div");
    actions.style.cssText = "display:flex;gap:8px;margin-top:10px;";

    const saveBtn = document.createElement("button");
    saveBtn.className = "btn-pri";
    saveBtn.textContent = "💾 บันทึกรูป";
    saveBtn.onclick = async () => {
      const saved = await invoke("save_output_image", { sourcePath: res.output_path });
      saveBtn.textContent = "✅ บันทึกแล้วที่ Pictures";
      addMessage("บันทึกรูปเรียบร้อยที่: " + saved, "bot");
    };

    const reuseBtn = document.createElement("button");
    reuseBtn.className = "btn-sec";
    reuseBtn.textContent = "✏️ ใช้รูปนี้แก้ต่อ";
    reuseBtn.onclick = () => {
      selectedImagePath = res.output_path;
      selectedImagePreview = res.image_base64;
      previewImg.src = res.image_base64;
      previewName.textContent = "รูปล่าสุดจากแชท";
      previewBar.classList.remove("hidden");
    };

    actions.appendChild(saveBtn);
    actions.appendChild(reuseBtn);
    statusMsg.appendChild(actions);
    chatBox.scrollTop = chatBox.scrollHeight;
  } catch (err) {
    status
