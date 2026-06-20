import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

// Estructura de Pestaña
interface Tab {
  id: string;          // label de la webview en Rust, ej: "tab-0", "tab-1"
  title: string;       // Título de la pestaña
  url: string;         // URL actual de la pestaña
  loading: boolean;    // Si está cargando
  canGoBack: boolean;  // Historial atrás
  canGoForward: boolean;// Historial adelante
}

// Estado del Navegador
let tabs: Tab[] = [];
let activeTabId: string = "";
let nextTabId = 0;
let isDownloadingGlobal = false; // Estado de descarga global

// Elementos de la UI
let backBtn: HTMLButtonElement | null = null;
let forwardBtn: HTMLButtonElement | null = null;
let reloadBtn: HTMLButtonElement | null = null;
let homeBtn: HTMLButtonElement | null = null;
let omnibox: HTMLInputElement | null = null;
let downloadBtn: HTMLButtonElement | null = null;
let downloadStatusContainer: HTMLElement | null = null;
let downloadProgressText: HTMLElement | null = null;
let devtoolsBtn: HTMLButtonElement | null = null;
let progressBar: HTMLElement | null = null;
let tabContainer: HTMLElement | null = null;
let newTabBtn: HTMLButtonElement | null = null;

// Lógica de validación de URLs - sin regex con backtracking catastrófico
function parseUrl(input: string): string {
  const trimmed = input.trim();
  if (!trimmed) return "https://duckduckgo.com/";

  // Si ya tiene protocolo, devolver directo
  if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) {
    return trimmed;
  }

  // Intentar parsear como URL con https:// prefijado
  try {
    const url = new URL(`https://${trimmed}`);
    // Si el hostname tiene al menos un punto y no tiene espacios, es una URL
    if (url.hostname.includes(".") && !trimmed.includes(" ")) {
      return `https://${trimmed}`;
    }
  } catch {}

  // localhost / IP local
  if (trimmed.startsWith("localhost") || trimmed.match(/^127\.0\.0\.1/)) {
    return `http://${trimmed}`;
  }

  // Si no es URL, buscar en DuckDuckGo
  return `https://duckduckgo.com/?q=${encodeURIComponent(trimmed)}`;
}

// Formatear el título de la pestaña con base en la URL
function getTabTitleFromUrl(urlStr: string): string {
  try {
    const url = new URL(urlStr);
    if (url.hostname === "duckduckgo.com") {
      const query = url.searchParams.get("q");
      if (query) return `DDG: ${decodeURIComponent(query)}`;
      return "DuckDuckGo";
    }
    let host = url.hostname;
    if (host.startsWith("www.")) {
      host = host.substring(4);
    }
    return host;
  } catch (e) {
    return urlStr || "Nueva pestaña";
  }
}

// Renderizar la barra de pestañas dinámicamente
function renderTabs() {
  if (!tabContainer) return;
  tabContainer.innerHTML = "";

  tabs.forEach((tab) => {
    const tabEl = document.createElement("div");
    tabEl.className = `tab-item${tab.id === activeTabId ? " active" : ""}`;
    tabEl.setAttribute("data-tab-id", tab.id);

    // Título de la pestaña
    const titleEl = document.createElement("span");
    titleEl.className = "tab-title";
    titleEl.textContent = tab.title || "Nueva pestaña";
    tabEl.appendChild(titleEl);

    // Botón de cerrar pestaña
    const closeEl = document.createElement("button");
    closeEl.className = "tab-close-btn";
    closeEl.textContent = "×";
    closeEl.title = "Cerrar pestaña (Ctrl+W)";
    closeEl.addEventListener("click", (e) => {
      e.stopPropagation();
      closeTab(tab.id);
    });
    tabEl.appendChild(closeEl);

    // Click para seleccionar pestaña
    tabEl.addEventListener("click", () => {
      switchTab(tab.id);
    });

    // Click del medio (auxclick) para cerrar pestaña
    tabEl.addEventListener("auxclick", (e: MouseEvent) => {
      if (e.button === 1) { // 1 es el botón central del mouse
        e.preventDefault();
        closeTab(tab.id);
      }
    });

    // Evitar scroll del click central
    tabEl.addEventListener("mousedown", (e: MouseEvent) => {
      if (e.button === 1) {
        e.preventDefault();
      }
    });

    tabContainer?.appendChild(tabEl);
  });
}

