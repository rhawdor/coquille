//! Ce qu'explorer.exe faisait en coulisses : demarrage des programmes, alimentation, son, installation.
use crate::commun::*;
use crate::coque;
use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::Networking::WinInet::{InternetGetConnectedState, INTERNET_CONNECTION};
use windows::Win32::Security::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Shutdown::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;

const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const PERSO: &str = r"Software\Coquille";

// ---- installation (compte courant uniquement, sans droits d'administrateur) ----
pub fn dossier_installe() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\Coquille")
}
pub fn installe() -> bool {
    reg_lire(HKEY_CURRENT_USER, WINLOGON, "Shell").is_some_and(|v| v.to_lowercase().contains("coquille.exe"))
}
pub fn installer() -> Result<(), String> {
    let cible = dossier_installe().join("coquille.exe");
    if moi() != cible {
        std::fs::create_dir_all(dossier_installe()).map_err(|e| e.to_string())?;
        std::fs::copy(moi(), &cible).map_err(|e| format!("copie impossible : {e}"))?;
    }
    let c = cible.display();
    if !installe() {
        // Un autre remplacant peut deja etre en place : on le remettra en partant.
        match reg_lire(HKEY_CURRENT_USER, WINLOGON, "Shell") {
            Some(v) => { reg_ecrire(PERSO, "ShellAvant", &v); }
            None => { reg_effacer(PERSO, "ShellAvant"); }
        }
    }
    for genre in ["Directory", "Drive"] {
        let k = format!(r"Software\Classes\{genre}\shell");
        if let Some(v) = reg_lire(HKEY_CURRENT_USER, &k, "").filter(|v| v != "coquille") { reg_ecrire(PERSO, &format!("{genre}Avant"), &v); }
        reg_ecrire(&format!(r"{k}\coquille"), "", "Ouvrir avec Coquille");
        reg_ecrire(&format!(r"{k}\coquille\command"), "", &format!("\"{c}\" --fichiers \"%1\""));
        reg_ecrire(&k, "", "coquille");
    }
    // En dernier : tant que cette valeur n'est pas ecrite, Windows demarre comme avant.
    reg_ecrire(WINLOGON, "Shell", &format!("\"{c}\" --garde")).then_some(()).ok_or_else(|| "registre refusé".into())
}
pub fn desinstaller() {
    if installe() {
        match reg_lire(HKEY_CURRENT_USER, PERSO, "ShellAvant") {
            Some(v) => { reg_ecrire(WINLOGON, "Shell", &v); }
            None => { reg_effacer(WINLOGON, "Shell"); }
        }
    }
    for genre in ["Directory", "Drive"] {
        let k = format!(r"Software\Classes\{genre}\shell");
        if reg_lire(HKEY_CURRENT_USER, &k, "").as_deref() == Some("coquille") {
            match reg_lire(HKEY_CURRENT_USER, PERSO, &format!("{genre}Avant")) {
                Some(v) => { reg_ecrire(&k, "", &v); }
                None => { reg_effacer(&k, ""); }
            }
        }
        reg_effacer_arbre(&format!(r"{k}\coquille"));
    }
    for n in ["ShellAvant", "DirectoryAvant", "DriveAvant"] { reg_effacer(PERSO, n); }
}

// ---- programmes au demarrage ----
/// Le Gestionnaire des taches note les programmes desactives par un premier octet impair.
fn autorise(liste: &str, nom: &str) -> bool {
    let k = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\{liste}");
    ![HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].iter().any(|r| reg_octets(*r, &k, nom).is_some_and(|o| o.first().is_some_and(|b| b & 1 == 1)))
}
pub fn commandes_demarrage() -> (Vec<String>, Vec<PathBuf>) {
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    let mut c = vec![];
    for (r, k, l) in [(HKEY_LOCAL_MACHINE, RUN, "Run"), (HKEY_LOCAL_MACHINE, RUN32, "Run32"), (HKEY_CURRENT_USER, RUN, "Run")] {
        c.extend(reg_valeurs(r, k).into_iter().filter(|(n, v)| !v.is_empty() && autorise(l, n)).map(|(_, v)| v));
    }
    let mut f = vec![];
    for id in [&FOLDERID_CommonStartup, &FOLDERID_Startup] {
        let Some(d) = coque::dossier_connu(id) else { continue };
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if !n.eq_ignore_ascii_case("desktop.ini") && autorise("StartupFolder", &n) { f.push(e.path()); }
        }
    }
    (c, f)
}
/// Comme explorer : une ligne de commande brute, avec ses guillemets.
pub fn executer_ligne(ligne: &str) -> bool {
    let mut l = large(ligne);
    let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        let ok = CreateProcessW(None, windows::core::PWSTR(l.as_mut_ptr()), None, None, false, PROCESS_CREATION_FLAGS(0), None, None, &si, &mut pi).is_ok();
        if ok { let _ = CloseHandle(pi.hProcess); let _ = CloseHandle(pi.hThread); }
        ok
    }
}
pub fn lancer_demarrage() {
    std::thread::spawn(|| {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        const UNE_FOIS: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
        for (n, v) in reg_valeurs(HKEY_CURRENT_USER, UNE_FOIS) { reg_effacer(UNE_FOIS, &n); lancer_ligne(&v); }
        let (c, f) = commandes_demarrage();
        for l in c { lancer_ligne(&l); std::thread::sleep(std::time::Duration::from_millis(100)); }
        for p in f { ouvrir(p, ""); }
    });
}
fn lancer_ligne(l: &str) {
    if executer_ligne(l) { return; }
    // CreateProcess refuse les programmes qui demandent une elevation : ShellExecute sait la demander.
    let l = l.trim();
    let (p, a) = match l.strip_prefix('"').and_then(|r| r.split_once('"')) { Some((p, a)) => (p, a), None => l.split_once(' ').unwrap_or((l, "")) };
    ouvrir(p, a.trim());
}

