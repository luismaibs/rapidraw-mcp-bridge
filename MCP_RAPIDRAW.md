# Conector MCP para RapidRAW

Fecha: 2 de noviembre de 2026.

## 1. Decisión del proyecto

El único objetivo es desarrollar un conector MCP que conecte un agente con la aplicación de código abierto RapidRAW y le permita controlar su biblioteca y realizar edición fotográfica profesional con sus herramientas reales.

Se descarta el enfoque anterior de Ibarra Photo AI: aplicación propia para bodas, catálogo SQLite independiente, selección narrativa, entrenamiento de estilos e infraestructura generativa adicional. La selección y clasificación de fotos sí forman parte del nuevo conector, usando la biblioteca de RapidRAW.

Por instrucción del usuario, el estado final solicitado para esta carpeta es conservar únicamente este documento. El código, dependencias, archivos de prueba, fotos locales del proyecto y documentos anteriores se enviaron a la papelera. La carpeta oculta `.git` permanece pendiente porque Windows rechazó enviarla a la papelera; el borrado permanente había sido rechazado por la revisión automática. Este archivo es la especificación para iniciar después desde una base limpia; no representa una implementación terminada. Las fotografías o archivos ubicados fuera de esta carpeta no forman parte de esta limpieza.

## 2. Qué quiere conseguir el usuario

El usuario habla con su agente, le indica dónde están las fotografías y le pide que las abra en RapidRAW, las examine y las edite. El agente debe ver cada fotografía original y el resultado de los cambios, manipular los controles del editor y refinar hasta cumplir las instrucciones.

La IA actúa como retocador: decide ajustes y usa las herramientas. RapidRAW procesa la fotografía. La prioridad es editar la imagen original mediante parámetros y máscaras, manteniendo textura, identidad y una receta editable.

No se busca añadir IA generativa más allá de lo que RapidRAW ya tenga. El desarrollo inicial del MCP se centra en biblioteca, revelado, máscaras y exportación. Reconocer un vestido, una piel o un rostro para producir una máscara es segmentación; no implica generar una fotografía nueva.

## 3. Ejemplos de instrucciones

- «Aquí están estas fotos: ábrelas en RapidRAW y edítalas».
- «Crea un pincel o una máscara sobre el vestido de la novia y quítale los tonos azules conservando textura y altas luces».
- «Selecciona las pieles y corrige su color sin afectar el fondo».
- «Selecciona los rostros y ajusta su exposición».
- «Selecciona estas fotos, ponles cinco estrellas y márcalas como elegidas».
- «Filtra las rechazadas y envíalas a la papelera».

La calidad profesional exige inspección de máscaras, bordes, textura y resultado ampliado. Enviar números a controles sin revisar visualmente la imagen no satisface el objetivo.

## 4. Conexión real con RapidRAW

Arquitectura prevista:

**Agente con visión / cliente MCP → servidor MCP → puente interno de RapidRAW → biblioteca, estado de edición, historial, guardado y motor de render existentes.**

El puente debe utilizar las acciones y el estado reales del editor. Los cambios del agente se ven en RapidRAW y los cambios manuales quedan disponibles al consultar desde el agente. Escribir sidecars por fuera sin sincronizar la aplicación no es suficiente.

El agente externo aporta razonamiento y visión; MCP expone herramientas y devuelve resultados. Se verificará que el cliente elegido admita imágenes devueltas por herramientas. Todavía no se ha elegido ni validado un agente, un transporte o una configuración concreta.

El antiguo nombre «AI Connector» de RapidRAW corresponde a una integración existente de procesamiento de IA; no debe confundirse con este nuevo conector MCP para controlar el editor.

## 5. Biblioteca y clasificación

El MCP debe permitir:

- Abrir carpetas e incorporar o localizar fotografías mediante los flujos existentes de RapidRAW.
- Listar fotografías y consultar metadatos, dimensiones y estado actual.
- Seleccionar una fotografía, varias, todas las visibles o un conjunto indicado explícitamente.
- Distinguir fotografía activa, selección múltiple, conjunto filtrado y biblioteca completa.
- Abrir una fotografía en el editor y acceder a las vistas de comparación disponibles.
- Consultar, asignar y quitar estrellas de 0 a 5.
- Consultar y cambiar las marcas elegida, rechazada y sin marca, respetando la semántica del editor y su interacción con las estrellas.
- Consultar, asignar y quitar las etiquetas de color existentes.
- Consultar y cambiar filtros por estrellas, condición de calificación, marcas y colores.
- Copiar y pegar ajustes mediante las funciones existentes, indicando origen, destinos y qué se copia.
- Eliminar fotografías mediante la operación real de papelera y devolver resultados por archivo.

