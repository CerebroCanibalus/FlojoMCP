# FlojoMCP — Diseño Inicial

> Framework de alto nivel en Rust para construir servidores MCP en masa. Rápido por diseño, flojo de escribir.

## Filosofía

FlojoMCP no reemplaza a `rmcp`. Es una capa de ergonomía sobre el SDK oficial de Rust MCP, similar a como FastMCP lo fue para el SDK de Python.

- **Zero-cost abstraction**: la capa ergonómica desaparece en compile-time.
- **Opinionado pero escapable**: puedes caer a `rmcp` en cualquier momento.
- **Binario único**: `cargo build` produce un servidor MCP listo para deploy.
- **MCPs en masa**: diseñado para generar, mantener y desplegar decenas de servidores pequeños.

## Stack base

- `rmcp` (SDK oficial Rust MCP)
- `tokio`
- `serde` + `serde_json`
- `schemars` (schemas automáticos)
- `inventory` (registro global de capabilities)
- `clap` (CLI)
- `tracing` + `opentelemetry` opcional (planificado)

## Estructura del workspace

```
FlojoMCP/
├── Cargo.toml              # workspace
├── DESIGN.md               # este documento
├── README.md               # guía de usuario
├── crates/
│   ├── flojo-mcp/          # core + runtime + FlojoTester
│   ├── flojo-macros/       # proc-macros
│   ├── flojo-cli/          # CLI `flojo`
│   └── flojo-session/      # persistencia opt-in en disco
└── examples/
    └── calculator/         # ejemplo mínimo
```

## API objetivo: el "hello world" de FlojoMCP

```rust
use flojo_mcp::prelude::*;

#[flojo_mcp(name = "calculator", version = "1.0.0")]
struct Calculator;

#[tool(description = "Add two numbers")]
async fn add(a: f64, b: f64) -> Result<f64, ToolError> {
    Ok(a + b)
}

#[tool(description = "Multiply two numbers")]
async fn multiply(a: f64, b: f64) -> Result<f64, ToolError> {
    Ok(a * b)
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    flojo_run_stdio(Calculator::new()).await
}
```

### Con HTTP streamable

```rust
#[tokio::main]
async fn main() -> Result<(), ServerError> {
    let addr = std::env::var("FLOJO_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    flojo_run_http(Calculator::new, &addr).await
}
```

Necesitas activar el feature `http` en `flojo-mcp`.

## Macros principales

### `#[flojo_mcp]`

Atributo sobre un struct vacío que define el servidor:

```rust
#[flojo_mcp(
    name = "weather",
    version = "0.1.0",
    instructions = "Provides weather tools",
)]
struct WeatherServer;
```

Genera:
- Un struct con campo público `context: Context`.
- Constructor `WeatherServer::new()`.
- Implementación de `ServerHandler` de `rmcp`.
- Registro automático de todos los `#[tool]`, `#[resource]`, `#[prompt]` descubiertos en el crate.

El campo `context` permite asociar estado en memoria o sesión persistente al servidor antes de arrancarlo.

### `#[tool]`

```rust
#[tool(
    name = "get_forecast",            // opcional, default: fn name
    description = "Get weather forecast"
)]
async fn get_forecast(
    city: String,
    #[tool_param(description = "ISO date YYYY-MM-DD")]
    date: Option<String>,
) -> Result<Forecast, ToolError> {
    // ...
}
```

Reglas:
- La firma debe ser `async fn(...) -> Result<T, ToolError>`.
- Los argumentos se convierten en schema JSON vía `schemars::JsonSchema`.
- El tipo de retorno `T` debe implementar `Serialize`.
- Soporta argumentos primitivos, structs, enums, `Option`, `Vec`.

### `#[resource]`

```rust
#[resource(
    uri = "weather://current/{city}",
    name = "current_weather",
    mime_type = "application/json"
)]
async fn current_weather(city: String) -> Result<ReadResourceResult, ToolError> {
    // ...
}
```

### `#[prompt]`

