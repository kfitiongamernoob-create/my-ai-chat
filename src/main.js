window.addEventListener("DOMContentLoaded", () => {
  let selectedImagePath = null;
  let selectedImagePreview = null;
  let pendingUpdatePath = null;
  let pendingOnlineUpdate = null;
  let activeGenUI = null;
  let isGenerating = false;

  const chatBox = document.getElementById("chat-box");
  const promptInput = document.getElementById("prompt-input");
  const sendBtn = document.getElementById("send-btn");
  const stopBtn = document.getElementById("stop-btn");
  const cfgSelect = document.getElementById("cfg-select");
  const stepsSelect = document.getElementById("steps-select");
  const sizeSelect = document.getElementById("size-select");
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

  function setGeneratingState(running) {
    isGenerating = running;
    if (running) {
      sendBtn?.classList.add("hidden");
      stopBtn?.classList.remove("hidden");
      if (stopBtn) {
        stopBtn.disabled = false;
        stopBtn.textContent = "⏹ หยุด";
      }
    } else {
      stopBtn?.classList.add("hidden");
      sendBtn?.classList.remove("hidden");
    }
  }

  function addMessage(text, role, imgSrc = null) {
    if (!chatBox) return null;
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

  function createGeneratingMessage() {
    const div = document.createElement("div");
    div.className = "msg bot";
    div.innerHTML = `
      <div class="gen-card">
        <div class="gen-header">
          <div class="gen-title-wrap">
            <span class="sparkle-spin">✦</span>
            <span class="gen-title">กำลังสร้างสรรค์ภาพของคุณ</span>
          </div>
          <span class="gen-pct">5%</span>
        </div>
        <div class="gen-bar-track">
          <div class="gen-bar-fill" style="width: 5%"></div>
        </div>
        <div class="gen-stage-line">กำลังเตรียมระบบและโหลดตัวแปลคำสั่ง...</div>
      </div>
    `;
    chatBox.appendChild(div);
    chatBox.scrollTop = chatBox.scrollHeight;
    return {
      container: div,
      pctEl: div.querySelector(".gen-pct"),
      barEl: div.querySelector(".gen-bar-fill"),
      stageEl: div.querySelector(".gen-stage-line"),
    };
  }

  function updateGenProgress(percent, stage) {
    if (!activeGenUI) return;
    const p = Math.max(0, Math.min(100, percent));
    if (activeGenUI.pctEl) activeGenUI.pctEl.textContent = `${p}%`;
    if (activeGenUI.barEl) activeGenUI.barEl.style.width = `${p}%`;
    if (activeGenUI.stageEl && stage) activeGenUI.stageEl.textContent = stage;
  }

  function callBackend(cmd, args = {}) {
    const fn = window.__TAURI__?.core?.invoke;
    if (!fn) {
      return Promise.reject("ไม่พบการเชื่อมต่อ Tauri Backend (withGlobalTauri)");
    }
    return fn(cmd, args);
  }

  // รับ Event ความคืบหน้าแบบ Real-time จาก Rust
  try {
    const listenFn = window.__TAURI__?.event?.listen;
    if (listenFn) {
      listenFn("gen-progress", (event) => {
        const data = event.payload;
        if (data && typeof data.percent === "number") {
          updateGenProgress(data.percent, data.stage);
        }
      });
    }
  } catch (_) {}

  async function refreshSetup() {
    try {
      const st = await callBackend("check_setup");
      const badge = document.getElementById("ver-badge");
      if (badge) badge.textContent = "v" + st.app_version;
      if (setupStatus) {
        setupStatus.innerHTML = `
          ตัวแปลคำสั่ง (llama-cli): <b>${st.has_llama ? "✅ พร้อมใช้งาน" : "❌ ยังไม่ได้โหลด"}</b><br>
          ตัวสร้างภาพ (sd-cli): <b>${st.has_sd ? "✅ พร้อมใช้งาน" : "❌ ยังไม่ได้โหลด"}</b><br>
          โมเดลแก้ภาพ (Qwen-Image 2.1): <b>${st.has_edit_model ? "✅ พบไฟล์แล้ว" : "⚠️ ยังไม่พบไฟล์"}</b><br>
          โมเดลแปลไทย Uncen (chat*.gguf): <b>${st.has_llm_model ? "✅ พบไฟล์แล้ว" : "ℹ️ ไม่บังคับ"}</b><br>
          GitHub Token: <b>${st.has_token ? "✅ บันทึกไว้แล้ว" : "ยังไม่ได้ใส่ (ใช้โหมด Public)"}</b><br><br>
          โฟลเดอร์เก็บไฟล์โมเดล:<br><code>${st.models_dir}</code>
        `;
      }
    } catch (err) {
      if (setupStatus) setupStatus.textContent = "ตรวจสอบสถานะไม่ได้: " + err;
    }
  }

  document.getElementById("open-setup")?.addEventListener("click", async () => {
    if (installLog) installLog.textContent = "";
    setupModal?.classList.remove("hidden");
    await refreshSetup();
  });

  document.getElementById("close-setup")?.addEventListener("click", () => {
    setupModal?.classList.add("hidden");
  });

  document.getElementById("save-token-btn")?.addEventListener("click", async () => {
    try {
      const res = await callBackend("save_github_token", { token: tokenInput?.value || "" });
      if (installLog) installLog.textContent = res;
      if (tokenInput) tokenInput.value = "";
      await refreshSetup();
    } catch (err) {
      if (installLog) installLog.textContent = "บันทึก Token ไม่สำเร็จ: " + err;
    }
  });

  document.getElementById("install-btn")?.addEventListener("click", async () => {
    if (installLog) installLog.textContent = "กำลังดาวน์โหลด llama-cli และ sd-cli จาก GitHub (รอสักครู่)...";
    try {
      const res = await callBackend("install_engines");
      if (installLog) installLog.textContent = res;
      await refreshSetup();
    } catch (err) {
      if (installLog) installLog.textContent = "เกิดข้อผิดพลาด: " + err;
    }
  });

  document.getElementById("check-update-btn")?.addEventListener("click", async () => {
    const msg = addMessage("🔄 กำลังเช็กเวอร์ชันใหม่บน GitHub...", "bot");
    try {
      const info = await callBackend("check_app_update");
      if (!info.has_update) {
        if (msg) msg.textContent = `✅ คุณใช้เวอร์ชันล่าสุดอยู่แล้วครับ (v${info.current_version})`;
        return;
      }
      if (msg) msg.textContent = `🎉 พบเวอร์ชันใหม่ v${info.latest_version} (ปัจจุบัน v${info.current_version})`;
      pendingUpdatePath = null;
      pendingOnlineUpdate = info;
      if (updateTitle) updateTitle.textContent = `พบเวอร์ชันใหม่ v${info.latest_version}`;
      if (updateFileLabel) updateFileLabel.textContent = `ไฟล์: ${info.asset_name} (ปัจจุบัน v${info.current_version})`;
      if (updateSub) updateSub.textContent = "กดปุ่มด้านล่างเพื่อดาวน์โหลดและอัปเดตทับอัตโนมัติ (โมเดล AI จะยังอยู่ครบ)";
      if (confirmUpdateBtn) {
        confirmUpdateBtn.textContent = "⬇️ ดาวน์โหลดและอัปเดตทันที";
        confirmUpdateBtn.disabled = false;
      }
      updateModal?.classList.remove("hidden");
    } catch (err) {
      if (msg) msg.textContent = "เช็กอัปเดตไม่สำเร็จ:\n" + err;
    }
  });

  document.getElementById("clear-img")?.addEventListener("click", () => {
    selectedImagePath = null;
    selectedImagePreview = null;
    previewBar?.classList.add("hidden");
  });

  document.getElementById("cancel-update")?.addEventListener("click", () => {
    pendingUpdatePath = null;
    pendingOnlineUpdate = null;
    updateModal?.classList.add("hidden");
  });

  confirmUpdateBtn?.addEventListener("click", async () => {
    try {
      if (pendingOnlineUpdate) {
        confirmUpdateBtn.disabled = true;
        confirmUpdateBtn.textContent = "⏳ กำลังดาวน์โหลดและอัปเดต...";
        await callBackend("download_and_self_update", {
          downloadUrl: pendingOnlineUpdate.download_url,
          useApiAsset: pendingOnlineUpdate.use_api_asset,
        });
      } else if (pendingUpdatePath) {
        await callBackend("self_update_linux", { newFilePath: pendingUpdatePath });
      }
    } catch (err) {
      updateModal?.classList.add("hidden");
      addMessage("อัปเดตไม่สำเร็จ: " + err, "bot");
    }
  });

  stopBtn?.addEventListener("click", async () => {
    if (!isGenerating) return;
    stopBtn.disabled = true;
    stopBtn.textContent = "กำลังหยุด...";
    if (activeGenUI?.stageEl) {
      activeGenUI.stageEl.textContent = "กำลังสั่งหยุดโมเดลและคืนหน่วยความจำ GPU...";
    }
    try {
      await callBackend("stop_generation");
    } catch (_) {}
  });

  async function handleSend() {
    if (isGenerating) return;
    const prompt = (promptInput?.value || "").trim();
    if (!prompt) return;
    if (!selectedImagePath) {
      addMessage("กรุณาลากรูปภาพเข้ามาใส่ก่อนพิมพ์คำสั่งครับ", "bot");
      return;
    }

    const cfgScale = parseFloat(cfgSelect?.value || "3.5");
    const steps = parseInt(stepsSelect?.value || "8", 10);
    const size = parseInt(sizeSelect?.value || "512", 10);

    addMessage(prompt, "user", selectedImagePreview);
    if (promptInput) promptInput.value = "";
    activeGenUI = createGeneratingMessage();
    setGeneratingState(true);

    try {
      const res = await callBackend("edit_image", {
        imagePath: selectedImagePath,
        userPrompt: prompt,
        cfgScale,
        steps,
        size,
      });
      const statusMsg = activeGenUI.container;
      activeGenUI = null;
      statusMsg.innerHTML = "";

      const img = document.createElement("img");
      img.src = res.image_base64;
      img.style.maxWidth = "400px";
      statusMsg.appendChild(img);

      const caption = document.createElement("div");
      caption.style.fontSize = "12px";
      caption.style.color = "#9ca3af";
      caption.textContent = `Prompt: ${res.english_prompt} (CFG ${cfgScale} • ${steps} Steps • ${size}px)`;
      statusMsg.appendChild(caption);

      const actions = document.createElement("div");
      actions.style.cssText = "display:flex;gap:8px;margin-top:12px;";

      const saveBtn = document.createElement("button");
      saveBtn.className = "btn-pri";
      saveBtn.textContent = "💾 บันทึกรูป";
      saveBtn.onclick = async () => {
        const saved = await callBackend("save_output_image", { sourcePath: res.output_path });
        saveBtn.textContent = "✅ บันทึกแล้วที่ Pictures";
        addMessage("บันทึกรูปเรียบร้อยที่: " + saved, "bot");
      };

      const reuseBtn = document.createElement("button");
      reuseBtn.className = "btn-glass";
      reuseBtn.textContent = "✏️ ใช้รูปนี้แก้ต่อ";
      reuseBtn.onclick = () => {
        selectedImagePath = res.output_path;
        selectedImagePreview = res.image_base64;
        if (previewImg) previewImg.src = res.image_base64;
        if (previewName) previewName.textContent = "รูปล่าสุดจากแชท";
        previewBar?.classList.remove("hidden");
      };

      actions.appendChild(saveBtn);
      actions.appendChild(reuseBtn);
      statusMsg.appendChild(actions);
      chatBox.scrollTop = chatBox.scrollHeight;
    } catch (err) {
      if (activeGenUI?.container) {
        if (String(err).includes("CANCELLED")) {
          activeGenUI.container.textContent = "⏹ หยุดการสร้างภาพแล้ว (คืนหน่วยความจำ GPU 8GB เรียบร้อย)";
        } else {
          activeGenUI.container.textContent = "เกิดข้อผิดพลาด:\n" + err;
        }
      }
      activeGenUI = null;
    } finally {
      setGeneratingState(false);
    }
  }

  sendBtn?.addEventListener("click", handleSend);
  promptInput?.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !isGenerating) handleSend();
  });

  try {
    const getWebview = window.__TAURI__?.webview?.getCurrentWebview;
    if (getWebview) {
      getWebview().onDragDropEvent(async (event) => {
        if (event.payload?.type !== "drop") return;
        const paths = event.payload.paths;
        if (!paths || paths.length === 0) return;
        const filePath = paths[0];
        const lower = filePath.toLowerCase();

        if (lower.endsWith(".appimage")) {
          pendingOnlineUpdate = null;
          pendingUpdatePath = filePath;
          if (updateTitle) updateTitle.textContent = "พบไฟล์อัปเดตเวอร์ชันใหม่";
          if (updateFileLabel) updateFileLabel.textContent = filePath;
          if (updateSub) updateSub.textContent = "ระบบจะอัปเดตทับตัวโปรแกรมและรีสตาร์ททันที (โมเดล AI จะยังอยู่ครบ)";
          if (confirmUpdateBtn) {
            confirmUpdateBtn.textContent = "อัปเดตทับและรีสตาร์ท";
            confirmUpdateBtn.disabled = false;
          }
          updateModal?.classList.remove("hidden");
        } else if (/\.(png|jpg|jpeg|webp)$/.test(lower)) {
          try {
            selectedImagePreview = await callBackend("read_image_preview", { imagePath: filePath });
            selectedImagePath = filePath;
            if (previewImg) previewImg.src = selectedImagePreview;
            if (previewName) previewName.textContent = filePath.split("/").pop();
            previewBar?.classList.remove("hidden");
          } catch (err) {
            addMessage("โหลดรูปไม่สำเร็จ: " + err, "bot");
          }
        } else {
          addMessage("รองรับเฉพาะรูปภาพ หรือไฟล์ .AppImage ครับ", "bot");
        }
      });
    }
  } catch (_) {}

  refreshSetup();
});