/// Dit a Windows que la session est prete, sinon l'ecran « Bienvenue » s'attarde.
pub fn session_prete() {
    unsafe {
        for n in [w!("ShellDesktopSwitchEvent"), w!("Global\\msgina: ShellReadyEvent"), w!("msgina: ShellReadyEvent")] {
            if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, n) { let _ = SetEvent(e); let _ = CloseHandle(e); }
        }
    }
}

// ---- alimentation ----
fn privilege_arret() {
    unsafe {
        let mut j = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut j).is_err() { return; }
        let mut t = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        t.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        if LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut t.Privileges[0].Luid).is_ok() { let _ = AdjustTokenPrivileges(j, false, Some(&t), 0, None, None); }
        let _ = CloseHandle(j);
    }
}
pub fn eteindre() { privilege_arret(); unsafe { let _ = ExitWindowsEx(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, SHTDN_REASON_FLAG_PLANNED); } }
pub fn redemarrer() { privilege_arret(); unsafe { let _ = ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_FLAG_PLANNED); } }
pub fn deconnecter() { unsafe { let _ = ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED); } }
pub fn verrouiller() { unsafe { let _ = LockWorkStation(); } }
pub fn veille() { privilege_arret(); unsafe { let _ = SetSuspendState(false, false, false); } }

/// Pourcentage et branchement au secteur, ou rien sur un PC fixe.
pub fn batterie() -> Option<(u8, bool)> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()?; }
    (s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100).then_some((s.BatteryLifePercent, s.ACLineStatus == 1))
}
pub fn en_ligne() -> bool {
    let mut f = INTERNET_CONNECTION(0);
    unsafe { InternetGetConnectedState(&mut f, 0).is_ok() }
}

// ---- son ----
fn sortie() -> Option<IAudioEndpointVolume> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?.Activate(CLSCTX_ALL, None).ok()
    }
}
/// Volume en pourcentage et silence.
pub fn volume() -> Option<(u32, bool)> {
    let s = sortie()?;
    unsafe { Some(((s.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u32, s.GetMute().ok()?.as_bool())) }
}
pub fn changer_volume(pas: i32) {
    if let (Some(s), Some((v, _))) = (sortie(), volume()) {
        unsafe {
            let _ = s.SetMasterVolumeLevelScalar((v as i32 + pas).clamp(0, 100) as f32 / 100.0, std::ptr::null());
            if pas > 0 { let _ = s.SetMute(false, std::ptr::null()); }
        }
    }
}
pub fn basculer_silence() {
    if let (Some(s), Some((_, m))) = (sortie(), volume()) { unsafe { let _ = s.SetMute(!m, std::ptr::null()); } }
}

/// La fenetre « Executer » de Windows, exportee sans nom par shell32.
pub fn executer_dialogue() {
    std::thread::spawn(|| unsafe {
        use windows::Win32::System::LibraryLoader::*;
        type RunFileDlg = unsafe extern "system" fn(HWND, isize, *const u16, *const u16, *const u16, u32);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(m) = LoadLibraryW(w!("shell32.dll")) else { return };
        if let Some(f) = GetProcAddress(m, windows::core::PCSTR(61 as *const u8)) {
            let f: RunFileDlg = std::mem::transmute(f);
            f(HWND::default(), 0, std::ptr::null(), std::ptr::null(), std::ptr::null(), 0);
        }
    });
}
pub fn fond_ecran() -> Option<PathBuf> {
    let p = reg_lire(HKEY_CURRENT_USER, r"Control Panel\Desktop", "WallPaper").map(PathBuf::from).filter(|p| p.is_file());
    p.or_else(|| Some(Path::new(&std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper")).filter(|p| p.is_file()))
}