```rust
#[prompt(name = "weather_assistant", description = "Weather assistant prompt")]
async fn weather_assistant(city: String) -> Result<Vec<rmcp::model::PromptMessage>, ToolError> {
    Ok(vec![
        user_message(format!("What's the weather in {city}?")),
    ])
}
```

## CLI `flojo`

Comandos implementados:

```bash
# Crear un nuevo MCP desde template
flojo new calculator
flojo new calculator --path ./servers --flojo-path ./crates/flojo-mcp
flojo new calculator --http --flojo-path ./crates/flojo-mcp

# Ejecutar en modo stdio (default)
flojo run

# Generar packaging para MCPize
flojo mcpize ./calculator --name "Calculator" --port 8080
```

Comandos planificados:

```bash
# Compilar y verificar schemas
flojo check

# Ejecutar servidor HTTP
flojo serve --bind 127.0.0.1:3000

# Generar manifiesto MCP para clients
flojo manifest

# Modo desarrollo con hot-reload
flojo dev
```

### Template por defecto

`flojo new <name>` genera:

```
calculator/
├── Cargo.toml
├── src/
│   └── main.rs
├── .github/
│   └── workflows/
│       └── release.yml
└── README.md
```

## Transportes

| Transporte | API | Notas |
|---|---|---|
| stdio | `flojo_run_stdio(server)` | Default, newline-delimited JSON (NDJSON). Compatible con OpenCode, Claude Desktop, Inspector y `rmcp::transport::stdio`. |
| HTTP streamable | `flojo_run_http(server, &addr)` | MCP 2025-03-26 streamable HTTP; requiere feature `http` |

> **Nota sobre stdio:** `rmcp` y clients modernos usan NDJSON. FlojoMCP delega en `rmcp::transport::stdio`; no implementar Content-Length manualmente.

### Troubleshooting stdio con OpenCode

Si funciona con Inspector/Python pero OpenCode dice `server unavailable`:
- Use `"timeout": 5000` (o más).
- `stdout` solo mensajes MCP; logs a `stderr`.
- Evite emojis en descripciones de tools.
- En Windows, `.bat` wrappers no deben escribir a `stdout`.


La elección de transporte no cambia la definición de tools/resources/prompts.

## Módulos y descubrimiento automático

`#[flojo_mcp]` escanea el crate en busca de funciones marcadas. También se puede importar explícitamente:

```rust
mod tools;
mod resources;

#[flojo_mcp(name = "server", version = "1.0.0")]
#[flojo_import(tools, resources)]
struct Server;
```

## Errores

```rust
use flojo_mcp::prelude::*;

#[derive(Debug, thiserror::Error)]
enum WeatherError {
    #[error("city not found: {0}")]
    CityNotFound(String),
    #[error("upstream API failed")]
    Upstream,
}

impl ToolError for WeatherError {
    fn to_mcp_error(&self) -> rmcp::model::ErrorData {
        match self {
            WeatherError::CityNotFound(c) => ErrorData::new(
                ErrorCode::INVALID_PARAMS,
                format!("City not found: {c}"),
                None,
            ),
            WeatherError::Upstream => ErrorData::new(
                ErrorCode::INTERNAL_ERROR,
                "Weather service unavailable",
                None,
            ),
        }
    }
}
```

O usar el error genérico `ToolError` para casos simples:

```rust
#[tool]
async fn divide(a: f64, b: f64) -> Result<f64, ToolError> {
    if b == 0.0 {
        return Err(ToolError::invalid_params("division by zero"));
    }
    Ok(a / b)
}
```

## Testing

`FlojoTester` permite probar tools, resources y prompts sin levantar stdio/HTTP. Usa los handlers internos del servidor, por lo que los tests son rápidos y no requieren transporte.

