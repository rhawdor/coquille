//! La session : gardien, crochets clavier, et assemblage de l'interface.
use crate::{barre, bureau, commun::*, menu, systeme};
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const BUREAU: u32 = WM_APP + 10;
pub const NUMERO: u32 = WM_APP + 11;
pub const APERCU: u32 = WM_APP + 12;
pub const CENTRE: u32 = WM_APP + 13;
const RETOUR: i32 = 10;

static BARRE: AtomicIsize = AtomicIsize::new(0);
static WIN_SEULE: AtomicBool = AtomicBool::new(false);
/// Raccourcis que Windows garde pour lui (un bit par numero) : ceux-la passent par le crochet clavier.
static RESERVES: AtomicU32 = AtomicU32::new(0);

/// La touche Windows seule ouvre le menu ; combinee, elle reste aux raccourcis.
unsafe extern "system" fn clavier(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n >= 0 {
        let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
        let win = k.vkCode == VK_LWIN.0 as u32 || k.vkCode == VK_RWIN.0 as u32;
        let bas = w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN;
        if bas && !win && (GetAsyncKeyState(VK_LWIN.0 as i32) | GetAsyncKeyState(VK_RWIN.0 as i32)) < 0 && [VK_SHIFT, VK_CONTROL, VK_MENU].iter().all(|t| GetAsyncKeyState(t.0 as i32) >= 0) {
            if let Some((n, _)) = TOUCHES.iter().find(|(n, t)| *t == k.vkCode && RESERVES.load(Ordering::Relaxed) >> n & 1 == 1) {
                WIN_SEULE.store(false, Ordering::Relaxed);
                let _ = PostMessageW(HWND(BARRE.load(Ordering::Relaxed) as *mut _), WM_HOTKEY, WPARAM(*n as usize), LPARAM(0));
                return LRESULT(1);
            }
        }
        if win && bas { WIN_SEULE.store(true, Ordering::Relaxed); }
        else if win && WIN_SEULE.swap(false, Ordering::Relaxed) { let _ = PostMessageW(HWND(BARRE.load(Ordering::Relaxed) as *mut _), barre::BASCULER_MENU, WPARAM(0), LPARAM(0)); }
        else if bas { WIN_SEULE.store(false, Ordering::Relaxed); }
    }
    CallNextHookEx(None, n, w, l)
}
const TOUCHES: [(u32, u32); 15] = [
    (1, b'E' as u32), (2, b'R' as u32), (3, b'D' as u32), (4, b'S' as u32), (5, b'X' as u32), (6, b'I' as u32), (7, 0x25), (8, 0x27), (9, 0x26), (10, 0x28), (11, b'M' as u32), (12, b'P' as u32), (13, b'Q' as u32), (14, 9), (15, b'A' as u32),
];
pub fn raccourci(n: i32, barre: HWND, m: HWND) {
    unsafe {
        match n {
            1 => ouvrir_dossier("".as_ref()),
            2 => systeme::executer_dialogue(),
            3 | 11 => { let _ = PostMessageW(barre, BUREAU, WPARAM(0), LPARAM(0)); }
            4 | 13 => menu::basculer(m),
            5 => { ouvrir("taskmgr.exe", ""); }
            6 => crate::centre::ouvrir_reglages("affichage"),
            15 => { let _ = PostMessageW(barre, CENTRE, WPARAM(0), LPARAM(0)); }
            7..=10 => ranger(GetForegroundWindow(), n),
            14 => { let _ = PostMessageW(barre, APERCU, WPARAM(0), LPARAM(0)); }
            12 => { ouvrir("DisplaySwitch.exe", ""); }
            20..=28 => { let _ = PostMessageW(barre, NUMERO, WPARAM(n as usize - 20), LPARAM(0)); }
            _ => {}
        }
    }
}
/// Win + fleches : moitie gauche ou droite, agrandir, reduire.
pub fn ranger(h: HWND, n: i32) {
    use windows::Win32::Graphics::{Dwm::*, Gdi::*};
    unsafe {
        let mut c = [0u16; 32];
        GetClassNameW(h, &mut c);
        if h.is_invalid() || ["Progman", "Shell_TrayWnd", "CoquilleMenu", "CoquilleDock", "CoquilleApercu", "CoquilleGrille", "CoquilleCentre", "CoquillePoches"].contains(&etroit(&c).as_str()) { return; }
        match n {
            9 => { let _ = ShowWindowAsync(h, SW_MAXIMIZE); return; }
            10 => { let _ = ShowWindowAsync(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MINIMIZE }); return; }
            _ => {}
        }
        let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i);
        if IsZoomed(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
        let (t, moitie) = (i.rcWork, (i.rcWork.right - i.rcWork.left) / 2);
        // Windows 10 et 11 ajoutent une bordure invisible autour des fenetres : on la compense.
        let (mut f, mut v) = (RECT::default(), RECT::default());
        let _ = GetWindowRect(h, &mut f);
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut v as *mut _ as _, 16).is_err() { v = f; }
        let x = if n == 7 { t.left } else { t.left + moitie };
        let _ = SetWindowPos(h, None, x - (v.left - f.left), t.top - (v.top - f.top), moitie + (v.left - f.left) + (f.right - v.right), t.bottom - t.top + (v.top - f.top) + (f.bottom - v.bottom), SWP_NOZORDER | SWP_ASYNCWINDOWPOS);
    }
}
pub fn revenir(h: HWND) {
    let t = if systeme::installe() { "Revenir à l’interface de Windows ?\n\nCoquille sera désinstallée de ce compte. Vos programmes ouverts ne seront pas fermés." } else { "Terminer l’essai et revenir à l’interface de Windows ?" };
    if message(h, t, MB_YESNO | MB_ICONQUESTION) == IDYES { std::process::exit(RETOUR); }
}
pub fn session(demarrage: bool) {
    unsafe {
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        // Sans barre d'origine, Windows poserait les fenetres reduites en bas du bureau.
        let mut mm = MINIMIZEDMETRICS { cbSize: std::mem::size_of::<MINIMIZEDMETRICS>() as u32, iArrange: MINIMIZEDMETRICS_ARRANGE(8), ..Default::default() };
        let _ = SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, mm.cbSize, Some(&mut mm as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        bureau::creer_bureau();
        let m = menu::creer_menu();
        let b = barre::creer_barre(m);
        BARRE.store(b.0 as isize, Ordering::Relaxed);
        systeme::session_prete();
        for (n, t) in TOUCHES { if RegisterHotKey(b, n as i32, MOD_WIN | MOD_NOREPEAT, t).is_err() { RESERVES.fetch_or(1 << n, Ordering::Relaxed); } }
        for i in 0..9 { let _ = RegisterHotKey(b, 20 + i, MOD_WIN | MOD_NOREPEAT, b'1' as u32 + i as u32); }
        let crochet = SetWindowsHookExW(WH_KEYBOARD_LL, Some(clavier), None, 0);
        if demarrage { systeme::lancer_demarrage(); }
        let code = boucle();
        if let Ok(c) = crochet { let _ = UnhookWindowsHookEx(c); }
        std::process::exit(code);
    }
}

fn barre_windows() -> Option<HWND> { unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok().filter(|h| !h.is_invalid()) } }

