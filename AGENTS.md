# AGENTS.md — FlojoMCP

Guía para agentes que trabajen en este proyecto.

## Convenciones del proyecto

- **Lenguaje**: Rust 2024, edition 2024, rust-version 1.85.
- **Build en Windows**: usar siempre `build.bat` en la raíz. Configura automáticamente VsDevCmd de Visual Studio Build Tools.
- **Build scripts**: mantener `build.bat` con salida ASCII-only (sin acentos, sin `chcp 65001`). El script debe:
  1. Matar cualquier `.exe` en ejecución antes de compilar (`taskkill /F /IM <name>.exe`) para evitar bloqueos por archivo en uso.
  2. Configurar el entorno de VS BuildTools (`VsDevCmd.bat -arch=x64`).
  3. Ejecutar `cargo build --release` y luego `cargo test`.
  4. Verificar `Cargo.toml` antes de compilar.
  Esto evita errores de parsing del shell y rebuilds fallidos por binario bloqueado.
- **Otros scripts útiles**:
  - `build.bat` — release (default + feature `http`) + tests + verifica ejemplo calculator.
  - `test.bat` — tests rápidos de `flojo-mcp`.
  - `check.bat` — `cargo fmt --check` + `clippy -D warnings`.
  - `fmt.bat` — `cargo fmt`.
- **Calidad**: antes de terminar cualquier cambio, ejecutar `build.bat` y `check.bat`.
- **No usar `cargo run -p calculator` directamente sin stdin MCP**: el servidor stdio espera el handshake `initialize`. Para probarlo, usar un cliente MCP real (Claude Desktop, Inspector, etc.).

## Arquitectura

FlojoMCP es una capa ergonómica sobre `rmcp` (SDK oficial Rust MCP).

```
crates/
  flojo-mcp/     runtime, errores, registro, FlojoTester, tracing
  flojo-macros/  proc-macros
  flojo-cli/     CLI
  flojo-session/ persistencia opt-in en disco
examples/
  calculator/    ejemplo mínimo (stdio)
  echo_ws/       ejemplo WebSocket (ws-server)
```

### Transportes

| Transporte | Feature | Función | Cómo |
|------------|---------|---------|------|
| stdio | default | MCP sobre stdin/stdout (NDJSON) | `flojo_run_stdio(server)` |
| stdio Content-Length | default | MCP stdio con framing LSP (LSP-style) | `flojo_run_stdio_cl(server)` |
| HTTP streamable | `http` | MCP sobre HTTP (axum) | `flojo_run_http(factory, addr)` |
| **WebSocket** | `ws-server` | MCP sobre WS local (plugin=cliente) | `flojo_run_ws(factory, addr)` |

**⚠️ Framing real de OpenCode = NDJSON.** El transporte stdio estándar
(`flojo_run_stdio`) usa NDJSON (JSON por línea terminado en `\n`), que es lo que
OpenCode 1.18 envía/espera. **NO uses `flojo_run_stdio_cl` para OpenCode** — el
transporte Content-Length (`flojo-mcp/src/transport_cl.rs`) solo sirve para
clientes LSP-style (lenguaje/protocolo LSP) y haría timeout con OpenCode
(se queda buscando `\r\n\r\n` que nunca llega). Verificado con un stdin-spy:
OpenCode envía `{"method":"initialize",...}\n` sin header Content-Length.

`ws-server` usa `tokio-tungstenite` + `SinkStreamTransport` de rmcp. El adaptador
`WsSink`/`WsStream` convierte `JsonRpcMessage` ↔ `Message::Text`. Frames JSON-RPC
inválidos cierran la conexión (el `Transport` de rmcp no admite errores en el stream).

### Helpers de resultado

| Helper | Qué hace |
|--------|----------|
| `image_content(data, mime)` | `CallToolResult` con bloque imagen base64 |
| `text_content(text)` | `CallToolResult` con bloque texto |
| `content_result(blocks)` | `CallToolResult` multi-bloque |

### Tipos semánticos con schemas descriptivos

`crates/flojo-mcp/src/types.rs`:

**Problema resuelto**: `Option<serde_json::Value>` genera schema vacío `{}` sin descripción.
Los clientes MCP (OpenCode, APIs de modelos) no pueden validar ni guiar al usuario sobre
qué tipo de datos espera el parámetro.

**Solución**: Tipos wrapper con `#[schemars(description = "...")]` que generan schemas
descriptivos automáticos. Todos están en el `prelude`.

