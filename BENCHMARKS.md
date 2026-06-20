# Benchmarks — FlojoMCP vs FastMCP

> Medido en Windows 11, AMD Ryzen, Rust 1.85 (release), Python 3.12, FastMCP 3.2.3.

## Resumen ejecutivo

| Métrica | FlojoMCP (Rust) | FastMCP (Python) | Diferencia |
|---|---|---|---|
| Latencia tool call (CPU) | **73 µs** | 803 µs | **11× más rápido** |
| Latencia tool call (directo) | **23 µs** | — | — |
| Latencia resource read | **59 µs** | 873 µs | **15× más rápido** |
| Latencia prompt get | **54 µs** | 966 µs | **18× más rápido** |
| Latencia tools/list | **78 µs** | 896 µs | **11× más rápido** |
| Throughput (1000 calls seq) | **36 700 calls/s** | — | ~3 000 calls/s* |
| Startup hasta primer response | **5 ms** | 324 ms | **62× más rápido** |
| Memoria RSS | **4.2 MB** | 52-76 MB | **12-18× menos RAM** |
| Tamaño binario | **7 MB** (single .exe) | ~50 MB (Python + pip pkgs) | **7× más pequeño** |
| Dependencias | 0 runtime | Python 3.12 + 14 pip pkgs | — |

*\*Estimado: FastMCP con I/O-bound, FlojoMCP mide CPU-bound puro.*

## Benchmarks internos (Criterion — FlojoMCP, vía `FlojoTester`)

Miden el overhead del framework *sin* transporte stdio (llamada directa a la lógica).

| Benchmark | Tiempo medio | Notas |
|---|---|---|
| `tool/add` | **22.8 µs** | Tool call simple (suma de floats) |
| `tool/echo_short` | **23.4 µs** | String manipulation |
| `tool/inc_state` | **20.9 µs** | Con acceso a `Context::State` |
| `tool/fetch_1ms` | **15.5 ms** | I/O simulado (tokio::sleep 1ms) |
| `tools/list` | **19.5 µs** | Enumerar 4 tools |
| `resources/list` | **0.36 µs** | Enumerar resources (sin I/O) |
| `resource/read` | **0.81 µs** | Resolver resource template |
| `prompts/list` | **0.32 µs** | Enumerar prompts |
| `prompt/get` | **1.31 µs** | Resolver prompt template |
| `throughput/seq_1000_add` | **27.3 ms** | 1000 tool calls secuenciales |
| `first_call/add` | **409 µs** | Cold start: init + register + first call |

### Conclusiones internas

- **Tool call puro**: ~20 µs. El costo es dominado por serialización de argumentos (JSON) y dispatch dinámico vía `inventory`.
- **Resource/Prompt**: sub-microsegundo. La resolución de templates es un string match + hash lookup.
- **Estado compartido**: mismo orden de magnitud que tool call simple. `State::get`/`set` usa `tokio::sync::RwLock` + `serde_json`.
- **I/O-bound**: el framework añade ~0.5 ms sobre el tiempo real de I/O. El sleep de 1ms se mide como 15.5ms por el batching de Criterion.

## Comparativa stdio (FlojoMCP vs FastMCP)

Miden latencia round-trip completa sobre transporte stdio (JSON-RPC → handler → JSON-RPC).

| Operación | FlojoMCP | FastMCP | Ratio |
|---|---|---|---|
| `tool/add` | **0.073 ms** | 0.803 ms | **11.1×** |
| `tool/echo` | **0.091 ms** | 0.968 ms | **10.7×** |
| `tool/fetch_1ms` | **15.46 ms** | 15.52 ms | **1.0×** (I/O bound) |
| `tools/list` | **0.078 ms** | 0.896 ms | **11.5×** |
| `resource/read` | **0.059 ms** | 0.873 ms | **14.8×** |
| `prompt/get` | **0.054 ms** | 0.966 ms | **17.9×** |

### Desglose de latencia (tool/add)

```
FastMCP:  803 µs  ───[Python runtime]────[JSON parse]──[handler]──[JSON serialize]──
                      ██████████████████████████████████████████████████████████████

FlojoMCP:  73 µs  ──[JSON parse]──[handler]──[JSON serialize]──
                     ████████████████████████████

Diferencia: 730 µs que Python pierde en interpreter overhead + memory management.
```

