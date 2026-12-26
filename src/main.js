const { invoke } = window.__TAURI__.core;
const { getCurrentWebview } = window.__TAURI__.webview;

let selectedImagePath = null;
let selectedImagePreview = null;
let pendingUpdatePath = null;

const chatBox = document.getElementById("chat-box");
const promptInput = document.getElementById("prompt-input");
const sendBtn = document.getElementById("send-btn");
const previewBar = document.getElementById("preview-bar");
const previewImg = document.getElementById("preview-img");
const previewName = document.getElementById("preview-name");
const updateModal = document.getElementById("update-modal");
const updateFileLabel = document.getElementById("update-file-label");

function addMessage(text, role, imgSrc = null) {
  const div = document.createElement("div");
  div.className = `msg ${role}`;
  if (imgSrc) {
    const img = document.createElement("img");
    img.src = imgSrc;
    div.appendChild(img);
  }
  div.appendChild(document.createTextNode(text));
  chatBox.appendChild(div);
  chatBox.scrollTop = chatBox.scrollHeight;
  return div;
}

getCurrentWebview().onDragDropEvent(async (event) => {
  if (event.payload.type !== "drop") return;
  const paths = event.payload.paths;
  if (!paths || paths.length === 0) return;

  const filePath = paths[0];
  const lower = filePath.toLowerCase();

  if (lower.endsWith(".appimage")) {
    pendingUpdatePath = filePath;
    updateFileLabel.textContent = filePath;
    updateModal.classList.remove("hidden");
  } else if (lower.endsWith(".png") || lower.endsWith(".jpg") || lower.endsWith(".jpeg") || lower.endsWith(".webp")) {
    try {
      selectedImagePreview = await invoke("read_image_preview", { imagePath: filePath });
      selectedImagePath = filePath;
      previewImg.src = selectedImagePreview;
      previewName.textContent = filePath.split("/").pop();
      previewBar.classList.remove("hidden");
    } catch (err) {
      addMessage("โหลดรูปไม่สำเร็จ: " + err, "bot");
    }
  } else {
    addMessage("รองรับเฉพาะไฟล์รูปภาพ (.png, .jpg, .webp) หรือไฟล์อัปเดต (.AppImage) ครับ", "bot");
  }
});

document.getElementById("clear-img").onclick = () => {
  selectedImagePath = null;
  selectedImagePreview = null;
  previewBar.classList.add("hidden");
};

document.getElementById("cancel-update").onclick = () => {
  pendingUpdatePath = null;
  updateModal.classList.add("hidden");
};

document.getElementById("confirm-update").onclick = async () => {
  if (!pendingUpdatePath) return;
  try {
    await invoke("self_update_linux", { newFilePath: pendingUpdatePath });
  } catch (err) {
    updateModal.classList.add("hidden");
    addMessage("อัปเดตไม่สำเร็จ: " + err, "bot");
  }
};

async function handleSend() {
  const prompt = promptInput.value.trim();
  if (!prompt) return;
  if (!selectedImagePath) {
    addMessage("กรุณาลากรูปภาพเข้ามาใส่ก่อนพิมพ์คำสั่งครับ", "bot");
    return;
  }

  addMessage(prompt, "user", selectedImagePreview);
  promptInput.value = "";
  const statusMsg = addMessage("กำลังแปลคำสั่งและส่งเข้าเครื่องจักรสร้างภาพ...", "bot");

  try {
    const reply = await invoke("edit_image", {
      imagePath: selectedImagePath,
      userPrompt: prompt,
      ollamaUrl: "http://127.0.0.1:11434",
      ollamaModel: "qwen2.5:7b",
      comfyUrl: "http://127.0.0.1:8188",
    });
    statusMsg.textContent = reply;
  } catch (err) {
    statusMsg.textContent = "เกิดข้อผิดพลาด:\n" + err;
  }
}

sendBtn.onclick = handleSend;
promptInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") handleSend();
});