| Tipo | Descripción | Uso |
|------|-------------|-----|
| `GodotVariant` | Cualquier valor (dict, array, string, number, bool, Vector2/3, Color, Transform, etc.) | Parámetros que aceptan múltiples tipos |
| `GodotDict` | Dictionary `{key: value}` donde key es string | Propiedades de nodos, configuraciones |
| `GodotArray` | Lista ordenada de valores Variant | Listas de nodos, coordenadas múltiples |
| `Vector2` | Vector 2D (x, y) | Posiciones, tamaños, velocidades 2D |
| `Vector3` | Vector 3D (x, y, z) | Posiciones, tamaños, velocidades 3D |
| `Vector2i` | Vector 2D entero | Coordenadas de tile, índices de grid |
| `Vector3i` | Vector 3D entero | Coordenadas de voxel, índices de grid 3D |
| `Color` | RGBA [0, 1] | Colores de nodos, materiales, shaders |
| `Rect2` | Rectángulo 2D (position, size) | Bounding boxes, áreas, regiones |
| `Rect2i` | Rectángulo 2D entero | Regiones de textura, tilemaps |
| `Transform2D` | Matriz 3x2 (origin, x_axis, y_axis) | Transformación 2D |
| `Transform3D` | Matriz 4x3 (origin, basis) | Transformación 3D |
| `Basis` | Tres vectores (x, y, z) | Rotación + escala 3D |
| `Quaternion` | (x, y, z, w) donde w es escalar | Rotaciones 3D sin gimbal lock |
| `Plane` | Normal + distancia | Colisiones, raycast, geometría |
| `AABB` | Position + size | Bounding box 3D alineada a ejes |

**Ejemplo de uso**:

```rust
use flojo_mcp::prelude::*;
use flojo_mcp::types::{GodotDict, Vector2};

#[tool(description = "Add a node")]
async fn node_add(
    node_type: String,
    properties: Option<GodotDict>,  // schema: "Dictionary: {key: value} pairs..."
    position: Option<Vector2>,      // schema: "2D vector (x, y) for positions..."
) -> Result<serde_json::Value, ToolError> {
    // ...
    Ok(serde_json::json!({"ok": true}))
}
```

**Conversión**: Todos los tipos implementan `From<T>` y `Into<T>` para interoperar
con `serde_json::Value`, `HashMap`, `Vec`, etc.

**Tests**: 8 tests unitarios verifican que cada tipo genera schema con `description`
apropiada. Ejecutar: `cargo test --package flojo-mcp --lib types`.

### Paginación y truncación

`crates/flojo-mcp/src/pagination.rs`:
- `truncate_json(value, max_bytes)` — recorta JSON a un presupuesto de bytes
- `PageableResult<T>` / `PageInfo` — envelope paginado auto-descriptivo
- `summarize_tree(root, depth, children)` — árbol ASCII compacto
- `truncate_string(s, max)` — recorte de strings

### Sesiones multi-proyecto

`crates/flojo-mcp/src/session_manager.rs` (feature `session`):
- `SessionManager` — cache de `Session` por project_path, carga perezosa
- `session_path(project, file)` → `<project>/.heren/session.json`
- `save_all()` / `evict(path)` — persistencia y limpieza de cache

### Hooks y tokens

`crates/flojo-mcp/src/hooks.rs`:
- `ToolHooks` — pre/post hooks por tool call (abortables en pre)
- `estimate_tokens(&Value)` / `tokens_estimate(&T)` — ~4 chars/token
- Integrado en `call_tool_core`; expuesto en `Context::hooks()`

### Cómo añadir una capability

1. Definir macro en `flojo-macros/src/` si aplica.
2. Añadir registro/handlers en `flojo-mcp/src/`.
3. Actualizar `flojo-mcp/src/server.rs` para exponer la capability.
4. Actualizar `#[flojo_mcp]` en `flojo-macros/src/lib.rs` si necesita métodos de `ServerHandler`.
5. Añadir tests en `flojo-mcp/src/lib.rs` o archivo nuevo.
6. Actualizar `README.md` y `DESIGN.md`.

### Cómo añadir un transporte

1. Añadir feature en `flojo-mcp/Cargo.toml` con las deps necesarias (ej. `http = ["dep:axum", "rmcp/transport-streamable-http-server"]`).
2. Implementar `flojo_run_<transport>` en `flojo-mcp/src/runtime.rs` bajo `#[cfg(feature = "...")]`.
3. Reexportar en `flojo-mcp/src/lib.rs` y `prelude`.
4. Añadir build del feature a `build.bat`.
5. Documentar en `DESIGN.md`.

### Cómo añadir/modificar un subcomando del CLI

1. Editar `crates/flojo-cli/src/main.rs`:
   - Añadir variantes a `Commands`.
   - Definir struct de args con `clap::Parser`.
   - Implementar `cmd_<subcommand>`.
2. Si el comando genera archivos, mantener nombres consistentes y usar el `[package].name` de `Cargo.toml` cuando sea necesario.
3. Actualizar `README.md` y `DESIGN.md` con ejemplos.
4. Ejecutar `build.bat` y `check.bat`.