La eliminación de fotos es una capacidad solicitada expresamente. Debe operar sobre objetivos identificados y comprobar la selección y revisión correspondientes; no debe convertir un error de selección en un borrado permanente silencioso. Las pruebas de eliminación se realizan con archivos desechables.

## 6. Controles de la captura compartida

El usuario compartió una captura de la barra de RapidRAW con estrellas, marcas de elegida/rechazada, controles de copiar/pegar ajustes, opciones, filtros, etiquetas de color, zoom y disposición de paneles.

Esos controles forman parte del alcance de la conexión: consultar su estado y accionarlos cuando exista una operación correspondiente. Se incluyen zoom, vistas y disposición de paneles. Cada icono se debe mapear a su implementación real antes de declarar soporte; la captura no demuestra por sí sola que ya exista un comando programático.

## 7. Revelado y ajustes globales

- Descubrir parámetros, tipos, límites, unidades, valores actuales y capacidades disponibles.
- Leer y modificar controles existentes de exposición, balance de blancos, tono, curvas, HSL/color, detalle, enfoque, reducción de ruido y otros ajustes soportados.
- Exponer recorte, rotación y transformaciones existentes donde puedan controlarse correctamente.
- Aplicar cambios parciales sin reiniciar controles ajenos a la instrucción.
- Usar el motor de RapidRAW para previsualización y exportación, conservando la receta no destructiva.
- Guardar, consultar historial, deshacer y comparar antes/después.

El alcance no consiste en construir otro revelador ni en reproducir todos los controles con una interfaz nueva. El MCP debe descubrir y utilizar las capacidades reales de la versión de RapidRAW adoptada.

## 8. Pinceles, máscaras y ajustes locales

- Crear y editar trazos de pincel con sus propiedades disponibles, como tamaño, suavidad, opacidad y flujo.
- Crear y refinar las formas, degradados y máscaras que ya soporte RapidRAW.
- Añadir, restar, intersectar, invertir y suavizar máscaras cuando el motor lo permita.
- Exponer la segmentación existente por texto, sujeto, rostro y partes disponibles, incluidas pieles cuando estén soportadas.
- Identificar una máscara concreta y aplicar solamente sus ajustes locales compatibles.
- Obtener una vista de máscara superpuesta para revisar cobertura y bordes.
- Refinar una selección automática con pincel u otras herramientas disponibles.
- Comunicar falta de modelo, selección vacía, capacidad no soportada y fallos de ejecución.

No se presupone que todos los ajustes globales existan como ajustes locales ni que un modelo seleccione perfectamente el vestido o la piel. El agente debe inspeccionar la selección antes de aceptarla.

## 9. Visión y ciclo de revisión

El MCP debe devolver imágenes que el agente pueda ver:

- Previsualización de la fotografía actual.
- Estado anterior y posterior a la edición para comparación.
- Recortes ampliados para inspeccionar rostros, piel, textura y bordes.
- Máscaras superpuestas, con identificación de máscara e imagen.

Flujo esperado: **ver → seleccionar → inspeccionar máscara → ajustar → volver a ver → refinar → guardar o exportar**.

Cada imagen devuelta debe indicar fotografía, revisión y dimensiones. Las coordenadas de pinceles y selecciones deben transformarse correctamente entre fotografía, preview, recortes, rotación y perspectiva. No se deben aplicar coordenadas derivadas de una vista antigua a una vista distinta sin transformarlas.

## 10. Fiabilidad y trabajos

