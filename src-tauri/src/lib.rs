use tauri::{AppHandle, Manager, WebviewUrl, WebviewBuilder, Window, LogicalPosition, LogicalSize, Size, Position, Emitter};
use std::path::PathBuf;
use serde::Serialize;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader, AsyncWriteExt};
use futures_util::StreamExt;

#[derive(Clone, Serialize)]
struct DownloadProgress {
    progress: u32,
    speed: String,
    eta: String,
    status: String,
    message: String,
}

use std::sync::Mutex;
use tauri::webview::DownloadEvent;

#[derive(Clone, Serialize, Debug)]
struct DownloadItem {
    id: String,
    name: String,
    url: String,
    progress: u32,
    speed: String,
    eta: String,
    status: String, // "downloading", "finished", "error"
    message: String,
    is_video: bool,
    path: String,
}

struct PendingDownload {
    label: String,
    title: String,
}

struct AppState {
    downloads: Mutex<Vec<DownloadItem>>,
    http_client: reqwest::Client,
    pending_download: Mutex<Option<PendingDownload>>,
}


fn ts_now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn limpiar_nombre_archivo(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' })
        .collect::<String>()
        .trim()
        .to_string()
}


// Obtiene la ruta del binario local de yt-dlp
fn obtener_yt_dlp_path(app: &AppHandle) -> PathBuf {
    let app_dir = app.path().app_data_dir().unwrap_or_else(|_| {
        dirs::data_dir().unwrap().join("Msearch")
    });
    
    // Crear el directorio si no existe
    let _ = std::fs::create_dir_all(&app_dir);
    
    app_dir.join("yt-dlp.exe")
}

// Asegura que yt-dlp.exe exista en local, si no lo descarga
async fn asegurar_yt_dlp(app: AppHandle) -> Result<PathBuf, String> {
    let yt_dlp_path = obtener_yt_dlp_path(&app);
    
    if yt_dlp_path.exists() {
        return Ok(yt_dlp_path);
    }
    
    println!("yt-dlp.exe no encontrado en {:?}. Descargando...", yt_dlp_path);
    
    // Notificar a la UI del inicio de la descarga del extractor
    if let Some(window) = app.get_window("main") {
        let _ = window.emit("download-progress", DownloadProgress {
            progress: 0,
            speed: "N/A".to_string(),
            eta: "N/A".to_string(),
            status: "downloading".to_string(),
            message: "Instalando extractor de video (yt-dlp.exe)...".to_string(),
        });
    }

    let client = reqwest::Client::new();
    let res = client.get("https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe")
        .send()
        .await
        .map_err(|e| format!("Error de red al descargar el extractor: {}", e))?;
        
    let bytes = res.bytes().await
        .map_err(|e| format!("Error al leer los bytes del extractor: {}", e))?;
        
    tokio::fs::write(&yt_dlp_path, bytes)
        .await
        .map_err(|e| format!("Error al guardar el extractor en disco: {}", e))?;
        
    println!("yt-dlp.exe guardado con éxito.");
    Ok(yt_dlp_path)
}

// Detecta si ffmpeg está disponible en el PATH del sistema o en el directorio de la app
fn tiene_ffmpeg(app: &AppHandle) -> bool {
    // Primero buscar en el directorio de la app (junto a yt-dlp.exe)
    let app_dir = app.path().app_data_dir().unwrap_or_else(|_| {
        dirs::data_dir().unwrap().join("Msearch")
    });
    let ffmpeg_local = app_dir.join("ffmpeg.exe");
    if ffmpeg_local.exists() {
        return true;
    }
    // Luego verificar en el PATH del sistema
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}


// Procesa la salida de yt-dlp para extraer porcentaje, velocidad y ETA de forma robusta
fn parse_yt_dlp_progress(line: &str) -> Option<(u32, String, String)> {
    if !line.contains("[download]") || !line.contains("%") {
        return None;
    }
    
    let parts: Vec<&str> = line.split_whitespace().collect();
    
    // Encontrar porcentaje
    let pct_part = parts.iter().find(|p| p.contains('%'))?;
    let pct_str = pct_part.replace("%", "");
    let pct = pct_str.parse::<f32>().unwrap_or(0.0) as u32;
    
    // Encontrar velocidad
    let speed = parts.iter()
        .find(|p| p.contains("/s"))
        .map(|s| s.to_string())
        .unwrap_or_else(|| "N/A".to_string());
        
    // Encontrar ETA
    let eta_idx = parts.iter().position(|&p| p == "ETA");
    let eta = if let Some(idx) = eta_idx {
        parts.get(idx + 1).map(|&e| e.to_string()).unwrap_or_else(|| "N/A".to_string())
    } else {
        "N/A".to_string()
    };
    
    Some((pct, speed, eta))
}

// Comando para inicializar y acoplar una pestaña webview
#[tauri::command]
async fn crear_tab(app: AppHandle, window: Window, label: String, url: String) -> Result<(), String> {
    let window_clone = window.clone();
    println!("Msearch Rust: Comando crear_tab invocado con label: {} e url: {}", label, url);
    app.run_on_main_thread(move || {
        match crear_tab_on_main(window_clone, label, url) {
            Ok(_) => println!("Msearch Rust: Webview de pestaña creada con éxito"),
            Err(e) => eprintln!("Msearch Rust ERROR: Error al crear pestaña webview: {}", e),
        }
    }).map_err(|e| e.to_string())
}