### Patrones importantes

- `#[tool]`, `#[resource]`, `#[prompt]` generan structs internos, implementan sus traits `Flojo*`, y registran en `inventory`.
- `#[flojo_mcp]` implementa `rmcp::ServerHandler` para el struct del servidor y genera un campo público `context: Context`.
- Los macros resuelven el crate path vía `proc-macro-crate` (`crate` en tests, `flojo_mcp` en dependientes).
- `rmcp` usa RPITIT (`impl Future + MaybeSendFuture`); no usar `async_trait` en el impl de `ServerHandler`.
- `Context` se inyecta en handlers vía parámetro `ctx: &Context`; contiene `State` en memoria, estado **tipado** (`ctx.typed::<T>()`), `Session` opcional y `RequestInfo`.
- `#[flojo_mcp]` acepta structs con campos: el servidor puede tener estado propio, y cada campo se publica en el `Context` bajo su tipo, de modo que las tools lo alcancen con `ctx.typed::<T>()`. Los structs de tupla no están soportados.

## Dependencias reexportadas

`flojo-mcp` reexporta: `rmcp`, `serde`, `serde_json`, `schemars`, `inventory`, `async_trait`. El usuario final no necesita añadirlos manualmente.

## Roadmap

- [x] CLI `flojo new` / `flojo run` / `flojo mcpize`
- [x] Macro `#[resource]`
- [x] Macro `#[prompt]`
- [x] Transporte HTTP streamable
- [x] Transporte WebSocket (`ws-server`)
- [x] Testing helpers (`FlojoTester`)
- [x] Observabilidad (`tracing`)
- [x] Persistencia opt-in (`flojo-session`)
- [x] Sesiones multi-proyecto (`SessionManager`)
- [x] Contexto compartido inyectado (`Context`, `State`, `Session`)
- [x] Helpers de contenido (`image_content`, `text_content`)
- [x] Truncación/paginación (`truncate_json`, `PageableResult`, `summarize_tree`)
- [x] Hooks de tool call + estimación de tokens (`ToolHooks`, `estimate_tokens`)
- [x] Tipos semánticos con schemas descriptivos (`GodotVariant`, `Vector2`, `Color`, etc.)
- [ ] Benchmarks comparativos con FastMCP
- [ ] Validación de argumentos contra schema JSON
- [ ] Progress / cancellation en tool calls

## Testing con FlojoTester

Para tests sin levantar transporte, usa `FlojoTester`:

```rust
#[cfg(test)]
mod tests {
    use flojo_mcp::prelude::*;
    use serde_json::json;

    #[tokio::test]
    async fn test_add() {
        let tester = FlojoTester::new(Calculator::new());
        let result: i32 = tester
            .call_typed("add", json!({"a": 2, "b": 3}))
            .await
            .unwrap();
        assert_eq!(result, 5);
    }
}
```

Métodos principales: `list_tools`, `call`, `call_typed`, `list_resources`, `read_resource`, `list_prompts`, `get_prompt`, `get_prompt_text`, `with_context`.

Para probar estado compartido:

```rust
#[tool(description = "Increment shared counter")]
async fn increment(ctx: &Context, amount: i32) -> Result<i32, ToolError> {
    let current: i32 = ctx.state().get("counter").await?.unwrap_or(0);
    ctx.state().set("counter", current + amount).await?;
    Ok(current + amount)
}
```

## Sesiones persistentes

Activa el feature `session` de `flojo-mcp`:

```rust
use flojo_mcp::prelude::*;

#[tokio::main]
async fn main() {
    let mut server = CounterServer::new();
    server.context = server
        .context
        .with_session(Session::load("data/session.json").await.unwrap());
    flojo_run_stdio(server).await.unwrap();
}
```

`Session::load`, `set`, `get`, `remove`, `save`. Es `Clone` y thread-safe.

## Publicación en crates.io

Los crates se publican **en este orden**, porque cada uno depende de los anteriores y
crates.io exige que la dependencia ya exista:

```
1. flojo-macros     (no depende de nada del proyecto)
2. flojo-session    (no depende de nada del proyecto)
3. flojo-mcp        (depende de flojo-macros y flojo-session)
4. flojo-cli        (depende de flojo-mcp)
```

```powershell
cargo login
cargo publish -p flojo-macros
# esperar a que crates.io indexe el crate (unos minutos)
cargo publish -p flojo-session
# esperar de nuevo
cargo publish -p flojo-mcp
cargo publish -p flojo-cli
```

**Comprobación previa sin subir nada:**

```powershell
cargo publish --dry-run -p flojo-macros
```

