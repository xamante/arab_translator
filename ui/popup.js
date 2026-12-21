// Ventanita de traducción. Rust le manda cuatro eventos:
//   popup:loading {text}
//   popup:partial {ar | translit | es}   cada campo en cuanto el servidor lo tiene
//   popup:result {ar, translit, es, palabras, ...}   la traducción completa
//   popup:error {message}
// Todo el texto se pone con textContent: viene de lo que seleccionaste y del
// servidor, nunca se interpreta como HTML.

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

let current = null;      // traducción completa que se está mostrando
let pending = false;     // esperando una traducción (acepta parciales)
const audioCache = new Map();  // audio_url → blob URL
let player = null;

function show(section) {
  for (const id of ["loading", "error", "result"]) $(id).hidden = id !== section;
}

function renderWords(palabras) {
  const body = $("words-body");
  body.replaceChildren();
  for (const w of palabras || []) {
    const tr = document.createElement("tr");
    const ar = document.createElement("td");
    ar.className = "ar";
    ar.lang = "ar";
    ar.textContent = w.ar;
    const tl = document.createElement("td");
    tl.className = "tr";
    tl.textContent = w.translit;
    const es = document.createElement("td");
    es.textContent = w.es;
    tr.append(ar, tl, es);
    body.append(tr);
  }
  $("words").hidden = !(palabras && palabras.length);
  $("words").querySelector("summary").textContent = `Palabras (${(palabras || []).length})`;
}

async function audioFor(item) {
  if (audioCache.has(item.audio_url)) return audioCache.get(item.audio_url);
  const b64 = await invoke("fetch_audio", { audioUrl: item.audio_url });
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  const url = URL.createObjectURL(new Blob([bytes], { type: "audio/mpeg" }));
  audioCache.set(item.audio_url, url);
  return url;
}

async function play(rate) {
  if (!current || !current.audio_url) return;
  const item = current;
  $("audio-error").hidden = true;
  $("play").disabled = $("slow").disabled = true;
  try {
    const url = await audioFor(item);
    if (item !== current) return;  // llegó otra traducción mientras tanto
    if (player) player.pause();
    player = new Audio(url);
    player.preservesPitch = true;
    player.playbackRate = rate;
    await player.play();
  } catch (e) {
    // Si falla al reproducir, el blob no vale: que la próxima vez se descargue de nuevo.
    audioCache.delete(item.audio_url);
    $("audio-error").textContent = `No se pudo reproducir el audio: ${e}`;
    $("audio-error").hidden = false;
  } finally {
    $("play").disabled = $("slow").disabled = false;
  }
}

listen("popup:loading", (e) => {
  current = null;
  pending = true;
  if (player) player.pause();
  $("src").textContent = e.payload.text;
  show("loading");
});

// Lo primero que llega es el árabe: se enseña ya, y los botones y las
// palabras aparecen cuando llega la traducción completa.
listen("popup:partial", (e) => {
  if (!pending) return;
  const p = e.payload;
  if ($("result").hidden) {
    for (const id of ["ar", "translit", "es", "nota"]) $(id).textContent = "";
    $("words").hidden = true;
    $("audio-error").hidden = true;
    $("play").hidden = $("slow").hidden = $("copy").hidden = true;
    $("more").hidden = false;
    show("result");
  }
  for (const field of ["ar", "translit", "es"]) {
    if (typeof p[field] === "string") $(field).textContent = p[field];
  }
});

listen("popup:result", (e) => {
  const r = e.payload;
  current = r;
  pending = false;
  $("more").hidden = true;
  $("src").textContent = r.src || $("src").textContent;
  $("ar").textContent = r.ar;
  $("translit").textContent = r.translit;
  $("es").textContent = r.es;
  $("nota").textContent = r.nota || "";
  $("play").hidden = $("slow").hidden = !r.audio_url;
  $("copy").hidden = !r.ar;
  $("audio-error").hidden = true;
  renderWords(r.palabras);
  $("words").open = false;
  show("result");
  $("play").focus();
});

listen("popup:error", (e) => {
  current = null;
  pending = false;
  const msg = e.payload.message;
  $("error-text").textContent = msg;
  $("error-settings").hidden = !/Ajustes/.test(msg);
  show("error");
});

$("play").addEventListener("click", () => play(1));
$("slow").addEventListener("click", () => play(0.75));
$("copy").addEventListener("click", async () => {
  if (!current) return;
  await navigator.clipboard.writeText(`${current.ar}\n${current.translit}`);
  $("copy").textContent = "Copiado";
  setTimeout(() => ($("copy").textContent = "Copiar"), 1200);
});
$("close").addEventListener("click", () => invoke("hide_popup"));
$("error-settings").addEventListener("click", () => {
  invoke("open_settings");
  invoke("hide_popup");
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") invoke("hide_popup");
  if (e.key === " " && current && document.activeElement?.tagName !== "BUTTON") {
    e.preventDefault();
    play(1);
  }
});