// Función auxiliar ejecutada en el hilo principal para crear el webview
fn crear_tab_on_main(window: Window, label: String, url_str: String) -> Result<(), String> {
    let scale_factor = window.scale_factor().map_err(|e| e.to_string())?;
    let size = window.inner_size().map_err(|e| e.to_string())?;
    let logical_size = size.to_logical::<f64>(scale_factor);
    
    let width = logical_size.width;
    let height = logical_size.height - 80.0; // Restar altura de la barra superior (80px)
    
    let url = url_str.parse().map_err(|e| format!("URL inválida: {}", e))?;
    
    // Script de inicialización anti-rastreo, bloqueador de anuncios y redirección de pestañas nuevas
    let tracking_blocker_script = r#"
        (function() {
            const blocklist = [
                'google-analytics.com',
                'doubleclick.net',
                'adservice.google.com',
                'analytics.twitter.com',
                'facebook.net',
                'connect.facebook.net',
                'scorecardresearch.com',
                'adnxs.com',
                'telemetry',
                'googlesyndication.com',
                'googleadservices.com',
                'adsystem.com',
                'popads.net',
                'taboola.com',
                'outbrain.com'
            ];
            
            function shouldBlock(url) {
                try {
                    const host = new URL(url).hostname;
                    return blocklist.some(domain => host.includes(domain));
                } catch(e) {
                    return false;
                }
            }
            
            // Interceptar fetch
            const originalFetch = window.fetch;
            window.fetch = function(input, init) {
                let url = typeof input === 'string' ? input : (input && input.url);
                if (url && shouldBlock(url)) {
                    console.warn('Msearch: Ad/Tracker fetch blocked:', url);
                    return Promise.reject(new TypeError('Blocked by Msearch'));
                }
                return originalFetch.apply(this, arguments);
            };
            
            // Interceptar XMLHttpRequest
            const originalOpen = XMLHttpRequest.prototype.open;
            XMLHttpRequest.prototype.open = function(method, url) {
                if (url && shouldBlock(url)) {
                    console.warn('Msearch: Ad/Tracker XHR blocked:', url);
                    url = 'javascript:void(0)';
                }
                return originalOpen.apply(this, arguments);
            };

            // Bloqueador visual de elementos de anuncios por CSS
            function hideAds() {
                const selectors = [
                    '.adsbygoogle', '[id*="google_ads"]', '[class*="google_ads"]',
                    '.ad-container', '.ad-wrapper', '.ad-banner', '.ads-container',
                    '.advertisement', '.ad-box', '.ad-slot', '[class*="-ad-"]', '[id*="-ad-"]',
                    'ins.adsbygoogle', '.ytd-action-companion-ad-renderer', 'ytd-promoted-sparkles-web-renderer'
                ];
                selectors.forEach(selector => {
                    document.querySelectorAll(selector).forEach(el => {
                        el.style.display = 'none';
                        el.style.visibility = 'hidden';
                        el.style.height = '0px';
                        el.style.opacity = '0';
                        el.style.pointerEvents = 'none';
                    });
                });
            }
            
            document.addEventListener('DOMContentLoaded', hideAds);
            window.addEventListener('load', hideAds);
            // Debounce: evitar ejecutar hideAds en cada mutacion individual
            let _hideAdsTimer = null;
            function hideAdsDebounced() {
                if (_hideAdsTimer) clearTimeout(_hideAdsTimer);
                _hideAdsTimer = setTimeout(hideAds, 300);
            }
            const observer = new MutationObserver(hideAdsDebounced);
            observer.observe(document.documentElement, {
                childList: true,
                subtree: true
            });
        })();
    "#;

    let window_clone = window.clone();
    let window_clone2 = window.clone();
    let window_clone3 = window.clone();
    let label_clone1 = label.clone();
    let label_clone2 = label.clone();
    let app_handle_clone = window.app_handle().clone();

    // Crear la WebView hija
    let webview_builder = WebviewBuilder::new(&label, WebviewUrl::External(url))
        .initialization_script(tracking_blocker_script)
        .on_download(move |_webview, event| {
            let app_handle = app_handle_clone.clone();
            match event {
                DownloadEvent::Requested { url, destination } => {
                    let url_str = url.to_string();
                    let sugerido_nombre = destination
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("descarga")
                        .to_string();
                    
                    println!("Msearch Rust: Descarga solicitada para: {} con nombre sugerido: {}", url_str, sugerido_nombre);
                    
                    // Abrir el diálogo en un hilo separado para no bloquear el hilo principal
                    let (tx, rx) = std::sync::mpsc::channel();
                    let sugerido = sugerido_nombre.clone();
                    std::thread::spawn(move || {
                        let res = rfd::FileDialog::new()
                            .set_file_name(&sugerido)
                            .save_file();
                        let _ = tx.send(res);
                    });
                    
                    if let Ok(Some(chosen_path)) = rx.recv() {
                        let chosen_path_str = chosen_path.to_string_lossy().to_string();
                        
                        // Registrar la descarga en el estado
                        let id = format!("dl-{}", ts_now_millis());
                        let name = chosen_path.file_name().and_then(|n| n.to_str()).unwrap_or(&sugerido_nombre).to_string();
                        {
                            let state = app_handle.state::<AppState>();
                            let mut downloads = state.downloads.lock().unwrap();
                            downloads.push(DownloadItem {
                                id: id.clone(),
                                name: name.clone(),
                                url: url_str.clone(),
                                progress: 0,
                                speed: "N/A".to_string(),
                                eta: "N/A".to_string(),
                                status: "downloading".to_string(),
                                message: "Iniciando descarga...".to_string(),
                                is_video: false,
                                path: chosen_path_str.clone(),
                            });
                        }
                        
                        // Emitir inicio
                        let _ = app_handle.emit("download-event", serde_json::json!({
                            "type": "started",
                            "item": {
                                "id": &id,
                                "name": &name,
                                "url": &url_str,
                                "progress": 0,
                                "speed": "N/A",
                                "eta": "N/A",
                                "status": "downloading",
                                "message": "Iniciando descarga...",
                                "is_video": false,
                                "path": &chosen_path_str,
                            }
                        }));
                        
                        // Mostrar la ventana de descargas
                        if let Some(downloads_win) = app_handle.get_window("downloads") {
                            let _ = downloads_win.show();
                            let _ = downloads_win.set_focus();
                        }
                        
                        // Descargar el archivo nosotros mismos con progreso real usando reqwest streaming
                        let app_dl = app_handle.clone();
                        let url_dl = url_str.clone();
                        let id_dl = id.clone();
                        let path_dl = chosen_path.clone();
                        tauri::async_runtime::spawn(async move {
                            let emit_error = |app: &AppHandle, id: &str, msg: &str| {
                                {
                                    let state = app.state::<AppState>();
                                    let mut downloads = state.downloads.lock().unwrap();
                                    if let Some(item) = downloads.iter_mut().find(|d| d.id == id) {
                                        item.status = "error".to_string();
                                        item.message = msg.to_string();
                                    }
                                }
                                let _ = app.emit("download-event", serde_json::json!({
                                    "type": "error",
                                    "item": { "id": id, "status": "error", "progress": 0, "message": msg, "is_video": false }
                                }));
                            };

                            let client = app_dl.state::<AppState>().http_client.clone();

                            let response = match client.get(&url_dl).send().await {
                                Ok(r) => r,
                                Err(e) => {
                                    emit_error(&app_dl, &id_dl, &format!("Error de red: {}", e));
                                    return;
                                }
                            };

                            if !response.status().is_success() {
                                emit_error(&app_dl, &id_dl, &format!("Error HTTP: {}", response.status()));
                                return;
                            }

                            let total_size = response.content_length();
                            let mut downloaded: u64 = 0;
                            let start_time = std::time::Instant::now();
                            let mut last_progress_emit = 0u32;

                            let file = match tokio::fs::File::create(&path_dl).await {
                                Ok(f) => f,
                                Err(e) => {
                                    emit_error(&app_dl, &id_dl, &format!("Error al crear archivo: {}", e));
                                    return;
                                }
                            };
                            let mut writer = tokio::io::BufWriter::new(file);

                            let mut stream = response.bytes_stream();
                            while let Some(chunk_result) = stream.next().await {
                                match chunk_result {
                                    Ok(chunk) => {
                                        if let Err(e) = writer.write_all(&chunk).await {
                                            emit_error(&app_dl, &id_dl, &format!("Error al escribir: {}", e));
                                            return;
                                        }
                                        downloaded += chunk.len() as u64;

                                        let progress = if let Some(total) = total_size {
                                            ((downloaded as f64 / total as f64) * 100.0).min(99.0) as u32
                                        } else {
                                            0
                                        };

                                        // Calcular velocidad
                                        let elapsed = start_time.elapsed().as_secs_f64().max(0.001);
                                        let speed_bps = downloaded as f64 / elapsed;
                                        let speed_str = if speed_bps >= 1_048_576.0 {
                                            format!("{:.1} MB/s", speed_bps / 1_048_576.0)
                                        } else {
                                            format!("{:.0} KB/s", speed_bps / 1024.0)
                                        };

                                        // ETA
                                        let eta_str = if let Some(total) = total_size {
                                            if speed_bps > 0.0 {
                                                let remaining = (total - downloaded) as f64 / speed_bps;
                                                if remaining < 60.0 {
                                                    format!("{:.0}s", remaining)
                                                } else {
                                                    format!("{:.0}m{:.0}s", remaining / 60.0, remaining % 60.0)
                                                }
                                            } else { "...".to_string() }
                                        } else { "...".to_string() };

                                        // Emitir progreso solo si cambió al menos 1%
                                        if progress != last_progress_emit || progress == 0 {
                                            last_progress_emit = progress;
                                            {
                                                let state = app_dl.state::<AppState>();
                                                let mut dls = state.downloads.lock().unwrap();
                                                if let Some(item) = dls.iter_mut().find(|d| d.id == id_dl) {
                                                    item.progress = progress;
                                                    item.speed = speed_str.clone();
                                                    item.eta = eta_str.clone();
                                                }
                                            }
                                            let _ = app_dl.emit("download-event", serde_json::json!({
                                                "type": "progress",
                                                "item": {
                                                    "id": &id_dl,
                                                    "progress": progress,
                                                    "speed": &speed_str,
                                                    "eta": &eta_str,
                                                    "status": "downloading",
                                                    "is_video": false,
                                                }
                                            }));
                                        }
                                    }
                                    Err(e) => {
                                        emit_error(&app_dl, &id_dl, &format!("Error durante descarga: {}", e));
                                        return;
                                    }
                                }
                            }

                            // Finalizar
                            if let Err(e) = writer.flush().await {
                                emit_error(&app_dl, &id_dl, &format!("Error al guardar: {}", e));
                                return;
                            }

                            let path_str = path_dl.to_string_lossy().to_string();
                            {
                                let state = app_dl.state::<AppState>();
                                let mut dls = state.downloads.lock().unwrap();
                                if let Some(item) = dls.iter_mut().find(|d| d.id == id_dl) {
                                    item.status = "finished".to_string();
                                    item.progress = 100;
                                    item.message = "Completado".to_string();
                                    item.path = path_str.clone();
                                }
                            }
                            let _ = app_dl.emit("download-event", serde_json::json!({
                                "type": "finished",
                                "item": {
                                    "id": &id_dl,
                                    "status": "finished",
                                    "progress": 100,
                                    "message": "Completado",
                                    "is_video": false,
                                    "path": &path_str,
                                }
                            }));
                            println!("Msearch Rust: Descarga completada -> {}", path_str);
                        });
                        
                        false // Cancelar descarga nativa - nosotros la manejamos
                    } else {
                        println!("Msearch Rust: Descarga cancelada por el usuario");
                        false // Usuario canceló
                    }
                }
                DownloadEvent::Finished { .. } => {
                    // Las descargas nativas se cancelan en Requested y se manejan
                    // por reqwest streaming, por lo que este evento ya no aplica.
                    true
                }
                _ => true,
            }
        })
        .on_new_window(move |url, _features| {
            let url_str = url.to_string();
            println!("Msearch Rust: on_new_window interceptado para: {}", url_str);
            let _ = window_clone2.emit("new-tab-request", serde_json::json!({
                "url": url_str
            }));
            tauri::webview::NewWindowResponse::Deny
        })
        .on_navigation(move |url| {
            let url_str = url.to_string();
            let window_handle = window_clone.clone();
            let label_val = label_clone1.clone();
            
            println!("Msearch Rust: Viewport '{}' navegando a: {}", label_val, url_str);
            
            // Emitir estado de la URL de navegación al toolbar
            let _ = window_handle.emit("webview-status", serde_json::json!({
                "label": label_val,
                "url": url_str,
                "canGoBack": true,
                "canGoForward": true
            }));
            
            // Filtro anti-rastreo y anti-anuncios en capa Rust
            let host = url.host_str().unwrap_or("");
            let blacklisted = [
                "google-analytics.com",
                "doubleclick.net",
                "scorecardresearch.com",
                "googlesyndication.com",
                "googleadservices.com",
                "adservice.google.com",
                "taboola.com"
            ];
            
            if blacklisted.iter().any(|domain| host.contains(domain)) {
                println!("Msearch Rust: Intento de navegación a dominio bloqueado prevenido: {}", url_str);
                false // Cancelar navegación
            } else {
                true // Permitir
            }
        })
        .on_page_load(move |webview, payload| {
            let window_handle = window_clone3.clone();
            let label_val = label_clone2.clone();
            let current_url = webview.url().map(|u| u.to_string()).unwrap_or_default();
            
            match payload.event() {
                tauri::webview::PageLoadEvent::Started => {
                    let _ = window_handle.emit("webview-loading", serde_json::json!({
                        "label": label_val,
                        "loading": true
                    }));
                }
                tauri::webview::PageLoadEvent::Finished => {
                    let _ = window_handle.emit("webview-loading", serde_json::json!({
                        "label": label_val,
                        "loading": false
                    }));
                    
                    let _ = window_handle.emit("webview-status", serde_json::json!({
                        "label": label_val,
                        "url": current_url,
                        "canGoBack": true,
                        "canGoForward": true
                    }));

                    // Leer el título real de la página y emitirlo al toolbar
                    let wh2 = window_handle.clone();
                    let lv2 = label_val.clone();
                    let _ = webview.eval(&format!(
                        r#"(function(){{ var t = document.title || ''; window.__tauri__.core.invoke('reportar_titulo_tab', {{label: '{}', title: t}}); }})()"#,
                        label_val
                    ));
                    drop((wh2, lv2)); // suprimir warnings
                }
            }
        });
        
    // Redimensionar la webview principal de la ventana para que solo ocupe los 80px superiores
    if let Some(main_webview) = window.get_webview("main") {
        let _ = main_webview.set_size(Size::Logical(LogicalSize::new(width, 80.0)));
    }

    let _viewport = window.add_child(
        webview_builder,
        Position::Logical(LogicalPosition::new(0.0, 80.0)),
        Size::Logical(LogicalSize::new(width, height))
    ).map_err(|e| format!("Error en add_child: {}", e))?;
    
    // Configurar listener de redimensionado dinámico global en Rust (solo una vez para tab-0)
    if label == "tab-0" {
        let window_resize_clone = window.clone();
        window.on_window_event(move |event| {
            if let tauri::WindowEvent::Resized(new_size) = event {
                if let Ok(sf) = window_resize_clone.scale_factor() {
                    let ls = new_size.to_logical::<f64>(sf);
                    let w = ls.width;
                    let h = ls.height - 80.0;
                    
                    // Redimensionar la barra de herramientas a 80px de alto
                    if let Some(main_wv) = window_resize_clone.get_webview("main") {
                        let _ = main_wv.set_size(Size::Logical(LogicalSize::new(w, 80.0)));
                    }
                    
                    // Redimensionar todos los viewports de navegación activos/inactivos
                    let app_handle = window_resize_clone.app_handle();
                    for (lbl, wv) in app_handle.webviews() {
                        if lbl != "main" {
                            if h > 0.0 {
                                let _ = wv.set_size(Size::Logical(LogicalSize::new(w, h)));
                            }
                        }
                    }
                }
            }
        });
    }
    
    Ok(())
}