- Identificar conexión, versión y capacidades disponibles.
- Validar entradas y evitar cambios sobre revisiones obsoletas sin reconciliación explícita.
- Ejecutar operaciones en el mismo flujo de estado y persistencia que usa el editor.
- Distinguir cambio aplicado, render pendiente, receta guardada y exportación finalizada.
- Exponer identificador de trabajo, progreso, finalización, cancelación y errores para tareas largas.
- Devolver éxito o fallo por fotografía en los lotes, sin ocultar fallos parciales.
- Mantener originales intactos durante la edición. La eliminación solicitada es una operación explícita y separada de biblioteca.
- Respetar las carpetas que el usuario marque como protegidas. Para pruebas de escritura se utilizan copias autorizadas.
- No presumir que el agente es local: el destino de las previsualizaciones depende del cliente y proveedor configurados.

Los nombres, esquemas y transporte definitivos de las herramientas se decidirán al inspeccionar la base limpia. Estas capacidades todavía no son herramientas implementadas.

## 11. Exportación

Exponer los formatos, calidad, dimensiones, perfiles y opciones de metadatos que soporte RapidRAW. Usar el mismo motor y receta que producen la previsualización. Informar destino, progreso y resultado real de cada archivo; conservar el original y comunicar errores o cancelación.

## 12. Cómo retomar el desarrollo

1. Obtener una copia limpia de RapidRAW desde su repositorio oficial: https://github.com/CyberTimon/RapidRAW.
2. Fijar una revisión concreta y conservar licencia y atribuciones. La copia inspeccionada en este chat estaba basada en `d30a65a803856b1e2f452cff998e0de8f13e7d0f`; no es una versión futura obligatoria.
3. Instalar dependencias y comprobar compilación web, tipos y ejecución nativa antes de añadir modificaciones. Registrar los problemas que existan en la base.
4. Inspeccionar acciones de biblioteca, estado de edición, máscaras, render, historial, guardado y exportación para construir el puente interno.
5. Implementar primero conexión MCP y lectura de capacidades/estado; después selección, estrellas, marcas y colores.
6. Añadir previews, edición global, máscaras y revisión visual.
7. Añadir papelera, controles de vista, copiar/pegar y exportación, con pruebas adecuadas.
8. Conectar el agente elegido y validar el flujo completo, incluyendo cambios manuales y cambios del agente en ambos sentidos.

No reintroducir módulos del enfoque anterior salvo una nueva instrucción del usuario.

## 13. Criterios de aceptación

Primera prueba integrada:

1. Conectar un cliente MCP con un RapidRAW abierto y comprobar conexión y capacidades.
2. Listar copias de prueba, seleccionar fotos, cambiar estrellas/marca/color, filtrar y verificar que la interfaz y la persistencia coinciden.
3. Abrir una foto y devolver una imagen visible al agente.
4. Leer y cambiar un ajuste global real; ver el resultado actualizado en el agente y en RapidRAW.
5. Crear una máscara local, inspeccionar su cobertura y modificar un ajuste compatible.
6. Deshacer y comprobar restauración; guardar y reabrir la receta.
7. Exportar y comprobar el archivo resultante y la integridad del original.
8. Enviar un archivo desechable a la papelera y verificar el resultado por archivo.
9. Cambiar un control manualmente y comprobar que el agente lee el nuevo estado.

Prueba de calidad posterior: vestido blanco con dominante azul, pieles, rostros, luz mixta y bordes delicados. Se requiere inspección ampliada y revisión humana; conectar el protocolo no demuestra por sí solo calidad profesional.

## 14. Estado al cerrar este chat

Se acordaron y documentaron objetivo, capacidades y arquitectura. Se inspeccionó una copia modificada de RapidRAW y se encontraron implementaciones existentes de pinceles, máscaras, segmentación por texto/rostro y ajustes locales que pueden servir de base, sujetas a validación en la versión limpia.

No se implementó un servidor MCP ni se validó una conexión agente-editor. La copia descartada compilaba en web, tenía 65 diagnósticos heredados de TypeScript y no contaba con compilación nativa completa validada en esta sesión. Estos resultados describen la copia retirada; no certifican ni descalifican la base limpia futura.

La prioridad siguiente es empezar desde RapidRAW limpio y desarrollar exclusivamente la conexión MCP descrita aquí.

## 15. Plan de construcción y capacidad

Investigación del 2 de noviembre de 2026. Se propone empezar en una estación Windows con un agente con visión. Las cifras siguientes son objetivos de ensayo. La capacidad efectiva se determinará por equipo, resolución y operación.