// Crear una nueva pestaña
function createTab(url: string = "https://duckduckgo.com/") {
  const id = `tab-${nextTabId++}`;
  const newTab: Tab = {
    id,
    title: getTabTitleFromUrl(url),
    url,
    loading: false,
    canGoBack: false,
    canGoForward: false
  };

  tabs.push(newTab);
  
  // Invocar en Rust para crear la webview hija asociada
  invoke("crear_tab", { label: id, url }).catch(err => {
    console.error("Error crear_tab en Rust:", err);
  });

  switchTab(id);
}

// Seleccionar/Cambiar a una pestaña activa
function switchTab(tabId: string) {
  if (activeTabId === tabId) return;

  const activeTab = tabs.find(t => t.id === tabId);
  if (!activeTab) return;

  activeTabId = tabId;

  // Filtrar etiquetas inactivas
  const inactiveLabels = tabs.filter(t => t.id !== tabId).map(t => t.id);

  // Invocar en Rust para alternar visibilidad
  invoke("mostrar_tab", { activeLabel: tabId, inactiveLabels }).catch(err => {
    console.error("Error mostrar_tab en Rust:", err);
  });

  // Actualizar UI con el estado de la nueva pestaña activa
  if (omnibox) {
    omnibox.value = activeTab.url;
  }
  
  updateNavigationButtons(activeTab);
  renderTabs();
}

// Cerrar una pestaña
function closeTab(tabId: string) {
  const index = tabs.findIndex(t => t.id === tabId);
  if (index === -1) return;

  // Si es la última pestaña, creamos una nueva vacía antes para que siempre haya al menos una
  if (tabs.length === 1) {
    createTab();
  }

  // Notificar a Rust para destruir la webview de la pestaña
  invoke("cerrar_tab", { label: tabId }).catch(err => {
    console.error("Error cerrar_tab en Rust:", err);
  });

  const wasActive = activeTabId === tabId;
  tabs = tabs.filter(t => t.id !== tabId);

  if (wasActive) {
    // Seleccionar una pestaña adyacente
    const nextActiveIndex = Math.min(index, tabs.length - 1);
    const nextActiveTab = tabs[nextActiveIndex];
    if (nextActiveTab) {
      activeTabId = "";
      switchTab(nextActiveTab.id);
    }
  } else {
    renderTabs();
  }
}

// Actualizar el estado disabled de los botones de navegación de la pestaña
function updateNavigationButtons(tab: Tab) {
  if (backBtn) backBtn.disabled = !tab.canGoBack;
  if (forwardBtn) forwardBtn.disabled = !tab.canGoForward;
  if (reloadBtn) {
    if (tab.loading) {
      reloadBtn.classList.add("spinning");
    } else {
      reloadBtn.classList.remove("spinning");
    }
  }

  // Actualizar botón de descarga para la pestaña activa
  if (downloadBtn) {
    if (isDownloadingGlobal) {
      downloadBtn.disabled = true;
    } else {
      const isWebPage = tab.url.startsWith("http://") || tab.url.startsWith("https://");
      downloadBtn.disabled = !isWebPage;
    }
  }
}