// Comando para cambiar la visibilidad de las pestañas
#[tauri::command]
async fn mostrar_tab(app: AppHandle, active_label: String, inactive_labels: Vec<String>) -> Result<(), String> {
    println!("Msearch Rust: mostrar_tab. Activa: {}, Inactivas: {:?}", active_label, inactive_labels);
    
    // Ocultar pestañas inactivas
    for label in inactive_labels {
        if let Some(wv) = app.get_webview(&label) {
            let _ = wv.hide();
        }
    }
    
    // Mostrar pestaña activa y darle el foco
    if let Some(wv) = app.get_webview(&active_label) {
        let _ = wv.show();
        let _ = wv.set_focus();
    }
    
    Ok(())
}

// Comando para cerrar una pestaña específica
#[tauri::command]
async fn cerrar_tab(app: AppHandle, label: String) -> Result<(), String> {
    println!("Msearch Rust: cerrar_tab llamado para label: {}", label);
    if let Some(wv) = app.get_webview(&label) {
        let _ = wv.close();
    }
    Ok(())
}

// Comando de fallback para el handler
#[tauri::command]
async fn reportar_url_cambio(window: Window, webview: tauri::webview::Webview, url: String) -> Result<(), String> {
    let label = webview.label().to_string();
    let _ = window.emit("webview-status", serde_json::json!({
        "label": label,
        "url": url,
        "canGoBack": true,
        "canGoForward": true
    }));
    Ok(())
}