### Arquitectura elegida

Un proceso ligero recibe las llamadas MCP y un puente dentro de RapidRAW ejecuta las acciones. Para Windows se propone una tubería con nombre restringida al usuario del sistema entre ambos procesos. RapidRAW conserva la propiedad de la biblioteca, el historial, el render y los trabajos admitidos. Varios clientes pueden compartir el puente de una instancia sin iniciar otra copia del motor ni cargar el modelo por cliente. Esta ruta requiere distribuir una compilación de RapidRAW con el puente, salvo que la revisión elegida ofrezca una extensión equivalente.

Empezar con **stdio** si el agente admite servidores locales y resultados de imagen. Incorporar **Streamable HTTP** si el cliente requiere una URL o se decide ofrecer acceso remoto. En ese caso, autenticar clientes, validar origen, limitar tráfico por identidad y usar TLS fuera del equipo. El transporte determina cómo se conecta el agente. El número de RAW procesables a la vez depende del motor y del equipo. La revisión MCP publicada como vigente al investigar es 2026-07-28. Verificar en la primera fase la versión que comparten el SDK y el cliente concreto. [Transportes oficiales](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports) · [Versiones de MCP](https://modelcontextprotocol.io/specification/versioning).

### Puntos de integración comprobados

- En la revisión histórica inspeccionada, algunas acciones de estrellas y marcas actualizan la interfaz y gestionan después el posible error del comando nativo. Compartir la acción entre agente e interfaz y devolver confirmación de guardado. Si falla, reconciliar la vista y comunicar qué foto falló. [Acciones de biblioteca](https://github.com/CyberTimon/RapidRAW/blob/d30a65a803856b1e2f452cff998e0de8f13e7d0f/src/hooks/useLibraryActions.ts).
- El estado nativo contiene el contexto GPU, tareas de IA y el canal del trabajador de previews. La cola de IA mantiene y persiste trabajos. Integrar el puente con esos mecanismos y medir qué operaciones pueden ejecutarse sin cambiar la foto activa. [Estado nativo](https://github.com/CyberTimon/RapidRAW/blob/d30a65a803856b1e2f452cff998e0de8f13e7d0f/src-tauri/src/app_state.rs) · [Cola de IA](https://github.com/CyberTimon/RapidRAW/blob/d30a65a803856b1e2f452cff998e0de8f13e7d0f/src-tauri/src/ai_jobs.rs).
- Hay utilidades para estimar píxeles y reservar memoria. Verificar qué operaciones cubren y extender esa protección a las rutas nuevas. Para máscaras, publicar las combinaciones que realmente soporte la versión instalada y sus modelos disponibles. [Presupuesto de memoria](https://github.com/CyberTimon/RapidRAW/blob/d30a65a803856b1e2f452cff998e0de8f13e7d0f/src-tauri/src/memory_budget.rs) · [Máscaras nativas](https://www.getrapidraw.com/docs/other-panels/masks).

### Política de ejecución bajo carga

| Operación | Cómo se atenderá |
|---|---|
| Listar fotos, leer ajustes y consultar progreso | Lecturas paginadas con revisión. Reservar capacidad para estas consultas aunque la GPU esté ocupada. |
| Clasificar y editar | Agrupar cambios compatibles por foto y validar la revisión esperada, también frente a cambios manuales. Un gesto lógico produce una entrada de historial donde corresponda. |
| Cambiar foto activa, filtros y zoom | Ordenar los cambios por ventana. Un lote de fondo lleva identificadores explícitos de fotos. Verificar que conserva la selección del fotógrafo. |
| Pedir previews y recortes | Prioridad interactiva. Reutilizar resultados idénticos, compartir renders en curso y descartar previews interactivas superadas. Quien pidió una revisión concreta recibe esa revisión o un error. |
| Segmentar o exportar | Admitir un trabajo y devolver identificador. Empezar con una operación pesada por GPU y subir el límite solo cuando mejoren las fotos/minuto sin degradar la interacción ni agotar memoria. |

**Peso de imágenes.** Un RAW de 45 MP convertido a RGBA de 16 bits necesita unos 360 MB decimales para un solo búfer. Dos búferes ya suman unos 720 MB antes de máscaras, texturas y modelo. Estimar el coste por píxeles decodificados y reservas simultáneas. Medir RAM y VRAM por separado. El RAW se queda junto al editor. Para composición, devolver una preview comprimida de hasta 1.600 px de lado mayor como punto de partida. Para textura de piel y bordes del vestido, devolver un recorte al 100 %. Medir bytes de respuesta finales, incluida la codificación que recibe el cliente.

**Saturación.** Fijar límites por cliente y por instancia para llamadas activas, trabajos pendientes, bytes en cola, fotos por lote y puntos por trazo. Aplicarlos antes de decodificar imágenes o reservar GPU. Cuando se alcance un límite, devolver «ocupado» con indicación de reintento. Dar prioridad a la edición interactiva y reservar turnos de fondo para que una sucesión de previews permita terminar también las exportaciones.

**Caché y coordenadas.** La clave debe incluir foto, versión del original, revisión de ajustes y máscaras, transformación, zona, tamaño y perfil de color. Limitar caché por bytes y devolver con los píxeles la transformación usada. Un pincel dibujado sobre una vista anterior a un recorte o giro requiere recalcularse o volver a solicitar la vista.

**Lotes y fallos.** Congelar la lista de objetivos cuando el usuario pide «todas las visibles». Alimentar la cola por bloques y registrar el resultado por foto. Cada mutación lleva una clave de operación vinculada a cliente, objetivos y contenido. Repetirla tras perder la conexión recupera el estado conocido. Un trabajo aceptado debe seguir siendo consultable tras reconectar. Al reiniciar el editor, comprobar el efecto real antes de repetir un cambio, exportación o envío a papelera. Si el resultado es ambiguo, marcarlo para revisión. Publicar exportaciones desde temporales completos y limitar uso de disco y retención del registro.

### Fases y condiciones para avanzar

| Fase | Entrega futura | Prueba de aceptación |
|---|---|---|
| 0. Base y cliente | Fijar revisión y SDK, verificar compilación nativa y elegir agente. Registrar hardware y medir RapidRAW solo con copias representativas, caché fría y caliente. | El editor abre, guarda y exporta. El cliente muestra una imagen devuelta por MCP. Se conocen transporte y tamaño máximo de respuesta utilizables. |
| 1. Conexión real | Consultar capacidades, foto activa y selección. Seleccionar una foto, poner una estrella y devolver preview. | La estrella aparece en RapidRAW y persiste al reabrir. Un cambio manual se lee desde el agente. Dos llamadas simultáneas conservan la identidad de cada foto. |
| 2. Biblioteca | Selección múltiple, marcas, colores, filtros, comparación, zoom, paneles y copiar/pegar. Papelera sobre objetivos congelados. | Una orden sobre las visibles toca exactamente esas fotos. Un error de escritura se informa por archivo. Probar papelera y reintento con una copia desechable. |
| 3. Revelado | Leer límites y unidades, aplicar ajustes parciales, comparar, guardar y deshacer. Devolver previews y recortes. | Cambiar exposición, revisar, deshacer y reabrir la receta. Comprobar hash del original e identidad de la revisión devuelta. |
| 4. Máscaras | Pincel editable, combinación de máscaras, segmentación disponible por texto o rostro, superposición y ajuste local. | En una foto de boda, corregir dominante azul del vestido y piel por separado. Revisar bordes ampliados, textura, altas luces y fondo. Repetir con giro y recorte. |
| 5. Exportación y recuperación | Conectar exportación, cuotas, cancelación y seguimiento de lotes al planificador. | Interrumpir un lote durante el guardado y durante la exportación. Reconciliar por foto al reabrir y comprobar que no se duplica ninguna entrega. |
| 6. Capacidad | Ejecutar la matriz de carga y ajustar concurrencia donde las mediciones demuestren una mejora. | Entregar cifras sostenidas por operación, resolución y equipo, con el límite recomendado y el primer recurso que se satura. |

### Ensayos de capacidad propuestos

Medir desde el cliente. Separar tiempo para **aceptar un pedido** de tiempo para **terminar la foto**. El p95 es el tiempo en el que terminan 95 de cada 100 peticiones. Registrar también fallos, rechazos, profundidad de cola, tiempo de espera, fotos/minuto, bytes enviados, memoria máxima y fluidez del editor.

| Ensayo | Condiciones iniciales | Objetivo de aceptación |
|---|---|---|
| Consultas sostenidas | Biblioteca de 5.000 fotos, cuatro clientes, 20 consultas pequeñas/s en total durante diez minutos, con una exportación activa | p95 inferior a 250 ms para lecturas de estado. Medir por separado páginas de biblioteca. Informar rechazos además de latencia. |
| Ráfaga | 100 peticiones en un segundo, con lecturas y mutaciones repetidas | Cada petición obtiene resultado, identificador o rechazo explícito. Cero mutaciones duplicadas. La cola vuelve a su profundidad normal. |
| Trabajo mixto | Clasificar 1.000 fotos, exportar 100 RAW y pedir previews mientras una persona edita | Como meta inicial, p95 de preview hasta un 30 % por encima del mismo flujo interactivo en RapidRAW solo. Comparar misma resolución y estado de caché. El lote debe seguir avanzando. |
| Peso y duración | Fotos de 24 MP, 45 MP y máxima resolución real del estudio. Dos horas alternando máscaras, recortes y exportación | Sin agotamiento de RAM, VRAM o disco dentro del presupuesto declarado. Sin crecimiento continuo de memoria o cola tras calentamiento a carga sostenible. |
| Fallos y concurrencia | Cambiar de foto durante un render, editar manualmente durante un lote, desconectar, reiniciar, llenar disco y repetir una orden de papelera | Cero ediciones sobre foto equivocada, sobrescrituras del original o borrados repetidos. Resultado verificable o revisión pendiente por archivo. |

Si una prueba falla, separar tiempos de decodificación, GPU, disco, espera, compresión y transmisión al agente antes de aumentar trabajadores. Conservar el caso de carga, las versiones, los límites y los resultados para poder repetirlo al actualizar RapidRAW. Una ampliación a varias estaciones se evaluaría después de medir el techo de una estación y requeriría asignar a cada foto un único propietario de escritura.

## 16. Estado de implementación (2 de noviembre de 2026)

Implementado y probado en vivo contra una compilación de depuración de RapidRAW con el puente (prueba de humo en vivo, hoy `cargo test --test live smoke -- --ignored` en `mcp/`, sobre una carpeta de copias de prueba):

- **Servidor MCP** (`mcp/`, Rust, rmcp, stdio): 27 herramientas. Tubería con nombre de Windows autenticada con `RAPIDRAW_MCP_SECRET` (≥32 caracteres); la comparten el servidor y RapidRAW.
- **Puente** (`src-tauri/src/mcp_bridge.rs`, `src/hooks/useMcpBridge.ts`): valida rutas relativas a `RAPIDRAW_MCP_ROOT`, ejecuta las acciones reales del editor y comprueba en disco el resultado de papelera y exportación.
- **Biblioteca**: abrir carpeta, listar, seleccionar, estrellas, marcas, colores, filtros, copiar/pegar, papelera, zoom/comparación.
- **Revelado**: leer/cambiar ajustes con revisión (rechaza revisiones obsoletas), deshacer/rehacer, guardado verificado, previews antes/después y recortes ampliados.
- **Máscaras**: radial, lineal, pincel, y componentes de IA; superposición roja, edición, borrado.
- **Exportación**: a una subcarpeta de la carpeta de trabajo, esperando los eventos de RapidRAW; el original se verifica intacto.

Cómo ejecutarlo en esta estación:

1. Compilar con `RUSTUP_TOOLCHAIN=stable` (el `rust-toolchain.toml` fija 1.98 y Windows bloqueó sus scripts de compilación) y con poca memoria libre (`CARGO_BUILD_JOBS=2`, cerrar el RapidRAW normal): `npx tauri build --debug --no-bundle`.
2. Lanzar el `rapidraw.exe` resultante con `RAPIDRAW_MCP_ROOT` (carpeta de trabajo) y `RAPIDRAW_MCP_SECRET` definidos.
3. Registrar `mcp/target/debug/rapidraw-mcp.exe` como servidor MCP stdio en el cliente, con las mismas dos variables.
4. En `mcp/`, `cargo test --test live smoke -- --ignored --nocapture` repite la prueba integrada; `cargo run --example call -- <herramienta> '<json>'` permite llamadas sueltas (`SAVE_IMAGE=ruta.jpg` guarda la imagen devuelta). Ver la sección «Pruebas» de `mcp/README.md`.

Pendiente o sin verificar: calidad de segmentación de IA con fotos reales (solo se probó con imágenes sintéticas), exportación por lotes grandes y cancelación, pruebas de capacidad de la sección 15, marca `edited` de la lista que no se refresca tras editar, fotos RAW, y ediciones manuales concurrentes con el agente.

## 17. Actualización posterior (2 de noviembre de 2026)

La guía operativa vigente está en `mcp/README.md`. Cambios respecto a la sección 16:

- 35 herramientas; varias carpetas permitidas y rutas absolutas dentro de ellas (`list_folders`).
- Configuración compartida en `%APPDATA%\RapidRAW-MCP\config.json` (la crea `mcp/setup.ps1`); ya no hacen falta variables de entorno. El servidor también funciona con el entorno vaciado.
- Análisis en texto para modelos sin visión (`analyze_photo` y bloque `analysis` en cada preview).
- Esquemas de herramientas normalizados (sin tipos nulos ni propiedades booleanas): OpenCode los rechazaba.
- Probado: RAW (ARW, CR2, DNG), 4 clientes en paralelo sin respuestas cruzadas, protección de rutas, suite completa en vivo. Registrado y conectado en Claude Code y OpenCode; Codex configurado (config válida); DeepSeek Harness configurado (entrada válida en su perfil; no probado dentro de la app).

## 18. Estabilización (2 de noviembre de 2026)

Se investigaron otros conectores (1tuz/rapidraw-mcp sobre la API HTTP propuesta en el PR #1811 de RapidRAW, el fork de sheldonxxxx, darktable, Lightroom Classic, RawTherapee) y se decidió conservar este y estabilizarlo con las ideas que mejor resolvían los mismos problemas. Cambios, con el síntoma que atacan:

- **Registro compartido** (`%APPDATA%\RapidRAW-MCP\bridge.log`): servidor, puente y ventana escriben con el mismo identificador de llamada. Antes un fallo no dejaba rastro. `app.log` conserva la ejecución anterior.
- **`saved` verificado**: el guardado se escribe y se relee (máscaras por id y valores pedidos); `save_problem` da la causa. Antes se confiaba en un temporizador y esperas fijas, y `persist` devolvía `true` sin comprobar.
- **`open_photo` espera al sidecar** (el editor podía mostrar ajustes de caché anteriores). `paste_adjustments` y `reset_adjustments` se confirman por foto (`reset` respondía antes de escribir).
- **Errores de IA reales** en vez de «no se produjo máscara»; `select_dress` deja de probar otros prompts ante un fallo real. `set_adjustments` recorta al rango del editor e informa `clamped`.
- **Puente concurrente** (`mcp/src/bridge_core.rs`, 16 pruebas contra un editor falso): `status`, `list_folders`, `cancel_export`, `job_status` y `cancel_job` responden al instante; el resto se ejecuta de a uno y en orden. Un trabajo que el agente abandonó nunca se pisa con el siguiente; uno cuyo agente se fue antes de su turno se descarta. Medido: un `status` durante una exportación pasó de 6,6 s a 0,0 s.
- **Trabajos largos**: una llamada que pasa de ~45 s devuelve un identificador; `job_status` da progreso, resultados parciales y resultado final; `cancel_job` cancela. Sobreviven a la desconexión del agente. Un trabajo solo se marca atrasado tras un silencio largo, no por duración.
- **Ventana recargada** (F5): quien esperaba recibe `[ui_reloaded]` en vez de agotar el tiempo. **Versión de protocolo** en cada petición (`[version_mismatch]`).
- **`--doctor`**: diagnostica configuración, instalación, procesos, puente y registro, y dice qué hacer.

Descartado tras medirlo: la ventana minimizada no frena el puente; la caché de `open_photo` no se reprodujo con fotos pequeñas (el arreglo se mantiene como protección).

Pendiente o sin verificar: fotos RAW grandes en `open_photo`, lotes de `select_dress` de decenas de fotos de extremo a extremo, y ediciones manuales concurrentes con el agente.
