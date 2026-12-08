# RapidRAW MCP

Permite que un agente de IA (Claude Code, Codex, OpenCode…) edite fotos en un RapidRAW abierto, usando el mismo
editor que ves tú: abre carpetas, ajusta, crea máscaras, previsualiza y exporta. Lo que cambias a mano, el agente
lo ve, y al revés. Solo Windows.

```
agente (cliente MCP) → rapidraw-mcp.exe → pipe local autenticado → RapidRAW
```

## Qué puede hacer

| Capacidad | Qué pasa |
|---|---|
| Copiar el look de una foto de referencia | El agente lee cómo se hizo la referencia (blancos, negros, cada familia de color) y reestiliza las fotos una por una, comparando cada una con la referencia y juzgando el resultado a ojo. No se pega un único filtro sobre todo. |
| Descartar cientos de fotos midiendo | `assess_photos` mide nitidez (del rostro principal cuando lo hay), exposición y recorte, comparando contra otras fotos de la misma cámara, y sugiere estrellas y fotos movidas. |
| Seleccionar un sujeto limpiamente | `select_dress` y `select_skin` convierten una silueta de IA en una máscara limpia usando los píxeles de la propia foto, en muchas fotos con una sola llamada, con correcciones locales medidas. |
| Medir como un panel de scopes | `measure_regions` compara regiones lado a lado (rostro, máscaras, el exterior de cualquiera): histograma, percentiles por canal, nivel en stops y color de la piel. Con `scopes` devuelve en una imagen el histograma, el histograma RGB, el waveform, el RGB parade, el vectorscopio (con la línea de piel), el falso color y el monitor de luma. |
| Ajustar midiendo, en lazo cerrado | `auto_grade` mueve los sliders hasta que cada región mida lo que pediste (por ejemplo el rostro en un nivel y el fondo a tantos stops por debajo), conserva la mejor ronda, escribe una sola vez y vuelve a medir lo guardado. Con `dry_run` solo informa. Mide números, no gusto: después se mira la foto. |
| Planear pedidos de varios pasos | `plan_task` lee la carpeta y convierte un pedido escrito en español o inglés en un plan ordenado, con conteos reales, tiempos estimados y los límites de las herramientas. |
| No perder trabajo en una tarea larga | Las exportaciones, máscaras de IA y lotes devuelven un id de trabajo en vez de agotar el tiempo. El trabajo sigue si el agente deja de esperar, y se puede seguir o cancelar. |
| Confiar en lo que reporta | Una respuesta dice `saved: true` solo cuando el sidecar en disco se escribió y se leyó de vuelta con el mismo contenido. Las exportaciones y borrados se confirman en disco. |
| Diagnosticarse solo | `rapidraw-mcp.exe --doctor`, un log correlacionado entre los tres procesos y un reporte en Markdown por cada sesión del agente. |

## Medir como un colorista: scopes y `auto_grade`

El agente no tiene que adivinar a ojo si el rostro quedó claro o si el fondo se comió el color: puede medirlo, igual
que un panel de scopes, y ajustar hasta que los números lleguen a lo que pediste.

### `measure_regions`: histogramas y scopes por región

Compara regiones de la edición actual lado a lado. Una región es una máscara (`mask_id`), el rostro (`face: true`),
un rectángulo (`region`) o todo menos una máscara o el rostro (`outside: true`, por ejemplo el fondo alrededor de la
cara). De cada región devuelve:

- el histograma de luminancia (32 barras) y los percentiles p5, p50 y p95 de cada canal R, G y B;
- el nivel en **stops** (luz lineal, 0 = gris medio) y las estadísticas de siempre (recorte, saturación, calidez);
- el color mediano en Lab, con su croma y su ángulo de tono (la piel cae cerca de 40-70°);
- un bloque `relative_to_first` con las diferencias contra la primera región: stops, luminancia, calidez,
  saturación y tono.

Con `scopes` devuelve además **una imagen** con los scopes de la primera región (lo que queda fuera se atenúa):

| Scope | Para qué sirve |
|---|---|
| `histogram` | Cómo se reparten sombras, tonos medios y luces |
| `rgb_histogram` | Cada canal por separado: dominantes de color |
| `waveform` | Dónde cae la luz, columna por columna de la foto |
| `parade` | Los tres canales RGB lado a lado: se ve un cast de un vistazo |
| `vectorscope` | Tono y saturación. La línea de piel marca dónde debe caer el rostro; la respuesta dice cuántos grados se aparta |
| `false_color` | Bandas de exposición: negro recortado, gris medio, piel clara, casi blanco y blanco recortado, con el porcentaje de cada una |
| `luma` | El brillo sin color |

`scopes: ["all"]` los dibuja todos. Ejemplo (rostro y fondo, con scopes del rostro):