```rust
#[cfg(test)]
mod tests {
    use flojo_mcp::prelude::*;
    use serde_json::json;

    #[flojo_mcp(name = "calculator", version = "1.0.0")]
    struct Calculator;

    #[tool(description = "Add two numbers")]
    async fn add(a: i32, b: i32) -> Result<i32, ToolError> {
        Ok(a + b)
    }

    #[tool(description = "Increment shared counter")]
    async fn increment(ctx: &Context, amount: i32) -> Result<i32, ToolError> {
        let current: i32 = ctx.state().get("counter").await?.unwrap_or(0);
        ctx.state().set("counter", current + amount).await?;
        Ok(current + amount)
    }

    #[tokio::test]
    async fn test_add() {
        let tester = FlojoTester::new(Calculator::new());
        let result: i32 = tester
            .call_typed("add", json!({"a": 2, "b": 3}))
            .await
            .unwrap();
        assert_eq!(result, 5);
    }

    #[tokio::test]
    async fn test_context_state() {
        let tester = FlojoTester::new(Calculator::new());
        assert_eq!(tester.call_typed::<i32>("increment", json!({"amount": 1})).await.unwrap(), 1);
        assert_eq!(tester.call_typed::<i32>("increment", json!({"amount": 2})).await.unwrap(), 3);
    }
}
```

Métodos disponibles:

- `list_tools()` / `list_resources()` / `list_resource_templates()` / `list_prompts()`
- `call(name, args)` → `serde_json::Value`
- `call_typed::<T>(name, args)` → `T`
- `read_resource(uri)` → `String`
- `get_prompt(name, args)` → `GetPromptResult`
- `get_prompt_text(name, args)` → `Vec<(PromptMessageRole, String)>`
- `with_context(server, context)` para proveer un `Context` personalizado.

Limitaciones:
- No prueba serialización JSON-RPC ni transporte.
- `call` espera que el tool devuelva contenido de texto JSON o `structured_content`.

## Observabilidad

`flojo-mcp` emite spans y eventos con `tracing`:

- `flojo.tool.call` — llamada a un tool (incluye `tool.name`).
- `flojo.resource.read` — lectura de recurso (incluye `resource.uri`).
- `flojo.prompt.get` — obtención de prompt (incluye `prompt.name`).
- `flojo.runtime.stdio` / `flojo.runtime.http` — inicio del servidor.

Para ver logs en el ejecutable:

```rust
#[tokio::main]
async fn main() -> Result<(), ServerError> {
    tracing_subscriber::fmt::init();
    flojo_run_stdio(Calculator).await
}
```

`tracing` es una dependencia normal de `flojo-mcp`; sin subscriber activo el overhead es mínimo.

## Contexto compartido y sesiones persistentes

`flojo-mcp` expone un `Context` que se inyecta automáticamente en handlers que declaren un parámetro `ctx: &Context` (o `ctx: Context`). El contexto contiene:

- `state: State` — almacenamiento en memoria compartido por todo el servidor.
- `session: Option<Session>` — persistencia JSON en disco (requiere feature `session`).
- `request: RequestInfo` — metadatos de la request (progress tokens, etc.).

```rust
#[tool(description = "Increment a shared counter")]
async fn increment(ctx: &Context, amount: i32) -> Result<i32, ToolError> {
    let current: i32 = ctx.state().get("counter").await?.unwrap_or(0);
    ctx.state().set("counter", current + amount).await?;
    Ok(current + amount)
}
```

El crate `flojo-session` proporciona almacenamiento JSON en disco. Se activa con el feature `session` de `flojo-mcp`:

```toml
[dependencies]
flojo-mcp = { path = "../crates/flojo-mcp", features = ["session"] }
```

```rust
use flojo_mcp::prelude::*;

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    let mut server = Calculator::new();
    server.context = server
        .context
        .with_session(Session::load("data/session.json").await.unwrap());
    flojo_run_stdio(server).await
}
```

API básica de `Session`:

```rust
let session = Session::load("data/session.json").await?;
session.set("counter", 42).await?;
let counter: i32 = session.get("counter").await?.unwrap_or(0);
session.save().await?;
```

`Session` es `Clone` y seguro para usar desde múltiples tareas. Al asignarla al `context` del servidor, todos los tools/resources/prompts la reciben automáticamente.