Metadatos que ya llevan los crates: `description`, `readme` (el README de la raiz),
`homepage`, `documentation`, `keywords` y `categories`.

Al publicar hay que subir el **número de versión**: `0.1.0` ya está ocupado. La regla es
subir la version del workspace y publicarla; `cargo publish` lo avisa si el número ya existe.

## Workflow de publicación en MCPize

Para preparar un servidor FlojoMCP para MCPize:

```powershell
# 1. Crear proyecto con transporte HTTP
flojo new my-server --http --flojo-path ./crates/flojo-mcp

# 2. Generar Dockerfile y mcpize.yaml
flojo mcpize ./my-server --name "My Server" --description "..."

# 3. Construir imagen
cd my-server
docker build -t my-server .

# 4. Desplegar con MCPize CLI
mcpize deploy
```

Notas:
- El feature `http` de `flojo-mcp` activa `flojo_run_http` y el transporte streamable HTTP.
- `mcpize.yaml` usa `runtime: container` y `startCommand.type: http` con `path: /mcp`.
- El Dockerfile usa multi-stage build con imagen base `rust:1.85-slim-bookworm` y runtime `distroless/cc-debian12`.

## Notas

- El nombre es irónico: "Flojo" porque escribir MCPs debe ser flojo/fácil, no porque el runtime sea lento. Está sobre Rust.
- No inventar benchmarks sin datos. Los benchmarks comparativos reales deben correrse contra FastMCP con workload idéntico.

## Bugs conocidos y lecciones aprendidas

### 🚨 schemars genera `true`/`false` booleanos como schema → OpenCode "Failed to get tools"

**Síntoma**: El server responde `initialize` + `tools/list` correctamente (las tools se listan),
pero OpenCode marca el MCP como `failed` con error **"Failed to get tools"**
(opencode issue #650 "Invalid JSON Schema"). No es un timeout (el server responde en ms).

**Causa raíz**: `schemars` genera el valor booleano `true` como schema para campos de tipo
dinámico `serde_json::Value` (p.ej. `"plan": true`, `"value": true`, `"properties": true`).
Aunque `true`/`false` son schemas válidos en JSON Schema draft-07, OpenCode (y varias APIs
de modelos) los rechazan.

**Fix**: `flojo_mcp::tool::normalize_json_schema(&mut Value)` recorre el schema recursivamente
y reemplaza cualquier booleano en posición de schema por `{}` (schema equivalente, acepta
cualquier valor). Se aplica en `collect_tool_infos()` (un solo punto), así TODAS las tools
se normalizan. Respeto: no toca `additionalProperties: false` (es válido y esperado).

**Regla**: cualquier schema que exponga FlojoMCP a un cliente debe pasar por
`normalize_json_schema`. Nunca devolver booleanos como schemas de tool.

**Diagnóstico usado**: stdin-spy (dumpea bytes crudos del stdin del cliente MCP) + boot-marker
(escribe a archivo al arrancar para confirmar que el cliente ejecuta el binario). Ambos en
`<proyecto>/.temp/`. Sirven para aislar si el problema es framing, handshake o schema.

### ⚠️ OpenCode usa NDJSON, NO Content-Length

El transporte stdio de rmcp usa NDJSON. OpenCode 1.18 envía `{"method":"initialize",...}\n`
(JSON + newline), sin header `Content-Length`. Un transporte Content-Length se quedaría
bloqueado buscando `\r\n\r\n` que nunca llega → timeout. Ver §Transportes.

### ⚠️ Un MCP server no debe escribir a stderr (deadlock del pipe)

Si el server escribe logs de tracing a stderr y el cliente no drena el pipe, se llena
(64KB en Windows) y el server se bloquea → timeout. Un MCP server debe loguear a archivo
(env var) o callar; stderr solo para errores críticos y escasos.

### ⚠️ `Option<serde_json::Value>` genera schema vacío `{}`

**Problema**: `schemars` genera schema `{}` para `serde_json::Value` porque puede ser
cualquier cosa (string, number, bool, array, object, null). Esto resulta en propiedades
sin `type` ni `description` en el schema JSON, lo que impide que los clientes MCP
(OpenCode, APIs de modelos) validen o guíen al usuario.

**Solución**: Usar tipos semánticos de `flojo_mcp::types`:
- `GodotVariant` en lugar de `serde_json::Value` → schema con descripción "Godot Variant: any value..."
- `GodotDict` en lugar de `HashMap<String, Value>` → schema con descripción "Dictionary: {key: value} pairs..."
- `Vector2`, `Vector3`, `Color`, etc. → schemas descriptivos automáticos

**Regla**: Para parámetros de tools que aceptan datos dinámicos, usar los tipos semánticos
del prelude en lugar de `serde_json::Value` directo. Ver §Tipos semánticos con schemas descriptivos.
