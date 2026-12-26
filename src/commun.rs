//! Petits outils partages : texte, registre, fenetres, lancement de programmes.
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn large(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
pub fn etroit(t: &[u16]) -> String {
    let fin = t.iter().position(|c| *c == 0).unwrap_or(t.len());
    String::from_utf16_lossy(&t[..fin])
}
pub fn ptr(t: &[u16]) -> PCWSTR {
    PCWSTR(t.as_ptr())
}
pub fn moi() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

/// Ouvre un fichier, un dossier, un programme ou une adresse.
pub fn ouvrir(fichier: impl AsRef<OsStr>, args: &str) -> bool {
    if let Some(v) = crate::detour::traduire(std::path::Path::new(fichier.as_ref()), args) { v.aller(); return true; }
    let (f, a) = (large(fichier), large(args));
    let r = unsafe { ShellExecuteW(None, PCWSTR::null(), ptr(&f), ptr(&a), PCWSTR::null(), SW_SHOWNORMAL) };
    r.0 as isize > 32
}
/// Lance une autre fonction de Coquille dans son propre processus.
pub fn ouvrir_moi(args: &[&OsStr]) {
    let _ = std::process::Command::new(moi()).args(args).spawn();
}
pub fn ouvrir_dossier(chemin: &OsStr) {
    ouvrir_moi(&[OsStr::new("--fichiers"), chemin]);
}

// ---- registre ----
pub fn reg_lire(racine: HKEY, cle: &str, nom: &str) -> Option<String> {
    let (c, n) = (large(cle), large(nom));
    let mut t = vec![0u16; 4096];
    let mut o = (t.len() * 2) as u32;
    let r = unsafe { RegGetValueW(racine, ptr(&c), ptr(&n), RRF_RT_REG_SZ, None, Some(t.as_mut_ptr() as *mut c_void), Some(&mut o)) };
    (r == ERROR_SUCCESS).then(|| etroit(&t))
}
pub fn reg_octets(racine: HKEY, cle: &str, nom: &str) -> Option<Vec<u8>> {
    let (c, n) = (large(cle), large(nom));
    let mut t = vec![0u8; 256];
    let mut o = t.len() as u32;
    let r = unsafe { RegGetValueW(racine, ptr(&c), ptr(&n), RRF_RT_REG_BINARY, None, Some(t.as_mut_ptr() as *mut c_void), Some(&mut o)) };
    (r == ERROR_SUCCESS).then(|| { t.truncate(o as usize); t })
}
pub fn reg_ecrire(cle: &str, nom: &str, valeur: &str) -> bool {
    let (c, n, v) = (large(cle), large(nom), large(valeur));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, ptr(&c), ptr(&n), REG_SZ.0, Some(v.as_ptr() as *const c_void), (v.len() * 2) as u32) == ERROR_SUCCESS }
}
pub fn reg_effacer(cle: &str, nom: &str) -> bool {
    let (c, n) = (large(cle), large(nom));
    let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, ptr(&c), ptr(&n)) };
    r == ERROR_SUCCESS || r == ERROR_FILE_NOT_FOUND
}
pub fn reg_effacer_arbre(cle: &str) {
    let c = large(cle);
    unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, ptr(&c)); }
}
/// Toutes les valeurs texte d'une cle (vide si la cle n'existe pas).
pub fn reg_valeurs(racine: HKEY, cle: &str) -> Vec<(String, String)> {
    let c = large(cle);
    let mut h = HKEY::default();
    let mut noms = vec![];
    unsafe {
        if RegOpenKeyExW(racine, ptr(&c), 0, KEY_READ, &mut h) != ERROR_SUCCESS { return vec![]; }
        for i in 0.. {
            let mut n = [0u16; 1024];
            let mut l = 1024u32;
            if RegEnumValueW(h, i, windows::core::PWSTR(n.as_mut_ptr()), &mut l, None, None, None, None) != ERROR_SUCCESS { break; }
            noms.push(etroit(&n));
        }
        let _ = RegCloseKey(h);
    }
    noms.into_iter().filter_map(|n| reg_lire(racine, cle, &n).map(|v| (n, v))).collect()
}

// ---- fenetres ----
pub type Procedure = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

