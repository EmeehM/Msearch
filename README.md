# 🟢 Msearch - Micro-Navegador Estilo Terminal y Descargador de Videos

¡Bienvenido a **Msearch**! Un micro-navegador web rápido, minimalista y seguro, diseñado con una estética clásica de terminal de comandos. 

Además de ser sumamente ligero y cuidar tu privacidad, incluye una potente herramienta integrada para descargar tus videos favoritos con un solo clic.

---

## 🚀 Características Principales

*   **Estética Retro Terminal**: Interfaz limpia en tipografía monoespaciada con tonos verde neón y animaciones fluidas que te harán sentir en una consola de comandos.
*   **Navegación por Pestañas**: Abre múltiples páginas web en la misma ventana. Puedes navegar en una pestaña mientras esperas una descarga en otra.
*   **Bloqueador de Anuncios y Rastreadores**: Bloquea de forma nativa scripts de anuncios y trackers conocidos (Google Ads, Analytics, DoubleClick, Facebook, etc.) y oculta dinámicamente elementos de anuncios mediante filtros visuales de carga rápida.
*   **Descarga de Videos en 1 Clic**: Descarga videos directamente desde la página que estás viendo. Msearch descarga e instala de forma automática y transparente el extractor de videos en tu primer uso.
*   **Indicador de Progreso Detallado**: El botón de descargas y la barra de progreso te muestran en tiempo real el porcentaje descargado, la velocidad (ej. `4.5 MB/s`) y el tiempo estimado para finalizar (ETA).
*   **Calidad de Video Optimizada**: Descarga videos en la mejor calidad disponible (hasta 1080p si tienes FFmpeg instalado, o forzando una calidad mínima de 720p sin necesidad de herramientas externas).

---

## ⌨️ Atajos y Control de Navegación

### Teclado
*   `Ctrl + T`: Abre una nueva pestaña.
*   `Ctrl + W`: Cierra la pestaña activa.
*   `Ctrl + L`: Enfoca y selecciona la barra de direcciones de inmediato.

### Ratón (Gestos de Pestañas)
*   `Ctrl + Click` o `Click Central` (rueda del ratón) en cualquier enlace dentro de una página para abrirlo automáticamente en una **nueva pestaña** en segundo plano.
*   `Click Central` (rueda del ratón) sobre cualquier pestaña en la barra superior para **cerrarla** al instante.

---

## 📥 Cómo Instalar y Usar Msearch

### Paso 1: Instalar la Aplicación
1. Descarga el instalador de Msearch para Windows (`.msi`) o la versión ejecutable portable (`.exe`).
2. Haz doble clic en el instalador y sigue los pasos para instalarlo o ejecútalo directamente si usas la versión portable.

### Paso 2: Navegar
*   **Escribir URLs**: Escribe la dirección web en la barra superior (ejemplo: `youtube.com`) y presiona `Enter`.
*   **Buscar**: Si escribes algo que no es una dirección web, Msearch buscará automáticamente tu consulta en **DuckDuckGo** (el motor de búsqueda enfocado en la privacidad).
*   **Nueva pestaña**: Haz clic en el botón `+` en la barra superior o presiona `Ctrl + T`.

### Paso 3: Descargar Videos
1. Entra a una página de video compatible (como YouTube, Vimeo, etc.).
2. El icono de descarga (la flecha hacia abajo 📥) en la esquina superior derecha se habilitará automáticamente.
3. Haz clic en él. Verás cómo aparece el progreso de la descarga en el toolbar superior.
4. Una vez completado, el archivo de video se guardará directamente en tu carpeta de **Descargas** de Windows (`Downloads`).

---

## ⚡ ¿Cómo obtener la máxima calidad de video (1080p)?

Msearch está configurado para descargar videos en calidad **720p** de forma nativa sin que tengas que instalar nada más en tu computadora. 

Si deseas habilitar la descarga en **Full HD (1080p o superior)**, las plataformas de video requieren unir las pistas de audio y video en una sola. Para que Msearch haga esto automáticamente:
1. Instala **FFmpeg** en tu sistema Windows (la forma más fácil es abrir una terminal/PowerShell y escribir: `winget install Gyan.FFmpeg`).
2. ¡Listo! Msearch detectará automáticamente FFmpeg en tu computadora y tus descargas se realizarán en Full HD (1080p).
