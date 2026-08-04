//! Launcher del editor Godot — port de `src/heren/v4/godot_launcher.py`.
//!
//! Auto-launch en `session/open`: encuentra el ejecutable Godot, instala el
//! plugin v4 en el proyecto si falta, lo habilita en project.godot, y lanza
//! `godot --editor --path <proj>` con `HEREN_MCP_PORT` (el plugin conecta al
//! WS server por ese puerto). Reutiliza el editor ya abierto (Q3).

use std::path::{Path, PathBuf};
use std::process::Command;

use tracing::info;

/// Rutas Godot conocidas + candidatos (prioridad: env > PATH > dirs).
const GODOT_CANDIDATES: &[&str] = &[
    "Godot_v4.7.1-stable_win64_console.exe",
    "Godot_v4.7.1-stable_win64.exe",
    "Godot_v4.6.1-stable_win64_console.exe",
    "Godot_v4.6.1-stable_win64.exe",
    "Godot_v4.6-stable_win64_console.exe",
    "Godot_v4.6-stable_win64.exe",
];

const GODOT_DIRS: &[&str] = &[
    r"D:\Mis Juegos\Godot",
    r"C:\Program Files\Godot",
    r"C:\Program Files (x86)\Godot",
];

/// Ruta del plugin (source of truth: heren-mcp/addons/heren).
pub fn plugin_source() -> PathBuf {
    // Se pasa por env HEREN_PLUGIN_SOURCE o default conocido.
    std::env::var("HEREN_PLUGIN_SOURCE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            // Fallback: resolver relativo a un par de dirs conocidos.
            let candidates = [
                "D:\\Mis Juegos\\GodotMCP\\heren-mcp\\addons\\heren",
                "D:\\Mis Juegos\\GodotMCP\\heren-mcp\\addons\\heren",
            ];
            candidates
                .iter()
                .map(PathBuf::from)
                .find(|p| p.join("plugin.cfg").exists())
                .unwrap_or_default()
        })
}

/// Resuelve el ejecutable Godot (env GODOT_EXE > GODOT_PATH > PATH > dirs).
pub fn find_godot_executable() -> Option<String> {
    for env in ["GODOT_EXE", "GODOT_PATH"] {
        if let Ok(val) = std::env::var(env) {
            if Path::new(&val).exists() {
                return Some(val);
            }
        }
    }
    // Comprobar en PATH (godot).
    if let Ok(paths) = std::env::var("PATH") {
        for dir in std::env::split_paths(&paths) {
            for cand in GODOT_CANDIDATES {
                let p = dir.join(cand);
                if p.exists() {
                    return Some(p.to_string_lossy().to_string());
                }
            }
        }
    }
    for dir in GODOT_DIRS {
        for cand in GODOT_CANDIDATES {
            let p = Path::new(dir).join(cand);
            if p.exists() {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    None
}

/// Copia addons/heren/ al proyecto si falta o está incompleto.
/// Devuelve (instalado, msg). Verifica TODOS los archivos fuente (no solo
/// plugin.cfg) para detectar instalaciones parciales y re-copiarlas.
pub fn ensure_plugin_installed(project_path: &str) -> (bool, String) {
    let src = plugin_source();
    if !src.join("plugin.cfg").exists() {
        return (false, "plugin source not found".into());
    }
    let dst = Path::new(project_path).join("addons").join("heren");
    if dst.join("plugin.cfg").exists() && source_files_match(&src, &dst) {
        return (false, "already installed".into());
    }
    if let Some(parent) = dst.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if dst.exists() {
        let _ = std::fs::remove_dir_all(&dst);
    }
    match copy_dir_recursive(&src, &dst) {
        Ok(()) => (true, format!("installed from {}", src.display())),
        Err(e) => (false, format!("copy failed: {e}")),
    }
}

/// ¿Todos los archivos .gd de `src` existen en `dst`? (instalación completa)
fn source_files_match(src: &Path, dst: &Path) -> bool {
    fn collect(root: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(root) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    out.extend(collect(&p));
                } else {
                    out.push(p);
                }
            }
        }
        out
    }
    for f in collect(src) {
        let rel = f.strip_prefix(src).unwrap_or(&f);
        if !dst.join(rel).exists() {
            return false;
        }
    }
    true
}