// Recibir el título real de la página emitido por el webview via eval
#[tauri::command]
async fn reportar_titulo_tab(app: AppHandle, label: String, title: String) -> Result<(), String> {
    if let Some(main_window) = app.get_window("main") {
        let _ = main_window.emit("webview-title", serde_json::json!({
            "label": label,
            "title": title
        }));
    }
    Ok(())
}

// Comando para navegar a una URL
#[tauri::command]
async fn navigate_to(app: AppHandle, label: String, url: String) -> Result<(), String> {
    if let Some(viewport) = app.get_webview(&label) {
        let parsed_url = url.parse::<tauri::Url>().map_err(|e| format!("URL inválida: {}", e))?;
        viewport.navigate(parsed_url).map_err(|e| e.to_string())?;
    } else {
        return Err(format!("No se encontró el viewport '{}'", label));
    }
    Ok(())
}

// Comando para ir atrás en el historial
#[tauri::command]
async fn go_back(app: AppHandle, label: String) -> Result<(), String> {
    if let Some(viewport) = app.get_webview(&label) {
        let _ = viewport.eval("window.history.back()");
    }
    Ok(())
}

// Comando para ir adelante en el historial
#[tauri::command]
async fn go_forward(app: AppHandle, label: String) -> Result<(), String> {
    if let Some(viewport) = app.get_webview(&label) {
        let _ = viewport.eval("window.history.forward()");
    }
    Ok(())
}

