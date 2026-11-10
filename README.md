# FlojoMCP

Build MCP servers in Rust with the same ease as FastMCP — but **10–18× faster** and **12–18× less memory**.

```rust
use flojo_mcp::prelude::*;

#[flojo_mcp(name = "calculator", version = "1.0.0")]
struct Calculator;

#[tool(description = "Add two numbers")]
async fn add(a: f64, b: f64) -> Result<f64, ToolError> {
    Ok(a + b)
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    flojo_run_stdio(Calculator::new()).await
}
```

A single **7 MB** `.exe`. No Python, no Node, no runtime, no dependencies.

---

## Why FlojoMCP

### Performance

| Operation | FlojoMCP | FastMCP | Difference |
|---|---|---|---|
| Tool call (add) | **73 µs** | 803 µs | **11× faster** |
| Resource read | **59 µs** | 873 µs | **15× faster** |
| Prompt get | **54 µs** | 966 µs | **18× faster** |
| Tools list | **78 µs** | 896 µs | **11× faster** |
| Startup | **5 ms** | 324 ms | **62× faster** |

Full benchmarks in [BENCHMARKS.md](./BENCHMARKS.md).

### Memory

| Framework | RAM per server |
|---|---|
| **FlojoMCP** | **4.2 MB** |
| FastMCP (Python) | 52–76 MB |
| MCP SDK (Node) | 115–127 MB |
| Other (JVM, etc.) | 100–300 MB |

The advantage isn't just Rust vs Python — it's that FlojoMCP has **no runtime**. No VM to warm up, no GC to tune, no class loader to initialize. The binary starts in **5 milliseconds**.

### Binary size

FlojoMCP produces a **single 7 MB binary**. No `node_modules`, no `venv`, no `pip install`. Copy the `.exe` to a server and run.

### Developer experience

The API is as straightforward as FastMCP — macros on free functions, no config structs, no builders, no boilerplate:

```rust
#[tool(description = "Get weather")]
async fn weather(city: String, ctx: &Context) -> Result<Weather, ToolError> {
    //                    ^^^^^^^^^^  Optional context with state, session, progress
}
```

But unlike FastMCP, you get **static typing**, **automatic JSON schemas**, **argument validation**, and **transporter-free testing** — all in one crate.

### What nobody else gives you

- **Progress tokens and cancellation** built into `Context` — no manual wrapping.
- **Argument validation against JSON schema** — descriptive errors before the handler runs.
- **Auth and rate limiting** production-ready — HTTP middleware behind a feature flag.
- **Graceful shutdown** — `ctrl_c` and cancellation tokens.
- **FlojoTester** — test without stdio or HTTP, faster than the framework itself.
- **Multi-transport** — the same server runs on stdio (local clients), streamable HTTP (remote), or WebSocket (editor plugins as clients).

### How it compares

| | FlojoMCP | FastMCP | Official SDK (Python/TS) | Raw rmcp |
|---|---|---|---|---|
| Ease of use | ✅ Macros | ✅ Decorators | ❌ Manual | ❌ Manual |
| Performance | ✅ 4.2 MB / 73 µs | ❌ ~60 MB / ~800 µs | ❌ ~60 MB / ~1 ms | ✅ Same |
| No runtime | ✅ Single .exe | ❌ Python | ❌ Python/Node | ✅ Single .exe |
| Testing | ✅ FlojoTester | ❌ needs transport | ❌ needs transport | ❌ Manual |
| Auto schemas | ✅ schemars | ✅ pydantic | ❌ Manual | ❌ Manual |
| Validation | ✅ Built-in | ❌ Manual | ❌ Manual | ❌ Manual |
| Progress | ✅ Context | ✅ Context | ❌ Manual | ❌ Manual |
| Auth / Rate limit | ✅ Built-in | ❌ Manual | ❌ Manual | ❌ Manual |

FlojoMCP doesn't compete with `rmcp` — it's **built on top of `rmcp`**, and you can drop down to the official SDK any time you need more control.

---

## Quick start

### 1. Install Rust

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### 2. Create a server

```bash
cargo install flojo-cli
flojo new my-server
cd my-server
```

Or write it by hand (3 files, ~20 lines).

### 3. Add tools

```rust
#[tool(description = "Search documents")]
async fn search(query: String, limit: Option<usize>) -> Result<Vec<Document>, ToolError> {
    // your logic here
}
```

### 4. Run

```bash
cargo run --release
```

```json
// The MCP client sends:
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"search","arguments":{"query":"rust","limit":10}}}
```

---

## Project status

Roadmap complete. 23 tests. Production-ready for internal use.

| Feature | Status |
|---|---|
| `#[tool]` `#[resource]` `#[prompt]` | ✅ |
| `#[flojo_mcp]` with public context | ✅ |
| Stdio transport | ✅ NDJSON (rmcp native) |
| Streamable HTTP transport | ✅ |
| WebSocket transport (`ws-server`) | ✅ |
| `FlojoTester` (transporter-free testing) | ✅ |
| `flojo-cli` (new, run, mcpize) | ✅ |
| Observability (tracing) | ✅ |
| Persistent sessions (flojo-session) | ✅ |
| Argument validation vs JSON schema | ✅ |
| Progress tokens and cancellation | ✅ |
| Graceful shutdown + health endpoint | ✅ |
| Auth (Bearer token) + Rate limiting | ✅ |
| Benchmarks vs FastMCP | ✅ |