/// Añade [editor_plugins] enabled=PackedStringArray(...) a project.godot.
/// NORMALIZA el formato: si existe una línea vieja `enabled_plugins=["..."]`
/// (formato Godot 3 / manual), la reemplaza por el formato Godot 4 correcto.
/// Sin normalización, Godot ignora el plugin en silencio.
pub fn enable_plugin_in_project(project_path: &str) -> bool {
    let pg = Path::new(project_path).join("project.godot");
    if !pg.exists() {
        return false;
    }
    let text = match std::fs::read_to_string(&pg) {
        Ok(t) => t,
        Err(_) => return false,
    };
    let plugin_line = "enabled=PackedStringArray(\"res://addons/heren/plugin.cfg\")";

    // 1. Si ya está con el formato correcto → no tocar.
    if text.contains(plugin_line) {
        return false;
    }

    // 2. Si hay una línea vieja con "addons/heren/plugin.cfg" pero formato
    //    incorrecto (enabled_plugins=[...]) → reemplazarla.
    let mut new_text = text.clone();
    if new_text.contains("addons/heren/plugin.cfg") {
        let old_lines: Vec<String> = new_text
            .lines()
            .filter(|l| l.contains("addons/heren/plugin.cfg") && !l.contains(plugin_line))
            .map(|l| l.to_string())
            .collect();
        for old in old_lines {
            new_text = new_text.replace(&old, plugin_line);
        }
    } else {
        // 3. No existe ninguna referencia → añadir la sección.
        new_text = if new_text.contains("[editor_plugins]") {
            // Añadir a la sección existente (tras el header).
            new_text.replace(
                "[editor_plugins]",
                &format!("[editor_plugins]\n{plugin_line}"),
            )
        } else {
            format!(
                "{}\n\n[editor_plugins]\n{}\n",
                new_text.trim_end(),
                plugin_line
            )
        };
    }
    std::fs::write(&pg, new_text).is_ok()
}