// Comando para recargar la página actual
#[tauri::command]
async fn reload(app: AppHandle, label: String) -> Result<(), String> {
    if let Some(viewport) = app.get_webview(&label) {
        let _ = viewport.eval("window.location.reload()");
    }
    Ok(())
}

// Comando para ir a la página de inicio
#[tauri::command]
async fn go_home(app: AppHandle, label: String) -> Result<(), String> {
    if let Some(viewport) = app.get_webview(&label) {
        let home_url = "https://duckduckgo.com/".parse::<tauri::Url>().unwrap();
        let _ = viewport.navigate(home_url);
    }
    Ok(())
}

// Comando para abrir herramientas de desarrollador solo del webview activo
#[tauri::command]
async fn open_devtools(app: AppHandle, label: Option<String>) -> Result<(), String> {
    if let Some(lbl) = label {
        // Abrir devtools para el webview de la pestaña activa
        if let Some(wv) = app.get_webview(&lbl) {
            wv.open_devtools();
        }
    } else {
        // Fallback: solo la barra principal
        if let Some(wv) = app.get_webview("main") {
            wv.open_devtools();
        }
    }
    Ok(())
}

// Cierra una ventana por su label (más confiable que window.close() desde JS en Tauri v2)
#[tauri::command]
async fn cerrar_ventana(app: AppHandle, label: String) -> Result<(), String> {
    if let Some(win) = app.get_window(&label) {
        win.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}


// Inicia el proceso asíncrono de yt-dlp para descargar el video y reporta progreso/errores
// media_type: "video" | "audio"
// quality: "best" | "1080" | "720" | "480" | "360" (video) | "best" | "high" | "medium" | "low" (audio)
// audio_format: "mp3" | "m4a"
#[tauri::command]
async fn descargar_actual_video(
    app: AppHandle,
    media_type: String,
    quality: String,
    audio_format: String,
) -> Result<String, String> {
    // Leer el label y título desde el estado pendiente
    let (label, title) = {
        let state = app.state::<AppState>();
        let pending = state.pending_download.lock().unwrap();
        match pending.as_ref() {
            Some(p) => (p.label.clone(), p.title.clone()),
            None => return Err("No hay descarga pendiente configurada".to_string()),
        }
    };

    let window = app.get_window("main").ok_or("No se encontró la ventana principal")?;
    let viewport = app.get_webview(&label).ok_or(format!("No se encontró la pestaña '{}'", label))?;
    let url = viewport.url().map_err(|e| e.to_string())?.to_string();

    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("No hay una página web cargada válida para descargar".to_string());
    }

    let yt_dlp_path = asegurar_yt_dlp(app.clone()).await?;
    let hay_ffmpeg = tiene_ffmpeg(&app);

    // Determinar extensión del archivo según tipo y ffmpeg
    let ext = match media_type.as_str() {
        "audio" => {
            if hay_ffmpeg { audio_format.as_str() } else { "m4a" }
        },
        _ => "mp4",
    };

    // Mostrar diálogo de guardado
    let (tx, rx) = std::sync::mpsc::channel();
    let suggested = format!("{}.{}", limpiar_nombre_archivo(&title), ext);
    let ext_owned = ext.to_string();
    let media_type_clone = media_type.clone();
    std::thread::spawn(move || {
        let filter_name = if media_type_clone == "audio" {
            format!("Audio {}", ext_owned.to_uppercase())
        } else {
            "Video MP4".to_string()
        };
        let res = rfd::FileDialog::new()
            .set_file_name(&suggested)
            .add_filter(&filter_name, &[ext_owned.as_str()])
            .save_file();
        let _ = tx.send(res);
    });

    let chosen_path = rx.recv().unwrap_or(None);
    if chosen_path.is_none() {
        return Err("Descarga cancelada por el usuario".to_string());
    }
    let chosen_path = chosen_path.unwrap();
    let chosen_path_str = chosen_path.to_string_lossy().to_string();
    let name = chosen_path.file_name().and_then(|n| n.to_str()).unwrap_or("descarga").to_string();

    // Construir formato y args de yt-dlp según tipo/calidad/ffmpeg
    let format_str: String;
    let mut extra_args: Vec<String> = vec![];

    match media_type.as_str() {
        "audio" => {
            if hay_ffmpeg {
                let aq = match quality.as_str() {
                    "best" => "0", "high" => "2", "medium" => "5", "low" => "9", _ => "0",
                };
                format_str = "bestaudio/best".to_string();
                extra_args.extend([
                    "-x".to_string(),
                    "--audio-format".to_string(), audio_format.clone(),
                    "--audio-quality".to_string(), aq.to_string(),
                ]);
            } else {
                // Sin ffmpeg: descargar en formato nativo (m4a sin conversión)
                format_str = "bestaudio[ext=m4a]/bestaudio".to_string();
            }
        },
        _ => {
            // VIDEO
            let height: u32 = match quality.as_str() {
                "1080" => 1080, "720" => 720, "480" => 480, "360" => 360, _ => 1080,
            };
            if hay_ffmpeg {
                format_str = format!(
                    "bestvideo[height<={}][ext=mp4]+bestaudio[ext=m4a]/bestvideo[height<={}]+bestaudio/best[height<={}]/best",
                    height, height, height
                );
                extra_args.extend([
                    "--merge-output-format".to_string(), "mp4".to_string(),
                ]);
            } else {
                format_str = format!(
                    "best[height<={}][ext=mp4]/best[height<={}]/best[ext=mp4]/best",
                    height, height
                );
            }
        }
    }

    extra_args.push("--no-mtime".to_string());

    // Construir lista completa de args
    let mut ytdlp_args = vec![
        "-f".to_string(), format_str,
        "-o".to_string(), chosen_path_str.clone(),
        "--newline".to_string(),
        "--no-playlist".to_string(),
    ];
    ytdlp_args.append(&mut extra_args);
    ytdlp_args.push(url.clone());

    println!("Msearch yt-dlp args: {:?}", ytdlp_args);

    let mut child = tokio::process::Command::new(&yt_dlp_path)
        .args(&ytdlp_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Error al arrancar yt-dlp: {}", e))?;
        
    let stdout = child.stdout.take().ok_or("No se pudo leer la salida de descarga")?;
    let stderr = child.stderr.take().ok_or("No se pudo leer el canal de errores de descarga")?;
    let window_clone = window.clone();
    let app_clone = app.clone();
    let id = format!("video-dl-{}", ts_now_millis());
    let path_clone = chosen_path_str.clone();
    let name_clone = name.clone();
    
    // Registrar la descarga
    {
        let state = app.state::<AppState>();
        let mut downloads = state.downloads.lock().unwrap();
        downloads.push(DownloadItem {
            id: id.clone(),
            name: name.clone(),
            url: url.clone(),
            progress: 0,
            speed: "N/A".to_string(),
            eta: "N/A".to_string(),
            status: "downloading".to_string(),
            message: "Iniciando descarga...".to_string(),
            is_video: true,
            path: chosen_path_str.clone(),
        });
    }
    
    // Emitir el inicio de descarga al canal global de descargas
    let _ = app.emit("download-event", serde_json::json!({
        "type": "started",
        "item": {
            "id": id,
            "name": name,
            "url": url,
            "progress": 0,
            "speed": "N/A",
            "eta": "N/A",
            "status": "downloading",
            "message": "Iniciando...",
            "is_video": true,
            "path": chosen_path_str.clone(),
        }
    }));
    
    // Mostrar la ventana de descargas (pre-creada como hidden en tauri.conf.json)
    if let Some(downloads_win) = app.get_window("downloads") {
        let _ = downloads_win.show();
        let _ = downloads_win.set_focus();
    }
    
    let id_clone = id.clone();
    let name_clone2 = name_clone.clone();
    let path_clone2 = path_clone.clone();
    
    tauri::async_runtime::spawn(async move {
        let mut reader = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            if line.contains("[download]") && line.contains("%") {
                if let Some((progress, speed, eta)) = parse_yt_dlp_progress(&line) {
                    // Actualizar el estado global
                    {
                        let state = app_clone.state::<AppState>();
                        let mut downloads = state.downloads.lock().unwrap();
                        if let Some(item) = downloads.iter_mut().find(|d| d.id == id_clone) {
                            item.progress = progress;
                            item.speed = speed.clone();
                            item.eta = eta.clone();
                        }
                    }
                    
                    // Emitir progreso a la barra principal (compatibilidad con main.ts)
                    let _ = window_clone.emit("download-progress", DownloadProgress {
                        progress,
                        speed: speed.clone(),
                        eta: eta.clone(),
                        status: "downloading".to_string(),
                        message: "".to_string(),
                    });
                    
                    // Emitir progreso al canal global
                    let _ = app_clone.emit("download-event", serde_json::json!({
                        "type": "progress",
                        "item": {
                            "id": id_clone.clone(),
                            "name": name_clone2.clone(),
                            "progress": progress,
                            "speed": speed,
                            "eta": eta,
                            "status": "downloading",
                            "message": "".to_string(),
                            "is_video": true,
                            "path": path_clone2.clone(),
                        }
                    }));
                }
            }
        }
        
        let status = child.wait().await;
        let id_fin = id_clone.clone();
        let app_fin = app_clone.clone();
        match status {
            Ok(s) if s.success() => {
                {
                    let state = app_fin.state::<AppState>();
                    let mut downloads = state.downloads.lock().unwrap();
                    if let Some(item) = downloads.iter_mut().find(|d| d.id == id_fin) {
                        item.status = "finished".to_string();
                        item.progress = 100;
                        item.message = "Completado".to_string();
                    }
                }
                
                let _ = window_clone.emit("download-progress", DownloadProgress {
                    progress: 100,
                    speed: "".to_string(),
                    eta: "".to_string(),
                    status: "finished".to_string(),
                    message: "Descarga exitosa".to_string(),
                });
                
                let _ = app_fin.emit("download-event", serde_json::json!({
                    "type": "finished",
                    "item": {
                        "id": id_fin,
                        "progress": 100,
                        "status": "finished",
                        "message": "Completado",
                        "is_video": true,
                        "path": path_clone.clone(),
                    }
                }));
            }
            _ => {
                // Capturar el mensaje de error de stderr si existe
                let mut err_reader = BufReader::new(stderr).lines();
                let mut err_msg = String::new();
                while let Ok(Some(line)) = err_reader.next_line().await {
                    if line.contains("ERROR:") {
                        err_msg = line.replace("ERROR:", "").trim().to_string();
                        break;
                    }
                }
                if err_msg.is_empty() {
                    err_msg = "Error de descarga. Verifica la URL o la conexión.".to_string();
                }
                
                {
                    let state = app_fin.state::<AppState>();
                    let mut downloads = state.downloads.lock().unwrap();
                    if let Some(item) = downloads.iter_mut().find(|d| d.id == id_fin) {
                        item.status = "error".to_string();
                        item.message = err_msg.clone();
                    }
                }
                
                let _ = window_clone.emit("download-progress", DownloadProgress {
                    progress: 0,
                    speed: "".to_string(),
                    eta: "".to_string(),
                    status: "error".to_string(),
                    message: err_msg.clone(),
                });
                
                let _ = app_fin.emit("download-event", serde_json::json!({
                    "type": "error",
                    "item": {
                        "id": id_fin,
                        "progress": 0,
                        "status": "error",
                        "message": err_msg,
                        "is_video": true,
                        "path": path_clone.clone(),
                    }
                }));
            }
        }
    });
    
    Ok("Descarga en cola".to_string())
}