```json
{
  "path": "C:/Fotos/IMG_9200.CR2",
  "regions": [
    { "name": "rostro", "face": true },
    { "name": "fondo", "face": true, "outside": true }
  ],
  "scopes": ["all"]
}
```

### `auto_grade`: ajustar midiendo, en lazo cerrado

Cada paso es una región y lo que debe medir. La herramienta prueba valores renderizando, mide las regiones como lo
hace `measure_regions`, mueve los sliders (exposición, temperatura, tinte y saturación, de toda la foto o de una
máscara) y repite hasta que cada región queda dentro de la tolerancia. Se queda con la mejor ronda, **escribe una sola
vez** y vuelve a medir lo guardado. Los objetivos posibles son `luma_p50`, `exposure_stops`, `vs` (tantos stops contra
un paso anterior), `warm_minus_cool`, `green_minus_magenta` y `saturation_pct`.

```json
{
  "path": "C:/Fotos/IMG_9200.CR2",
  "steps": [
    { "name": "rostro", "face": true, "target": { "exposure_stops": 0.2 } },
    { "name": "fondo", "mask_id": "<id de la máscara del fondo>",
      "target": { "vs": { "step": "rostro", "exposure_stops": -1.0 } } }
  ]
}
```

Reglas que conviene saber:

- Dos pasos no pueden mover el mismo slider: el fondo necesita su propia máscara (`add_mask` primero) para no mover
  también el rostro. Si falta, la herramienta se detiene y lo dice.
- `dry_run: true` calcula y cuenta qué fijaría, sin escribir nada. Un `undo` revierte lo escrito.
- Si un objetivo no se alcanza, la respuesta dice qué lo limitó (por ejemplo un slider en su tope).
- Mide números, no gusto: después conviene mirar la foto. Los objetivos pueden salir de una foto de referencia que te
  guste, midiéndola con `measure_regions`.

## Cómo se conecta

Una sola vez:

```powershell
cd mcp
cargo build        # el servidor MCP
.\install.ps1      # instala "MCP RapidRAW" y registra los agentes
```

`install.ps1` registra el servidor en Claude Code, Codex, OpenCode y DeepSeek Harness, y crea la config en
`%APPDATA%\RapidRAW-MCP\config.json` (clave privada y carpetas permitidas; por defecto `Pictures\RapidRAW-MCP`).
Para permitir otra carpeta: `.\setup.ps1 -Roots <carpeta>`.

Después no hay que hacer nada más: si el agente llama una herramienta y el editor no está abierto, el servidor lo
abre solo. Si está abierto el RapidRAW normal (sin MCP), hay que cerrarlo.

Registro manual en Claude Code:

```powershell
claude mcp add rapidraw --scope user -- "<ruta>\rapidraw-mcp.exe"
```

Si algo falla: `rapidraw-mcp.exe --doctor` dice qué está mal y cómo arreglarlo.

## Cómo funciona

- Solo toca las carpetas permitidas en `config.json`. Las ediciones son sidecars de RapidRAW: los originales
  nunca se reescriben.
- Para pedidos de varios pasos, el agente llama primero `plan_task`: lee la carpeta y devuelve un plan con
  números reales y tiempos.
- Las operaciones largas (exportar, máscaras de IA, medir nitidez) devuelven un id de trabajo y siguen en segundo
  plano; se consultan con `job_status`.
- Cada sesión deja un reporte en `%APPDATA%\RapidRAW-MCP\reports\` con lo que salió bien, mal o con avisos.

## Pruebas

Todo está en Rust, dentro de este crate. Las pruebas comparten un cliente MCP por stdio (`tests/common/mod.rs`) que
arranca `rapidraw-mcp.exe`, hace el `initialize` y llama herramientas.

Sin editor (corren con un `cargo test` normal):

```powershell
cd mcp
$env:CARGO_BUILD_JOBS = 6
cargo test -j 6 -- --test-threads=6
```

Además de las pruebas unitarias del servidor, `tests/server.rs` arranca el servidor con una clave aleatoria y un
perfil temporal (no puede llegar a ningún editor ni toca tu `bridge.log`): comprueba el handshake, que la lista de
herramientas sea exactamente la esperada y que un editor ausente se informe como error de herramienta (con su
código `[editor_…]`) en vez de colgarse.

Con el editor abierto (`tests/live.rs`, marcadas `#[ignore]`, se piden a mano). Trabajan sobre PNG sintéticos y
copias en una carpeta desechable `_smoke-…`, `_stress-…` o `_repro-…` dentro de la primera carpeta permitida, que se
borra al final; después devuelven el editor a la carpeta, los filtros y la foto que tenía abiertos. Corren de una en
una aunque se pidan juntas. Usan `target/debug/rapidraw-mcp.exe` y la config de `%APPDATA%\RapidRAW-MCP`.

```powershell
cargo test --test live -- --ignored --nocapture          # todas
cargo test --test live smoke -- --ignored --nocapture    # una sola
```