---

## Shared context

Every handler automatically receives a `Context` with:

- **`state()`** — in-memory `HashMap`, shared across all handlers.
- **`typed::<T>()`** — the server's own state, shared by type (see below).
- **`session()`** — JSON persistence on disk (opt-in via `session` feature).
- **`request_info()`** — current request metadata.
- **`is_cancelled()`** / **`report_progress()`** — progress and cancellation.

```rust
#[tool(description = "Track page views")]
async fn page_view(ctx: &Context, page: String) -> Result<i64, ToolError> {
    let views: i64 = ctx.state().get("views").await?.unwrap_or(0);
    ctx.state().set("views", views + 1).await?;
    Ok(views + 1)
}
```

### The server's own state

Tools are free functions, so they cannot see the server instance. When a server owns domain
state — a scene, a database handle, a renderer — the `Context` carries it **by type**:

```rust
#[flojo_mcp(name = "my-server", version = "1.0.0")]
struct MyServer {
    scene: SceneHandle,          // the server may have fields
}

#[tool(description = "Move an element")]
async fn move_element(ctx: &Context, element: String) -> Result<String, ToolError> {
    let scene = ctx.typed::<SceneHandle>()
        .ok_or_else(|| ToolError::internal("the server did not publish its state"))?;
    // ...
}
```

`#[flojo_mcp]` publishes every field of the server to the context under its own type when it
is built, so `ctx.typed::<T>()` finds it. The JSON `State` remains the right choice for what
has to be persisted or inspected; the typed slot is for what should not round trip through
JSON on every call.

For persistence:

```rust
let mut server = MyServer::new();
server.context = server.context
    .with_session(Session::load("data/session.json").await?);
```

---

## Testing

Use `FlojoTester` without starting a transport:

```rust
#[tokio::test]
async fn test_add() {
    let tester = FlojoTester::new(Calculator::new());
    let result: i32 = tester
        .call_typed("add", json!({"a": 2, "b": 3}))
        .await
        .unwrap();
    assert_eq!(result, 5);
}
```

---

## Build & deploy

```bash
# Build (Windows with VS Build Tools)
build.bat

# Production: single binary
cargo build --release
scp target/release/my-server user@host:~
./my-server
```

No containers, no env vars, no orchestration layer.

---

## Project structure

```
crates/
  flojo-mcp/     runtime, errors, macros, testing, observability
  flojo-macros/  proc-macros (#[tool], #[resource], #[flojo_mcp])
  flojo-cli/     CLI for scaffolding and deploy
  flojo-session/ opt-in JSON persistence
examples/
  calculator/    ~30 lines, working server
```

---

## Stack

- **`rmcp`** 1.x — official Rust MCP SDK.
- **`tokio`** — async runtime.
- **`serde` + `schemars`** — serialization and automatic schemas.
- **`inventory`** — capability registration at link time.
- **`axum`** — HTTP (feature `http`).
- **`tracing`** — observability.
- **`jsonschema`** — argument validation.

---

## FAQ

**Is this yet another MCP SDK?**

No. FlojoMCP is an ergonomic layer on top of `rmcp` (the official Rust MCP SDK). It doesn't reinvent the protocol. If you need something FlojoMCP doesn't expose, use `rmcp` directly.

**Why Rust instead of Python?**

If your MCP server does I/O (calls APIs, reads files, queries databases), the language doesn't matter. But if it does computation (processes data, transforms, analyzes), every microsecond counts.

Also, deploying a 7 MB `.exe` is simpler than maintaining a venv in production.

**But FastMCP has more features…**

FastMCP is a mature project with an excellent ecosystem. FlojoMCP covers the same basic feature space (tools, resources, prompts, context, progress) and adds what FastMCP leaves to the user (validation, auth, rate limiting, graceful shutdown).

**Does it support HTTP?**

Yes. `flojo_run_http(MyServer::new, "0.0.0.0:8080")` with the `http` feature. Includes a health endpoint and middleware for auth + rate limiting.

**Does it support WebSocket?**

Yes. `flojo_run_ws(MyServer::new, "127.0.0.1:9099")` with the `ws-server` feature. Designed for the "plugin as client" pattern: an editor plugin (Godot, Unity, Blender) connects back to the MCP server over a local WebSocket. Accepts multiple concurrent connections, one server instance per connection, graceful shutdown via `flojo_run_ws_with_shutdown`.

**How do sessions work?**

Sessions are opt-in via the `session` feature. They load from a JSON file when the server starts and persist to disk. No external database or configuration needed. It's one session per server, not per client — the `Context` injects it into every handler.

For per-client persistence you'd need an external solution (Redis, SQLite). FlojoMCP gives you in-memory state (`State`) for that; you can combine it with your own storage layer.

---

## License

MIT or Apache 2.0.

多謝垂注
⠀⣏⡱ ⣏⡉ ⣏⡱ ⡇ ⣎⣱   ⡷⢾ ⢇⡸
⠀⠧⠜ ⠧⠤ ⠇⠱ ⠇ ⠇⠸   ⠇⠸ ⠇⠸
https://ko-fi.com/general_beria
```