#[tauri::command]
fn obtener_descargas(state: tauri::State<'_, AppState>) -> Vec<DownloadItem> {
    state.downloads.lock().unwrap().clone()
}

#[tauri::command]
async fn abrir_carpeta_descarga(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let formatted_path = path.replace('/', "\\");
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", formatted_path))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(parent) = std::path::Path::new(&path).parent() {
            std::process::Command::new("xdg-open")
                .arg(parent)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
async fn abrir_ventana_descargas(app: AppHandle) -> Result<(), String> {
    if let Some(downloads_win) = app.get_window("downloads") {
        downloads_win.show().map_err(|e| e.to_string())?;
        downloads_win.set_focus().map_err(|e| e.to_string())?;
    }
    Ok(())
}

// Abre la ventana de opciones de descarga y guarda el estado pendiente
#[tauri::command]
async fn abrir_opciones_descarga(app: AppHandle, label: String, title: String) -> Result<(), String> {
    // Guardar el estado pendiente
    {
        let state = app.state::<AppState>();
        let mut pending = state.pending_download.lock().unwrap();
        *pending = Some(PendingDownload { label: label.clone(), title: title.clone() });
    }

    // Crear o enfocar la ventana de opciones
    let app_clone = app.clone();
    app.run_on_main_thread(move || {
        if let Some(win) = app_clone.get_window("download-options") {
            let _ = win.show();
            let _ = win.set_focus();
        } else {
            let _ = tauri::WebviewWindowBuilder::new(
                &app_clone,
                "download-options",
                tauri::WebviewUrl::App("download-options.html".into())
            )
            .title("Opciones de Descarga")
            .inner_size(420.0, 400.0)
            .resizable(false)
            .center()
            .build();
        }
    }).map_err(|e| e.to_string())
}

// Devuelve la información de descarga pendiente (label + título) a la ventana de opciones
#[tauri::command]
fn obtener_pendiente_descarga(state: tauri::State<'_, AppState>) -> serde_json::Value {
    let pending = state.pending_download.lock().unwrap();
    match pending.as_ref() {
        Some(p) => serde_json::json!({ "label": p.label, "title": p.title }),
        None => serde_json::json!({ "label": null, "title": null }),
    }
}

// Verifica si ffmpeg está disponible en el sistema
#[tauri::command]
fn verificar_ffmpeg(app: AppHandle) -> bool {
    tiene_ffmpeg(&app)
}

#[tauri::command]
async fn window_minimize(window: Window) -> Result<(), String> {
    window.minimize().map_err(|e| e.to_string())
}

#[tauri::command]
async fn window_maximize(window: Window) -> Result<(), String> {
    if window.is_maximized().map_err(|e| e.to_string())? {
        window.unmaximize().map_err(|e| e.to_string())
    } else {
        window.maximize().map_err(|e| e.to_string())
    }
}

#[tauri::command]
async fn window_close(window: Window) -> Result<(), String> {
    window.close().map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let http_client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("Error al crear cliente HTTP");

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState { downloads: Mutex::new(Vec::new()), http_client, pending_download: Mutex::new(None) })
        .setup(|app| {
            // Hilo de sondeo (polling) asíncrono para detectar cambios de URL en las webviews de las pestañas
            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut last_urls = std::collections::HashMap::new();
                loop {
                    tokio::time::sleep(tokio::time::Duration::from_millis(400)).await;
                    for (label, wv) in app_handle.webviews() {
                        if label != "main" && label != "downloads" {
                            if let Ok(url) = wv.url() {
                                let url_str = url.to_string();
                                let changed = match last_urls.get(&label) {
                                    Some(last) => last != &url_str,
                                    None => true,
                                };
                                if changed {
                                    last_urls.insert(label.clone(), url_str.clone());
                                    if let Some(main_window) = app_handle.get_window("main") {
                                        let _ = main_window.emit("webview-status", serde_json::json!({
                                            "label": label,
                                            "url": url_str,
                                            "canGoBack": true,
                                            "canGoForward": true
                                        }));
                                    }
                                }
                            }
                        }
                    }
                }
            });
            // Interceptar el cierre de la ventana de descargas para ocultarla en vez de destruirla
            if let Some(downloads_win) = app.get_window("downloads") {
                let win_clone = downloads_win.clone();
                downloads_win.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_clone.hide();
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            crear_tab,
            mostrar_tab,
            cerrar_tab,
            reportar_url_cambio,
            reportar_titulo_tab,
            navigate_to,
            go_back,
            go_forward,
            reload,
            go_home,
            descargar_actual_video,
            abrir_opciones_descarga,
            obtener_pendiente_descarga,
            verificar_ffmpeg,
            obtener_descargas,
            abrir_carpeta_descarga,
            abrir_ventana_descargas,
            open_devtools,
            cerrar_ventana,
            window_minimize,
            window_maximize,
            window_close
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