## Decisiones técnicas implementadas

- **Registro de tools/resources/prompts**: se usa `inventory` para que las macros auto-registren capabilities en runtime sin listas manuales.
- **Paths de macros**: se usa `proc-macro-crate` para generar `crate::` o `flojo_mcp::` según el crate que use la macro, permitiendo tests internos.
- **No `async_trait`**: `rmcp` 1.7 usa RPITIT (`impl Future`), por lo que `#[flojo_mcp]` genera métodos que devuelven `impl Future + MaybeSendFuture`.
- **Reexportación de deps**: `serde`, `serde_json`, `schemars`, `rmcp`, `inventory` y `async_trait` se reexportan para que el usuario no necesite añadirlos manualmente.
- **Resources y prompts**: se registran con `inventory` de la misma forma que los tools y se exponen automáticamente si existen.
- **Capacidades del servidor**: `#[flojo_mcp]` habilita tools siempre; resources solo si hay al menos un `#[resource]` registrado.
- **Testing sin transporte**: los handlers delegan en funciones core sin `RequestContext`, permitiendo que `FlojoTester` los invoque directamente.
- **Observabilidad**: `tracing` integrado directamente; los spans incluyen nombres de tool/resource/prompt y URIs.
- **Persistencia**: `flojo-session` es opt-in via feature `session`; almacena JSON en disco con `tokio::fs`.
- **Contexto compartido**: `Context` se inyecta en handlers vía parámetro `ctx: &Context`; contiene `State` en memoria, `Session` opcional y `RequestInfo`.

## Plan de implementación

### Milestone 1 — Core mínimo (COMPLETADO)
- [x] Workspace Cargo con 3 crates.
- [x] Macro `#[tool]` para funciones `async fn -> Result<T, ToolError>`.
- [x] Macro `#[flojo_mcp]` que genere `ServerHandler`.
- [x] Transporte stdio funcional.
- [x] Ejemplo `calculator` ejecutable.
- [x] Tests unitarios básicos.

### Milestone 2 — Ergonomía (COMPLETADO)
- [x] Macro `#[resource]`.
- [x] Macro `#[prompt]`.
- [x] CLI `flojo new` y `flojo run`.
- [x] Templates de proyecto básicos.
- [x] Descubrimiento automático de tools/resources/prompts vía `inventory`.

### Milestone 3 — Producción (COMPLETADO)
- [x] Transporte HTTP streamable.
- [x] Testing helpers (`FlojoTester`).
- [x] Packaging para MCPize (`flojo mcpize`).
- [x] Observabilidad con `tracing`.
- [x] Persistencia opt-in con `flojo-session`.

### Milestone 4 — Escalabilidad (COMPLETADO)
- [x] Benchmarks comparativos con FastMCP.
- [x] Validación de argumentos contra schema JSON.
- [x] Progress tokens y cancellation.
- [x] Auth (Bearer token) y rate limiting.
- [x] Graceful shutdown y health endpoint.
- [x] Documentación actualizada (README, BENCHMARKS).

## Preguntas abiertas

1. ~~¿Soportamos `#[tool]` en métodos de impl además de funciones libres?~~ Las funciones libres cubren el caso de uso y son más simples.
2. ~~¿Incluimos un registro dinámico de tools en runtime?~~ `inventory` es suficiente y no añade overhead.
3. ~~¿Soportamos autenticación en el transporte HTTP de forma nativa?~~ Sí, middleware Bearer token (feature `rate-limit`).
4. ~~¿Generamos client SDKs a partir de la definición del servidor?~~ Fuera de scope. MCP es el SDK universal.
5. ~~¿Añadimos validación de argumentos contra el schema JSON generado?~~ Sí, con `jsonschema` antes de invocar el handler.
6. ~~¿Soportamos progress tokens y cancellation en tool calls largos?~~ Sí, integrado en `Context`.
7. ¿Deberíamos exponer un sistema de plugins o middlewares para el pipeline de tool calls? Posible extensión futura.