// Inicializar controladores de eventos al cargar el DOM
window.addEventListener("DOMContentLoaded", () => {
  backBtn = document.getElementById("back-btn") as HTMLButtonElement;
  forwardBtn = document.getElementById("forward-btn") as HTMLButtonElement;
  reloadBtn = document.getElementById("reload-btn") as HTMLButtonElement;
  homeBtn = document.getElementById("home-btn") as HTMLButtonElement;
  omnibox = document.getElementById("omnibox") as HTMLInputElement;
  downloadBtn = document.getElementById("download-btn") as HTMLButtonElement;
  downloadStatusContainer = document.getElementById("download-status-container");
  downloadProgressText = document.getElementById("download-progress-text");
  devtoolsBtn = document.getElementById("devtools-btn") as HTMLButtonElement;
  progressBar = document.getElementById("progress-bar");
  tabContainer = document.getElementById("tab-container");
  newTabBtn = document.getElementById("new-tab-btn") as HTMLButtonElement;

  // Botón Nueva Pestaña
  newTabBtn?.addEventListener("click", () => {
    createTab();
  });

  // Navegar al pulsar Enter en el Omnibox
  omnibox?.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && omnibox && activeTabId) {
      const url = parseUrl(omnibox.value);
      
      // Actualizar localmente la url y título de la pestaña antes de navegar para mejor feedback visual
      const activeTab = tabs.find(t => t.id === activeTabId);
      if (activeTab) {
        activeTab.url = url;
        activeTab.title = getTabTitleFromUrl(url);
        renderTabs();
      }

      invoke("navigate_to", { label: activeTabId, url }).catch(err => {
        console.error("Error navigate_to:", err);
      });
      omnibox.blur();
    }
  });

  // Botones de Navegación sobre pestaña activa
  backBtn?.addEventListener("click", () => {
    if (activeTabId) {
      invoke("go_back", { label: activeTabId }).catch(err => console.error("Error go_back:", err));
    }
  });
  
  forwardBtn?.addEventListener("click", () => {
    if (activeTabId) {
      invoke("go_forward", { label: activeTabId }).catch(err => console.error("Error go_forward:", err));
    }
  });
  
  reloadBtn?.addEventListener("click", () => {
    if (activeTabId) {
      invoke("reload", { label: activeTabId }).catch(err => console.error("Error reload:", err));
    }
  });
  
  homeBtn?.addEventListener("click", () => {
    if (activeTabId) {
      invoke("go_home", { label: activeTabId }).catch(err => console.error("Error go_home:", err));
    }
  });

  // Botón de Descargas — abre la ventana de opciones de descarga
  downloadBtn?.addEventListener("click", () => {
    if (!activeTabId) return;
    const activeTab = tabs.find(t => t.id === activeTabId);
    if (!activeTab) return;

    const title = activeTab.title || activeTab.url;
    invoke("abrir_opciones_descarga", { label: activeTabId, title }).catch(err => {
      console.error("Error abrir_opciones_descarga:", err);
    });
  });


  // Botón de ventana de descargas dedicada
  document.getElementById("downloads-win-btn")?.addEventListener("click", () => {
    invoke("abrir_ventana_descargas").catch(err => console.error("Error abrir_ventana_descargas:", err));
  });

  // Botón de DevTools (Consola)
  devtoolsBtn?.addEventListener("click", () => {
    invoke("open_devtools").catch(err => console.error("Error open_devtools:", err));
  });

  // Controles de ventana
  document.getElementById("win-min-btn")?.addEventListener("click", () => {
    invoke("window_minimize").catch(err => console.error("Error window_minimize:", err));
  });
  
  document.getElementById("win-max-btn")?.addEventListener("click", () => {
    invoke("window_maximize").catch(err => console.error("Error window_maximize:", err));
  });
  
  document.getElementById("win-close-btn")?.addEventListener("click", () => {
    invoke("window_close").catch(err => console.error("Error window_close:", err));
  });

  // Escuchar atajos de teclado globales en el frame del toolbar
  window.addEventListener("keydown", (e) => {
    // Ctrl + T -> Nueva pestaña
    if (e.ctrlKey && e.key.toLowerCase() === "t") {
      e.preventDefault();
      createTab();
    }
    // Ctrl + W -> Cerrar pestaña activa
    if (e.ctrlKey && e.key.toLowerCase() === "w") {
      e.preventDefault();
      if (activeTabId) {
        closeTab(activeTabId);
      }
    }
    // Ctrl + L -> Enfocar Omnibox
    if (e.ctrlKey && e.key.toLowerCase() === "l") {
      e.preventDefault();
      omnibox?.focus();
      omnibox?.select();
    }
  });

  // Crear la primera pestaña por defecto al iniciar
  createTab();
});

// Escuchar cambios de estado del viewport del navegador (URLs, historia, etc.)
interface WebviewStatusPayload {
  label: string;
  url: string;
  canGoBack: boolean;
  canGoForward: boolean;
}