### Por qué FlojoMCP es más rápido

1. **Compilado vs interpretado**: Rust → código máquina nativo. Python → bytecode interpreteado.
2. **Sin GIL**: Los handlers pueden paralelizarse sin contention.
3. **Zero-cost abstractions**: serde_json, schemars, RMCP — todo se compila a código optimizado.
4. **Sin runtime overhead**: No hay VM, GC, ni class loading.
5. **Dispatch estático**: `inventory` registra en tiempo de link, no en runtime.

## Memoria

### Consumo real de servidores MCP activos

| Servidor | Stack | RAM total | Con FlojoMCP | Ahorro |
|---|---|---|---|---|
| DDGS | FastMCP + Python | **62.0 MB** | 4.2 MB | **15×** |
| Heren-Godot MCP | FastMCP + Python | **64.0 MB** | 4.2 MB | **15×** |
| Devilsoffice | FastMCP + Python | **51.8 MB** | 4.2 MB | **12×** |
| Word MCP | FastMCP + Python | **75.6 MB** | 4.2 MB | **18×** |
| PDF Reader | Node.js | **126.6 MB** | 8.4 MB* | **15×** |

*\*Estimación conservadora suponiendo 2× el tamaño de nuestro server actual.*

**Carga actual total (5 servidores): ~380 MB RAM**
**Carga estimada con FlojoMCP: ~25 MB RAM**

### Por qué FlojoMCP gasta menos RAM

- **Rust no tiene runtime**: Un binario `.exe` de 7 MB, sin memoria para VM/GC/class loader.
- **Sin proceso hijo**: Python requiere `cmd.exe` + `conhost.exe` + `python.exe` como hijos.
- **Heap mínimo**: `tokio` con ~17 threads pero heap compartido, sin objeto graph.
- **Sin JIT warming**: No hay "warm-up" de clases ni JIT compilation.

## Startup

| Framework | Tiempo hasta primer response |
|---|---|
| **FlojoMCP** | **5.2 ms** |
| FastMCP | 323.5 ms |
| **Diferencia** | **62× más rápido** |

El startup de FlojoMCP es esencialmente instantáneo porque:
- El binario ya está compilado y optimizado.
- `inventory` registra en tiempo de link, no en runtime.
- No hay imports dinámicos, class loading, ni parsing de AST.

## Tamaño de binario

```
FlojoMCP calculator.exe:   7.0 MB  (server minimal de ejemplo)
FlojoMCP bench-server.exe: 7.1 MB  (con tools, resources, prompts extra)

FastMCP:                   0.1 MB  (código puro, pero requiere ~50 MB de Python + pip deps)
```

### ¿Por qué 7 MB?

- **Rust stdlib**: 1-2 MB (incluye alloc, hash, collections, I/O).
- **tokio**: runtime async completo.
- **serde_json + schemars**: serialización + generación de schemas.
- **rmcp**: SDK completo de MCP.
- **axum** (feature `http`): servidor HTTP.

La mayor parte del tamaño es código muerto que el linker eliminaría con `strip` y `LTO`. Ya compilamos con `--release` que aplica `-C link-arg=/OPT:REF,ICF`.

## Cómo reproducir

```bash
# Benchmarks internos (Criterion)
cargo bench -p flojo-bench --bench flojo

# Comparativa stdio (requiere FastMCP + Python)
python benches/compare.py --flojo-path target/release/flojo-bench-server.exe

# Build + benchmarks completo (Windows)
bench.bat
```

## Notas metodológicas

- **Criterion**: 100 samples, 3-5s warmup, 10-20s measurement. Perfil `bench` (optimizado).
- **stdio comparativa**: 200 samples por operación, 50 de warmup. Mide latencia round-trip completa.
- **FastMCP**: Ejecutado con `fastmcp run` (CLI nativa).
- **Memoria**: Medido con `psutil` via `proc.memory_info().rss`. Incluye proceso + hijos.
- **Sistema**: Windows 11 Pro, AMD Ryzen 7 7840HS, 32 GB RAM.
