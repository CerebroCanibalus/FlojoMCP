import psutil, os

mcps = {
    "DDGS (FastMCP)": "ddgs.exe",
    "Heren-Godot (FastMCP)": "heren.server",
    "Devilsoffice (FastMCP)": "devilsoffice.server",
    "Word MCP (FastMCP)": "word_mcp_server.py",
    "PDF Reader (Node.js)": "pdf-reader-mcp",
}

print("=== ACTUAL (FastMCP/Python/Node MCPs) ===")
table = []
for label, match in mcps.items():
    found = False
    for proc in psutil.process_iter(["pid", "name", "cmdline", "memory_info"]):
        try:
            cmd = " ".join(proc.cmdline())
            if match in cmd or match in proc.name():
                mem = proc.memory_info().rss / 1024 / 1024
                children = proc.children()
                child_mem = sum(c.memory_info().rss for c in children if c.is_running()) / 1024 / 1024
                total = mem + child_mem
                tname = proc.name()
                print(f"  {label:<25}  {mem:>5.1f} MB + {child_mem:>5.1f} MB child = {total:>5.1f} MB total  [{tname}]")
                table.append((label, total))
                found = True
                break
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            pass
    if not found:
        print(f"  {label:<25}  (not running)")

print()
print("=== ESTIMACION FlojoMCP (Rust) ===")
print("  flojo-bench-server real:  4.2 MB RSS (single process)")
print("  hipotetico 2x mas grande: ~8.4 MB RSS")

print()
print("=== COMPARATIVA DIRECTA ===")
print(f"  {'Servidor':<25} {'Actual':>10} {'FlojoMCP':>10} {'Diferencia':>15}")
print(f"  {'-'*62}")
for name, total in table:
    flojo_est = 4.2  # our measured value
    ratio = total / flojo_est
    print(f"  {name:<25} {total:>8.1f} MB {flojo_est:>8.1f} MB {ratio:>4.1f}x menos RAM")
