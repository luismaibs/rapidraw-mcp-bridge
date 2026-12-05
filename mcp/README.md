# RapidRAW MCP

Permite que un agente de IA (Claude Code, Codex, OpenCode…) edite fotos en un RapidRAW abierto, usando el mismo
editor que ves tú: abre carpetas, ajusta, crea máscaras, previsualiza y exporta. Lo que cambias a mano, el agente
lo ve, y al revés. Solo Windows.

```
agente (cliente MCP) → rapidraw-mcp.exe → pipe local autenticado → RapidRAW
```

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

## xmode: el estilo predeterminado

Un estilo es una receta en fases que el agente sigue **foto por foto, mirando cada una**; no pega los mismos
valores en todas. `xmode` viene incluido y es el predeterminado: al decir "edita mis fotos" (o "estilo xmode"),
`plan_task` devuelve estas fases.

1. **Inicio limpio:** resetea la foto y usa siempre **AgX**.
2. **Curvas paramétricas** para la luz del sujeto principal (rostro, personas o producto).
3. **Máscaras radiales y lineales** para una viñeta a medida y un fondo más oscuro; IA solo si hay que seleccionar algo.
4. **Color** con color grading y mezclador de color.
5. **Pasada creativa:** brillos, sombras, calidez, para que toda la sesión se vea como una.

No se usa si pides otro look (una foto de referencia o "cinematográfico").

Gestión de estilos: `list_styles`, `get_style`, `save_style`, `set_default_style`, `delete_style`. Se guardan en
`%APPDATA%\RapidRAW-MCP\styles.json`; puedes crear los tuyos y fijar otro como predeterminado.
