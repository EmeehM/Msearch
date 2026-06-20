import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface DownloadItem {
  id: string;
  name: string;
  url: string;
  progress: number;
  speed: string;
  eta: string;
  status: string; // "downloading", "finished", "error"
  message: string;
  is_video: boolean;
  path: string;
}

let downloads: DownloadItem[] = [];

// Elementos del DOM
const downloadListContainer = document.getElementById("download-list");
const emptyMsg = document.getElementById("empty-msg");

// Renderizar la lista de descargas
function renderDownloads() {
  if (!downloadListContainer || !emptyMsg) return;

  if (downloads.length === 0) {
    emptyMsg.style.display = "block";
    downloadListContainer.innerHTML = "";
    return;
  }

  emptyMsg.style.display = "none";
  downloadListContainer.innerHTML = "";

  // Renderizar al revés para que las más nuevas aparezcan arriba
  [...downloads].reverse().forEach((item) => {
    const itemEl = document.createElement("div");
    itemEl.className = "download-item";
    itemEl.id = `item-${item.id}`;

    // Encabezado (Nombre y Estado)
    const headerEl = document.createElement("div");
    headerEl.className = "item-header";

    const nameEl = document.createElement("span");
    nameEl.className = "item-name";
    nameEl.textContent = `${item.is_video ? "[VÍDEO] " : ""}${item.name}`;
    headerEl.appendChild(nameEl);

    const statusTextEl = document.createElement("span");
    statusTextEl.className = `item-status-text ${item.status}`;
    if (item.status === "downloading") {
      statusTextEl.textContent = "DESCARGANDO";
    } else if (item.status === "finished") {
      statusTextEl.textContent = "COMPLETADO";
    } else if (item.status === "error") {
      statusTextEl.textContent = "ERROR";
    }
    headerEl.appendChild(statusTextEl);
    itemEl.appendChild(headerEl);

    // Barra de Progreso
    const progressContainer = document.createElement("div");
    progressContainer.className = "progress-container";

    const barBg = document.createElement("div");
    barBg.className = "progress-bar-bg";

    const barFill = document.createElement("div");
    barFill.className = "progress-bar-fill";
    barFill.style.width = `${item.progress}%`;
    if (item.status === "error") {
      barFill.style.background = "#ff3333";
      barFill.style.boxShadow = "0 0 8px #ff3333";
    }
    barBg.appendChild(barFill);
    progressContainer.appendChild(barBg);

    const pctEl = document.createElement("span");
    pctEl.className = "progress-pct";
    pctEl.textContent = `${item.progress}%`;
    progressContainer.appendChild(pctEl);
    itemEl.appendChild(progressContainer);

    // Meta (Velocidad, ETA, Botón de Carpeta)
    const metaEl = document.createElement("div");
    metaEl.className = "item-meta";

    const infoEl = document.createElement("div");
    if (item.status === "downloading") {
      infoEl.textContent = `${item.speed} - ETA: ${item.eta}`;
    } else if (item.status === "finished") {
      infoEl.textContent = "Guardado con éxito.";
    } else if (item.status === "error") {
      infoEl.textContent = item.message || "Fallo inesperado.";
      infoEl.style.color = "#ff5555";
    }
    metaEl.appendChild(infoEl);

    // Acciones
    if (item.status === "finished" && item.path) {
      const actionsEl = document.createElement("div");
      actionsEl.className = "item-actions";

      const openBtn = document.createElement("button");
      openBtn.textContent = "Abrir Carpeta";
      openBtn.title = "Localizar archivo en el explorador de archivos";
      openBtn.addEventListener("click", () => {
        invoke("abrir_carpeta_descarga", { path: item.path }).catch((err) => {
          console.error("Error al abrir carpeta:", err);
        });
      });
      actionsEl.appendChild(openBtn);
      metaEl.appendChild(actionsEl);
    }
    itemEl.appendChild(metaEl);

    downloadListContainer.appendChild(itemEl);
  });
}

// Cargar la lista inicial de descargas desde Rust
async function loadInitialState() {
  try {
    downloads = await invoke<DownloadItem[]>("obtener_descargas");
    renderDownloads();
  } catch (err) {
    console.error("Error al obtener descargas iniciales:", err);
  }
}

// Inicialización
window.addEventListener("DOMContentLoaded", () => {
  loadInitialState();

  // Escuchar eventos globales de descargas desde el backend
  interface DownloadEventPayload {
    type: "started" | "progress" | "finished" | "error";
    item: DownloadItem;
  }

  listen<DownloadEventPayload>("download-event", (event) => {
    const { type, item } = event.payload;
    console.log(`Evento de descarga recibido (${type}):`, item);

    const index = downloads.findIndex((d) => d.id === item.id);
    if (index === -1) {
      // Nueva descarga
      downloads.push(item);
    } else {
      // Actualizar descarga existente
      if (type === "progress") {
        downloads[index].progress = item.progress;
        downloads[index].speed = item.speed;
        downloads[index].eta = item.eta;
        downloads[index].status = item.status;
      } else {
        downloads[index] = { ...downloads[index], ...item };
      }
    }

    renderDownloads();
  });
});
