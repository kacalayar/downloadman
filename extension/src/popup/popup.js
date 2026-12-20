import { DEFAULT_PREFS } from "../rules.js";

const api = globalThis.browser ?? globalThis.chrome;
const badge = document.getElementById("status-badge");
const detail = document.getElementById("status-detail");
const toggle = document.getElementById("enabled-toggle");
const excluded = document.getElementById("excluded-hosts");
const saveBtn = document.getElementById("save-btn");
const savedNote = document.getElementById("saved-note");

async function init() {
  const prefs = { ...DEFAULT_PREFS, ...(await api.storage.local.get(DEFAULT_PREFS)) };
  toggle.checked = Boolean(prefs.enabled);
  excluded.value = (prefs.excludedHosts || []).join("\n");

  api.runtime.sendMessage({ type: "ping_host" }, (resp) => {
    if (resp && resp.type === "pong") {
      badge.textContent = `Connected v${resp.version}`;
      badge.className = "badge ok";
      detail.textContent = "";
    } else {
      badge.textContent = "Disconnected";
      badge.className = "badge err";
      detail.textContent = resp?.message || "Native host did not respond.";
    }
  });
}

saveBtn.addEventListener("click", async () => {
  const excludedHosts = excluded.value
    .split(/\r?\n/)
    .map((s) => s.trim().toLowerCase())
    .filter(Boolean);

  await api.storage.local.set({
    enabled: toggle.checked,
    excludedHosts,
  });
  savedNote.textContent = "Saved!";
  setTimeout(() => {
    savedNote.textContent = "";
  }, 1500);
});

void init();