/// Demande a explorer de partir proprement, comme son propre menu cache « Quitter l'Explorateur ».
fn congedier_explorer() -> bool {
    let Some(h) = barre_windows() else { return true };
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = PostMessageW(h, WM_USER + 436, WPARAM(0), LPARAM(0));
        for _ in 0..50 { if barre_windows().is_none() { return true; } std::thread::sleep(Duration::from_millis(100)); }
        // Il n'a pas obei : le code 1 evite que Windows le relance aussitot.
        if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) { let _ = TerminateProcess(p, 1); let _ = CloseHandle(p); }
        for _ in 0..30 { if barre_windows().is_none() { return true; } std::thread::sleep(Duration::from_millis(100)); }
    }
    false
}
fn rendre_windows() {
    systeme::desinstaller();
    // Le seul endroit ou l'interface de Windows est lancee : quand on la redemande.
    let _ = std::process::Command::new("explorer.exe").spawn();
}
/// Le gardien ne dessine rien : il relance l'interface si elle tombe, ou rend la main a Windows.
pub fn garder(essai: bool) {
    unsafe {
        let mutex = CreateMutexW(None, true, w!("Local\\CoquilleGardien"));
        if mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS { return; }
        if !congedier_explorer() { message(HWND::default(), "L’interface de Windows n’a pas voulu se fermer. Rien n’a été changé.", MB_ICONWARNING); return; }
        let _ = RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT, b'E' as u32);
        let mut chutes: Vec<Instant> = vec![];
        let mut premier = true;
        loop {
            let mut c = std::process::Command::new(moi());
            c.arg("--session");
            if premier && !essai { c.arg("--demarrage"); }
            premier = false;
            let Ok(mut enfant) = c.spawn() else { return rendre_windows() };
            let p = HANDLE(enfant.as_raw_handle() as _);
            loop {
                let r = MsgWaitForMultipleObjects(Some(&[p]), false, INFINITE, QS_ALLINPUT);
                if r == WAIT_OBJECT_0 { break; }
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    // Secours : marche meme si l'interface est figee.
                    if m.message == WM_HOTKEY { let _ = enfant.kill(); let _ = enfant.wait(); return rendre_windows(); }
                    DispatchMessageW(&m);
                }
            }
            match enfant.wait().ok().and_then(|s| s.code()) {
                Some(0) => return,
                Some(RETOUR) => return rendre_windows(),
                _ => {}
            }
            chutes.retain(|t| t.elapsed() < Duration::from_secs(60));
            chutes.push(Instant::now());
            if chutes.len() >= 3 {
                rendre_windows();
                message(HWND::default(), "Coquille s’est arrêtée trois fois de suite. L’interface de Windows a été remise en place.", MB_ICONWARNING);
                return;
            }
        }
    }
}
