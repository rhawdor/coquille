#![cfg(windows)]
#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Coquille : l'interface de Windows, en plus leger. Voir LISEZMOI.md.
mod accueil; mod apercu; mod avis; mod barre; mod bureau; mod calcul; mod centre; mod commun; mod coque; mod dessin; mod detour; mod dock; mod ecran; mod fichiers; mod grille; mod lisse;
mod menu; mod plateau; mod poches; mod reglages; mod saisie; mod session; mod systeme; mod wifi;

use commun::menus_sombres;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn compter(h: HWND, l: LPARAM) -> BOOL {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    if pid == std::process::id() && IsWindowVisible(h).as_bool() { *(l.0 as *mut u32) += 1; }
    TRUE
}
/// Clic droit du bureau, puis on reste tant qu'une fenetre ouverte par ce menu (Proprietes…) existe.
fn menu_seul(p: PathBuf) {
    unsafe {
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        if coque::menu_fichiers(&[p.clone()]).as_deref() == Some("rename") {
            if let Some(n) = saisie::demander("Nouveau nom", false).filter(|n| !n.is_empty()) { let _ = coque::executer(&coque::Operation::Renommer(p, n), HWND::default(), false); }
        }
        let mut calme = Instant::now();
        while calme.elapsed() < Duration::from_secs(4) {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
            let mut n = 0u32;
            let _ = EnumWindows(Some(compter), LPARAM(&mut n as *mut _ as isize));
            if n > 0 { calme = Instant::now(); }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}
fn main() {
    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
    menus_sombres();
    let a: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let a_option = |s: &str| a.iter().any(|x| x == s);
    match a.first().and_then(|s| s.to_str()) {
        Some("--garde") => session::garder(a_option("--essai")),
        Some("--session") => session::session(a_option("--demarrage")),
        Some("--fichiers") => fichiers::fenetre(a.get(1).map(PathBuf::from), a_option("--choisir")),
        Some("--reglages") => reglages::fenetre(a.get(1).and_then(|p| p.to_str()).unwrap_or("affichage")),
        Some("--vignettes") => coque::servir_vignettes(a.get(1).and_then(|t| t.to_str()?.parse().ok()).unwrap_or(72)),
        Some("--menu") => if let Some(p) = a.get(1) { menu_seul(p.into()) },
        Some("--installer") => std::process::exit(systeme::installer().is_err() as i32),
        Some("--desinstaller") => systeme::desinstaller(),
        _ => accueil::accueil(),
    }
}