| Prueba | Qué comprueba |
|---|---|
| `smoke` | Herramientas de punta a punta: carpetas, guardia de rutas (fuera de las carpetas, `..`, no imágenes, export que escapa), estrellas, marcas, colores, etiquetas, filtros, selección, rangos, preview con análisis, revisión obsoleta, validación, antes/después, deshacer/rehacer, recorte y giro, auto, presets, máscaras medidas con números, overlay, exportación verificada en disco con el original intacto y papelera. |
| `stress` | Varios servidores a la vez contra un editor (uno por llamada): ninguna respuesta cruzada y estrellas finales coherentes. `RAPIDRAW_MCP_STRESS_FOLDER` usa otra carpeta en vez de PNG sintéticos (sus estrellas quedan en 0). |
| `repro_reopen` | Al volver a una foto, las máscaras del editor coinciden con el sidecar en disco. |
| `repro_verify` | `saved` significa que el sidecar tiene la edición; un valor fuera de rango se recorta y se informa; un sidecar bloqueado se informa; pegar y resetear se confirman; las máscaras coinciden al reabrir. |
| `repro_transaction` | Un `select_dress` o `add_mask` que no encuentra vestido conserva la máscara que iba a reemplazar. |
| `repro_skin` | `select_skin` en una foto sin personas termina sin éxito y limpio. |
| `repro_busy` | Un `status` contesta enseguida aunque haya una exportación larga en curso. |
| `repro_abandon` | Si el agente que pidió una exportación desaparece, el editor no queda ocupado para el siguiente. |
| `repro_queue` | Dos exportaciones pedidas a la vez corren una después de la otra (según `bridge.log`). |
| `repro_jobs` | Una tarea larga devuelve un id que se sigue, se cancela y sobrevive al agente. Abre el editor con `RAPIDRAW_MCP_DETACH_S=2`; si no, se informa como no probada. |
| `repro_reload` | **Recarga la ventana del editor (F5)** a mitad de una exportación: quien llamó se entera en vez de esperar. |
| `repro_minimized` | **Minimiza la ventana del editor** y la restaura: las llamadas no se frenan ni se cuelgan. |

`repro_busy`, `repro_abandon`, `repro_queue`, `repro_jobs` y `repro_reload` copian hasta tres RAW de
`<primera carpeta permitida>\raw-copias` (o de `RAPIDRAW_MCP_RAW_SOURCE`); si no hay, se saltan. Al final cada `repro_*`
imprime un resumen y las líneas de aviso que `bridge.log` ganó durante la prueba.

Llamadas sueltas a mano, con el editor abierto (`cargo build` antes; `SAVE_IMAGE=ruta.jpg` guarda la imagen). En
PowerShell, `--%` pasa las comillas del JSON tal cual:

```powershell
cargo run --example call --% -- get_photo "{\"path\": \"foto.CR2\"}"
```

## xmode: el estilo predeterminado

Un estilo es una receta en fases que el agente sigue **foto por foto, mirando cada una**; no pega los mismos
valores en todas. `xmode` viene incluido y es el predeterminado: al decir "edita mis fotos" (o "estilo xmode"),
`plan_task` devuelve estas fases.

1. **Inicio limpio:** resetea la foto y usa siempre **AgX**. Nada más.
2. **Diagnóstico, sin tocar nada:** si son varias fotos, primero mira **todo el set** (`assess_photos` y hojas de
   `review_set`), lo agrupa por escena y luz y elige la foto modelo de cada grupo. Después, foto por foto, mide la
   **foto completa** con todos los scopes (`measure_regions` sin regiones) y lee la curva con `get_adjustments`.
   Termina escribiendo la **intención** de la foto y **acordando el objetivo contigo**, una vez para todo el set: te
   dice qué encontró y qué es posible con esas fotos. Si ya dijiste qué buscas ("usa xmode y que se vean luminosas"),
   lo evalúa contra el diagnóstico y te dice cómo lo logrará y dónde se queda corto; si no, te pregunta qué quieres
   lograr con dos o tres opciones basadas en lo que vio, y espera tu respuesta.
3. **Tono:** solo curva paramétrica de luma y exposición básica (exposición, contraste, blancos y negros).
4. **Máscaras:** pocas y creativas, de cualquier tipo, solo las que pida la intención.
5. **Color:** todas las herramientas de color (curvas RGB, mezclador, color grading, temperatura). El rostro se
   mide solo para la piel.
6. **Detalle y set:** presencia, nitidez, reducción de ruido, efectos, viñeta y grano; al final vuelve a mirar todo
   el set con `review_set` y empareja las fotos que se salen.

No se usa si pides otro look (una foto de referencia o "cinematográfico").

Gestión de estilos: `list_styles`, `get_style`, `save_style`, `set_default_style`, `delete_style`. Se guardan en
`%APPDATA%\RapidRAW-MCP\styles.json`; puedes crear los tuyos y fijar otro como predeterminado.