listen<WebviewStatusPayload>("webview-status", (event) => {
  const { label, url, canGoBack, canGoForward } = event.payload;
  
  // Buscar pestaña para actualizar sus datos
  const tab = tabs.find(t => t.id === label);
  if (tab) {
    tab.url = url;
    tab.title = getTabTitleFromUrl(url);
    tab.canGoBack = canGoBack;
    tab.canGoForward = canGoForward;
    
    // Si la pestaña actualizada es la activa, refrescar elementos de la barra
    if (label === activeTabId) {
      if (omnibox && document.activeElement !== omnibox) {
        omnibox.value = url;
      }
      updateNavigationButtons(tab);
    }
    
    renderTabs();
  }
});

// Escuchar peticiones de abrir nueva pestaña (Ctrl+Click, click central o target="_blank") desde las webviews
listen<{ url: string }>("new-tab-request", (event) => {
  createTab(event.payload.url);
});

// Escuchar el título real de la página cargada (emitido desde Rust via eval de document.title)
listen<{ label: string; title: string }>("webview-title", (event) => {
  const { label, title } = event.payload;
  const tab = tabs.find(t => t.id === label);
  if (tab && title && title.trim()) {
    tab.title = title.trim().substring(0, 60); // Limitar a 60 chars
    renderTabs();
  }
});


// Escuchar eventos de progreso de descarga de video
interface DownloadProgressPayload {
  progress: number;
  speed: string;
  eta: string;
  status: string;
  message: string;
}

let resetTimeout: number | undefined;

listen<DownloadProgressPayload>("download-progress", (event) => {
  const { progress, speed, eta, status, message } = event.payload;
  
  const container = downloadStatusContainer;
  const text = downloadProgressText;
  const bar = progressBar;
  
  if (!container || !text || !bar) return;

  if (status === "downloading") {
    if (resetTimeout) clearTimeout(resetTimeout);
    
    isDownloadingGlobal = true;
    container.classList.add("active-download");
    if (downloadBtn) downloadBtn.disabled = true;
    
    if (message) {
      text.textContent = message; // Mostrar mensajes del extractor, ej. "Instalando yt-dlp..."
    } else {
      text.textContent = `${progress}% (${speed}, ETA: ${eta})`;
    }
    
    bar.classList.add("active");
    bar.style.width = `${progress}%`;
    bar.style.background = "var(--accent-gradient)";
  } else if (status === "finished") {
    text.textContent = "Completado";
    bar.style.width = "100%";
    isDownloadingGlobal = false;
    
    // Ocultar progreso con retraso suave y reactivar el botón de descarga
    resetTimeout = window.setTimeout(() => {
      container.classList.remove("active-download");
      text.textContent = "";
      bar.classList.remove("active");
      bar.style.width = "0%";
      
      const activeTab = tabs.find(t => t.id === activeTabId);
      if (downloadBtn && activeTab) {
        const isWebPage = activeTab.url.startsWith("http://") || activeTab.url.startsWith("https://");
        downloadBtn.disabled = !isWebPage;
      }
    }, 4000);
  } else if (status === "error") {
    text.textContent = "Error";
    bar.style.background = "#ef4444";
    isDownloadingGlobal = false;
    console.error("Error en descarga:", message);
    
    // Mostrar mensaje de error temporalmente en el status text
    if (message) {
      text.textContent = `Error: ${message.substring(0, 40)}${message.length > 40 ? '...' : ''}`;
    }
    
    resetTimeout = window.setTimeout(() => {
      container.classList.remove("active-download");
      text.textContent = "";
      bar.classList.remove("active");
      bar.style.width = "0%";
      
      const activeTab = tabs.find(t => t.id === activeTabId);
      if (downloadBtn && activeTab) {
        const isWebPage = activeTab.url.startsWith("http://") || activeTab.url.startsWith("https://");
        downloadBtn.disabled = !isWebPage;
      }
    }, 5000);
  }
});

// Escuchar estado de carga del viewport
interface WebviewLoadingPayload {
  label: string;
  loading: boolean;
}

listen<WebviewLoadingPayload>("webview-loading", (event) => {
  const { label, loading } = event.payload;
  
  const tab = tabs.find(t => t.id === label);
  if (tab) {
    tab.loading = loading;
    if (label === activeTabId) {
      updateNavigationButtons(tab);
    }
  }
});
