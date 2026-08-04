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

/// Copia addons/heren/ al proyecto si falta. Devuelve (instalado, msg).
pub fn ensure_plugin_installed(project_path: &str) -> (bool, String) {
    let src = plugin_source();
    if !src.join("plugin.cfg").exists() {
        return (false, "plugin source not found".into());
    }
    let dst = Path::new(project_path).join("addons").join("heren");
    if dst.join("plugin.cfg").exists() {
        return (false, "already installed".into());
    }
    if let Some(parent) = dst.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match copy_dir_recursive(&src, &dst) {
        Ok(()) => (true, format!("installed from {}", src.display())),
        Err(e) => (false, format!("copy failed: {e}")),
    }
}

/// Añade [editor_plugins] enabled=... a project.godot.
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
    if text.contains("addons/heren/plugin.cfg") {
        return false;
    }
    let new_text = if text.contains("[editor_plugins]") {
        // Añadir a la sección existente (tras el header).
        text.replace("[editor_plugins]", &format!("[editor_plugins]\n{plugin_line}"))
    } else {
        format!("{}\n\n[editor_plugins]\n{}\n", text.trim_end(), plugin_line)
    };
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
                let parts: Vec<&str> = line.splitn(3, ',').collect();
                if parts.len() < 3 {
                    continue;
                }
                let cmd = parts[2].to_lowercase();
                if !cmd.contains("--editor") && !cmd.contains("--path") {
                    continue;
                }
                if cmd.contains(&proj_norm) {
                    if let Ok(pid) = parts[1].trim().parse::<u32>() {
                        pids.push(pid);
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let out = Command::new("pgrep").args(["-f", &format!("--editor.*{proj_norm}")]).output();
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
pub fn launch_editor(project_path: &str, port: u16, godot_path: Option<&str>) -> (bool, String) {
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
    if is_editor_running(project_path) {
        info!(project_path, "editor already running; reusing");
        return (false, "already running".into());
    }

    ensure_plugin_installed(project_path);
    enable_plugin_in_project(project_path);
    write_last_project(project_path);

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
            let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output();
        }
        #[cfg(not(windows))]
        {
            let _ = Command::new("kill").arg("-9").arg(pid.to_string()).output();
        }
    }
    true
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
    v.get("last_project").and_then(|p| p.as_str()).map(|s| s.to_string())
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
        assert_eq!(normalize_cmd_path(r"D:\proj"), normalize_cmd_path("D:/proj/"));
    }
}