pub struct Forme<'a> {
    pub classe: &'a str,
    pub titre: &'a str,
    pub ex: WINDOW_EX_STYLE,
    pub style: WINDOW_STYLE,
    pub cadre: RECT,
    pub double_clic: bool,
}
/// Cree une fenetre et lui confie son etat, que `etat()` retrouve ensuite.
pub fn creer<T>(f: Forme, procedure: Procedure, donnees: T) -> HWND {
    unsafe {
        let (c, t) = (large(f.classe), large(f.titre));
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let classe = WNDCLASSW {
            style: if f.double_clic { CS_DBLCLKS } else { WNDCLASS_STYLES(0) },
            lpfnWndProc: Some(procedure), hInstance: inst.into(), lpszClassName: ptr(&c),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&classe);
        let r = f.cadre;
        let h = CreateWindowExW(f.ex, ptr(&c), ptr(&t), f.style, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, inst, None)
            .expect("creation de fenetre");
        SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(Box::new(donnees)) as isize);
        h
    }
}
/// L'etat d'une fenetre. Tout se passe sur le fil d'interface qui l'a creee.
pub fn etat<T>(h: HWND) -> Option<&'static mut T> {
    unsafe { (GetWindowLongPtrW(h, GWLP_USERDATA) as *mut T).as_mut() }
}
pub fn ech(h: HWND, v: i32) -> i32 {
    let d = unsafe { GetDpiForWindow(h) } as i32;
    v * if d == 0 { 96 } else { d } / 96
}
pub fn dans(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
pub fn point(l: LPARAM) -> (i32, i32) {
    ((l.0 & 0xffff) as i16 as i32, ((l.0 >> 16) & 0xffff) as i16 as i32)
}
pub fn souris() -> POINT {
    let mut p = POINT::default();
    unsafe { let _ = GetCursorPos(&mut p); }
    p
}
pub fn boucle() -> i32 {
    unsafe {
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        m.wParam.0 as i32
    }
}
/// Menu simple : une ligne vide fait un separateur. Rend le numero choisi.
pub fn menu(h: HWND, lignes: &[&str]) -> Option<usize> { menu_a(h, lignes, None) }
pub fn menu_a(h: HWND, lignes: &[&str], ou: Option<(i32, i32)>) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (i, l) in lignes.iter().enumerate() {
            let t = large(l);
            let _ = if l.is_empty() { AppendMenuW(m, MF_SEPARATOR, 0, None) } else { AppendMenuW(m, MF_STRING, i + 1, ptr(&t)) };
        }
        let p = ou.map_or_else(souris, |(x, y)| POINT { x, y });
        // Sans premier plan, un menu ne se ferme pas quand on clique ailleurs.
        let _ = SetForegroundWindow(h);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, None);
        let _ = PostMessageW(h, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        (r.0 > 0).then(|| r.0 as usize - 1)
    }
}
pub fn message(h: HWND, texte: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let t = large(texte);
    unsafe { MessageBoxW(h, ptr(&t), w!("Coquille"), style) }
}

/// Fenetre sans barre de titre Windows : tout le cadre est a nous. `libre` dit ou l'on peut la saisir.
pub fn sans_titre(h: HWND, m: u32, w: WPARAM, l: LPARAM, libre: impl Fn(i32, i32) -> bool) -> Option<LRESULT> {
    unsafe {
        match m {
            WM_NCCALCSIZE if w.0 != 0 => {
                if IsZoomed(h).as_bool() {
                    // Agrandie, une fenetre deborde de la taille de son ancienne bordure.
                    let b = GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                    let r = &mut (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                    r.left += b; r.top += b; r.right -= b; r.bottom -= b;
                }
                Some(LRESULT(0))
            }
            WM_NCHITTEST => {
                let (x, y) = point(l);
                let mut p = POINT { x, y };
                let mut r = RECT::default();
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
                let _ = GetClientRect(h, &mut r);
                let b = ech(h, 5);
                if !IsZoomed(h).as_bool() {
                    let c = match (p.y < b, p.y >= r.bottom - b, p.x < b, p.x >= r.right - b) { (true, _, true, _) => HTTOPLEFT, (true, _, _, true) => HTTOPRIGHT, (_, true, true, _) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT, (true, ..) => HTTOP, (_, true, ..) => HTBOTTOM, (_, _, true, _) => HTLEFT, (_, _, _, true) => HTRIGHT, _ => 0 };
                    if c != 0 { return Some(LRESULT(c as isize)); }
                }
                Some(LRESULT(if libre(p.x, p.y) { HTCAPTION } else { HTCLIENT } as isize))
            }
            _ => None,
        }
    }
}
/// Place une fenetre sans titre entre la barre et le Dock, decalee pour ne pas couvrir la precedente.
pub fn centrer(h: HWND, l: i32, ht: i32) {
    unsafe {
        let mut t = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut t as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let (l, ht) = (ech(h, l).min(t.right - t.left - 20), ech(h, ht).min(t.bottom - t.top - 20));
        let d = (std::process::id() / 4 % 5) as i32 * ech(h, 14);
        let _ = SetWindowPos(h, None, ((t.left + t.right - l) / 2 + d).min(t.right - l), ((t.top + t.bottom - ht) / 2 + d).min(t.bottom - ht), l, ht, SWP_NOZORDER | SWP_FRAMECHANGED);
        crate::dessin::habiller(h);
        // Un pixel de cadre suffit pour garder l'ombre de Windows.
        let _ = windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea(h, &windows::Win32::UI::Controls::MARGINS { cyTopHeight: 1, ..Default::default() });
    }
}
/// Menus sombres. Fonctions sans nom de uxtheme, celles qu'utilise explorer ; sans elles, les menus restent clairs.
pub fn menus_sombres() {
    use windows::Win32::System::LibraryLoader::*;
    unsafe {
        let Ok(m) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        let f = |n: usize| GetProcAddress(m, windows::core::PCSTR(n as *const u8));
        if let (Some(mode), Some(vider)) = (f(135), f(136)) {
            let mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
            let vider: unsafe extern "system" fn() = std::mem::transmute(vider);
            mode(2); vider();
        }
    }
}
