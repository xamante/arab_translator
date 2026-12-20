const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

function status(msg, isError = false) {
  $("status").textContent = msg;
  $("status").className = isError ? "err" : "muted";
}

async function load() {
  const s = await invoke("get_settings");
  $("server").value = s.server_url;
  $("shortcut").value = s.shortcut;
  $("autostart").checked = s.autostart;
  $("token").value = "";
  $("token").placeholder = s.has_token ? "Guardado (déjalo vacío para no cambiarlo)" : "";
  $("token-hint").textContent = s.has_token
    ? "Está guardado en el Administrador de credenciales de Windows."
    : "El mismo que usas en la web. Se guarda en el Administrador de credenciales de Windows.";
  status("");
}

async function save() {
  await invoke("save_settings", {
    serverUrl: $("server").value,
    token: $("token").value || null,
    shortcut: $("shortcut").value,
    autostart: $("autostart").checked,
  });
  await load();
}

$("form").addEventListener("submit", async (e) => {
  e.preventDefault();
  try {
    await save();
    status(`Guardado. Selecciona un texto y pulsa ${$("shortcut").value}.`);
  } catch (err) {
    status(String(err), true);
  }
});

$("test").addEventListener("click", async () => {
  status("Probando…");
  try {
    await save();
    const ar = await invoke("test_connection");
    status(`Funciona: «hola» → ${ar}`);
  } catch (err) {
    status(String(err), true);
  }
});

listen("settings:refresh", load);
load();