/// PIDs de procesos Godot editor corriendo para el proyecto (WMI en Windows).
pub fn godot_processes_for(project_path: &str) -> Vec<u32> {
    let proj_norm = normalize_cmd_path(project_path);
    let mut pids = Vec::new();
    #[cfg(windows)]
    {
        let out = Command::new("wmic")
            .args([
                "process",
                "where",
                "Name like '%Godot%'",
                "get",
                "ProcessId,CommandLine",
                "/format:csv",
            ])
            .output();
        if let Ok(out) = out {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines().skip(1) {
                // CSV de wmic: `Node,CommandLine,ProcessId` →
                // parts[0]=Node, parts[1]=CommandLine, parts[2]=ProcessId.
                let parts: Vec<&str> = line.splitn(3, ',').collect();
                if parts.len() < 3 {
                    continue;
                }
                let cmd = parts[1].to_lowercase();
                if !cmd.contains("--editor") && !cmd.contains("--path") {
                    continue;
                }
                if cmd.contains(&proj_norm) {
                    if let Ok(pid) = parts[2].trim().parse::<u32>() {
                        pids.push(pid);
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let out = Command::new("pgrep")
            .args(["-f", &format!("--editor.*{proj_norm}")])
            .output();
        if let Ok(out) = out {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Ok(pid) = line.trim().parse::<u32>() {
                    pids.push(pid);
                }
            }
        }
    }
    pids
}

/// ¿Hay editor Godot corriendo para el proyecto?
pub fn is_editor_running(project_path: &str) -> bool {
    !godot_processes_for(project_path).is_empty()
}

/// Lanza el editor Godot con el plugin para el proyecto.
/// No duplica si ya está corriendo (devuelve (false, "already running")).
///
/// Robusto frente a "editor zombie": `editor_connected` indica si el proceso
/// Godot del proyecto (si existe) está YA conectado al WS. Si hay un proceso
/// pero NO conectado (plugin obsoleto/roto o editor colgado), lo matamos y
/// lanzamos uno nuevo limpio. La conexión se evalúa antes de llamar (async).
pub fn launch_editor(
    project_path: &str,
    port: u16,
    godot_path: Option<&str>,
    editor_connected: bool,
) -> (bool, String) {
    let godot = match godot_path {
        Some(p) if !p.is_empty() => Some(p.to_string()),
        _ => find_godot_executable(),
    };
    let Some(godot) = godot else {
        return (false, "no Godot executable found (set GODOT_EXE)".into());
    };
    if !Path::new(project_path).exists() {
        return (false, format!("project not found: {project_path}"));
    }
    // Siempre sincronizar el plugin al proyecto antes de lanzar, para que el
    // editor cargue handlers ACTUALIZADOS (evita editor zombie con plugin viejo).
    ensure_plugin_installed(project_path);
    enable_plugin_in_project(project_path);
    write_last_project(project_path);

    // Si ya hay proceso Godot del proyecto:
    //  - Si está CONECTADO al WS -> reutilizarlo (no duplicar).
    //  - Si NO está conectado (zombie: plugin roto/obsoleto/editor colgado)
    //    -> matarlo y lanzar limpio.
    if is_editor_running(project_path) {
        if editor_connected {
            info!(
                project_path,
                "editor already running AND connected; reusing"
            );
            return (false, "already running (connected)".into());
        }
        info!(
            project_path,
            "editor running but NOT connected; killing zombie and relaunching"
        );
        close_editor(project_path);
        // dar tiempo a que libere el lock
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }

    info!(godot = %godot, project_path, "launching Godot editor");
    let mut cmd = Command::new(&godot);
    cmd.arg("--editor").arg("--path").arg(project_path);
    cmd.env("HEREN_MCP_PORT", port.to_string());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    match cmd.spawn() {
        Ok(_) => (true, "launched".into()),
        Err(e) => (false, format!("launch failed: {e}")),
    }
}

/// Cierra el editor Godot del proyecto (taskkill).
pub fn close_editor(project_path: &str) -> bool {
    let pids = godot_processes_for(project_path);
    if pids.is_empty() {
        return false;
    }
    for pid in pids {
        #[cfg(windows)]
        {
            let _ = Command::new("taskkill")
                .args(["/F", "/PID", &pid.to_string()])
                .output();
        }
        #[cfg(not(windows))]
        {
            let _ = Command::new("kill").arg("-9").arg(pid.to_string()).output();
        }
    }
    true
}

/// Mata OTROS procesos heren-server.exe (single-instance del WS server).
///
/// OpenCode lanza un heren-server por sesión/chat; si el anterior no se mató,
/// el puerto WS (9099) queda tomado por un proceso huérfano cuyo runtime MCP
/// ya murió. El editor conecta a ESE proceso (handshake nunca completa) y las
/// tools de la sesión nueva ven "no editor connected". Al arrancar matamos los
/// viejos (nunca el actual: se filtra por PID).
#[cfg(windows)]
pub fn kill_previous_servers() {
    let self_pid = std::process::id();
    let out = Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq heren-server.exe", "/FO", "CSV", "/NH"])
        .output();
    if let Ok(out) = out {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            // CSV: "heren-server.exe","PID","Session","Session#","MemUsage"
            let parts: Vec<&str> = line.split(',').collect();
            if parts.len() < 2 {
                continue;
            }
            let pid_str = parts[1].trim_matches('"');
            if let Ok(pid) = pid_str.parse::<u32>() {
                if pid != self_pid {
                    let _ = Command::new("taskkill")
                        .args(["/F", "/PID", &pid.to_string()])
                        .output();
                }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn kill_previous_servers() {
    let self_pid = std::process::id();
    let out = Command::new("pgrep").args(["-f", "heren-server"]).output();
    if let Ok(out) = out {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Ok(pid) = line.trim().parse::<u32>() {
                if pid != self_pid {
                    let _ = Command::new("kill").arg("-9").arg(pid.to_string()).output();
                }
            }
        }
    }
}

/// Ruta del archivo de sesión (.heren/session.json).
pub fn session_file(project_path: &str) -> PathBuf {
    Path::new(project_path).join(".heren").join("session.json")
}

/// Lee last_project (1 clave, ADR-004).
pub fn read_last_project(project_path: &str) -> Option<String> {
    let f = session_file(project_path);
    let text = std::fs::read_to_string(f).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("last_project")
        .and_then(|p| p.as_str())
        .map(|s| s.to_string())
}

/// Escribe last_project (1 clave, ADR-004).
pub fn write_last_project(project_path: &str) {
    let f = session_file(project_path);
    if let Some(parent) = f.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let v = serde_json::json!({ "last_project": normalize_cmd_path(project_path) });
    let _ = std::fs::write(f, serde_json::to_string_pretty(&v).unwrap_or_default());
}

/// Normaliza una ruta para comparar en cmdline (forward slashes, sin trailing).
fn normalize_cmd_path(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// Copia recursiva de un directorio.
fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_cmd_path_slashes_trailing() {
        assert_eq!(normalize_cmd_path(r"D:\proj\"), "d:/proj");
        assert_eq!(normalize_cmd_path("D:/proj"), "d:/proj");
        assert_eq!(
            normalize_cmd_path(r"D:\proj"),
            normalize_cmd_path("D:/proj/")
        );
    }

    /// El CSV real de wmic es `Node,CommandLine,ProcessId`. El parser debe
    /// tomar la CommandLine (parts[1]) y el PID (parts[2]) — no al revés.
    /// Bug 2026-08-04: índices invertidos → godot_processes_for() siempre
    /// vacío → session/open lanzaba un editor duplicado con el original abierto.
    #[test]
    fn wmic_csv_parse_extracts_pid() {
        let line = r#"DESKTOP-C36BCKD,"D:\Mis Juegos\Godot\Godot_v4.7.1-stable_win64.exe" --editor --path "D:/Mis Juegos/project_rat",15884"#;
        let parts: Vec<&str> = line.splitn(3, ',').collect();
        assert_eq!(parts.len(), 3, "debe haber Node,CommandLine,ProcessId");
        let cmd = parts[1].to_lowercase();
        assert!(cmd.contains("--editor"), "CommandLine debe contener --editor");
        assert!(cmd.contains("d:/mis juegos/project_rat"), "CommandLine debe contener el path del proyecto");
        let pid: u32 = parts[2].trim().parse().expect("PID debe parsear a u32");
        assert_eq!(pid, 15884);
    }

    /// Un editor ya abierto para el proyecto debe detectarse (no duplicar).
    #[test]
    fn wmic_csv_editor_detected_for_project() {
        let line = r#"DESKTOP-C36BCKD,"D:\Mis Juegos\Godot\Godot_v4.7.1-stable_win64.exe" --editor --path "D:/Mis Juegos/project_rat",15884"#;
        let proj_norm = normalize_cmd_path(r"D:\Mis Juegos\project_rat");
        let parts: Vec<&str> = line.splitn(3, ',').collect();
        let cmd = parts[1].to_lowercase();
        assert!(cmd.contains(&proj_norm), "cmd {cmd} debe contener {proj_norm}");
    }
}
