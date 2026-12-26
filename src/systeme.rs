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
pub fn lancer_ligne(l: &str) {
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
    if demo() { return Some((62, false)); }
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

/// Materiel fictif, pour photographier les panneaux sur une machine sans son ni ecran reglable.
pub fn demo() -> bool {
    static D: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *D.get_or_init(|| std::env::var_os("COQUILLE_DEMO").is_some())
}
pub fn regler_volume(v: u32) {
    if let Some(s) = sortie() { unsafe { let _ = s.SetMasterVolumeLevelScalar(v.min(100) as f32 / 100.0, std::ptr::null()); let _ = s.SetMute(false, std::ptr::null()); } }
}
#[derive(Clone)]
pub struct Sortie { pub id: String, pub nom: String, pub active: bool }
pub fn sorties() -> Vec<Sortie> {
    if demo() { return [("Haut-parleurs", true), ("Casque Bluetooth", false)].map(|(n, active)| Sortie { id: n.into(), nom: n.into(), active }).into(); }
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    let texte = |p: windows::core::PWSTR| unsafe { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s };
    let r: windows::core::Result<Vec<Sortie>> = (|| unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let ici = e.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| d.GetId()).map(texte).unwrap_or_default();
        let l = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut v = vec![];
        for i in 0..l.GetCount()? {
            let d = l.Item(i)?;
            let id = texte(d.GetId()?);
            let nom = d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string();
            v.push(Sortie { active: id == ici, id, nom });
        }
        Ok(v)
    })();
    r.unwrap_or_default()
}
/// Windows n'a pas de fonction publique pour cela : celle-ci est celle de son propre panneau Son.
pub fn choisir_sortie(id: &str) {
    use windows::core::{Interface, GUID, HRESULT, IUnknown, PCWSTR};
    const CLASSE: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const POLITIQUE: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    if demo() { return; }
    let t = large(id);
    unsafe {
        let Ok(u) = CoCreateInstance::<_, IUnknown>(&CLASSE, None, CLSCTX_ALL) else { return };
        let mut p = std::ptr::null_mut();
        if u.query(&POLITIQUE, &mut p).is_err() || p.is_null() { return; }
        // SetDefaultEndpoint est la quatorzieme fonction de l'interface. Roles : console, multimedia, communications.
        let table = *(p as *const *const usize);
        let f: unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, i32) -> HRESULT = std::mem::transmute(*table.add(13));
        for role in 0..3 { let _ = f(p, ptr(&t), role); }
        drop(IUnknown::from_raw(p));
    }
}

// ---- luminosite : ecrans integres seulement ----
fn dalle(code: u32, envoi: &[u8], retour: &mut [u8]) -> bool {
    use windows::Win32::Storage::FileSystem::*;
    unsafe {
        let Ok(h) = CreateFileW(w!(r"\.\LCD"), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { return false };
        let mut n = 0u32;
        let ok = windows::Win32::System::IO::DeviceIoControl(h, code, Some(envoi.as_ptr() as _), envoi.len() as u32, Some(retour.as_mut_ptr() as _), retour.len() as u32, Some(&mut n), None).is_ok();
        let _ = CloseHandle(h);
        ok && (retour.is_empty() || n > 0)
    }
}
/// Reponse du pilote : [source, valeur sur batterie, valeur sur secteur].
pub fn luminosite() -> Option<u32> {
    if demo() { return Some(70); }
    let mut r = [0u8; 3];
    dalle(0x23_0498, &[], &mut r).then(|| if r[0] == 1 { r[1] } else { r[2] } as u32)
}
pub fn regler_luminosite(v: u32) {
    let v = v.clamp(5, 100) as u8;
    dalle(0x23_049C, &[3, v, v], &mut []);
}

// ---- apparence ----
const THEME: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
pub fn sombre() -> bool {
    let (c, n) = (large(THEME), large("AppsUseLightTheme"));
    let (mut v, mut o) = (1u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, ptr(&c), ptr(&n), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut o)) == ERROR_SUCCESS && v == 0 }
}
pub fn regler_sombre(s: bool) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let c = large(THEME);
    let v = !s as u32;
    unsafe {
        for n in ["AppsUseLightTheme", "SystemUsesLightTheme"] { let n = large(n); let _ = RegSetKeyValueW(HKEY_CURRENT_USER, ptr(&c), ptr(&n), REG_DWORD.0, Some(&v as *const _ as _), 4); }
        let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").0 as isize));
    }
}

// ---- programmes installes ----
#[derive(Clone)]
pub struct Programme { pub nom: String, pub editeur: String, pub version: String, pub retrait: String }
pub fn programmes() -> Vec<Programme> {
    let mut v = vec![];
    for (racine, cle) in [(HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"), (HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"), (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall")] {
        let (c, mut h) = (large(cle), HKEY::default());
        unsafe {
            if RegOpenKeyExW(racine, ptr(&c), 0, KEY_READ, &mut h) != ERROR_SUCCESS { continue; }
            for i in 0.. {
                let (mut n, mut l) = ([0u16; 260], 260u32);
                if RegEnumKeyExW(h, i, windows::core::PWSTR(n.as_mut_ptr()), &mut l, None, windows::core::PWSTR::null(), None, None) != ERROR_SUCCESS { break; }
                let k = format!(r"{cle}\{}", etroit(&n));
                let lire = |n: &str| reg_lire(racine, &k, n).filter(|s| !s.trim().is_empty());
                let (Some(nom), Some(retrait)) = (lire("DisplayName"), lire("UninstallString")) else { continue };
                // Composants internes et mises a jour : Windows ne les montre pas non plus.
                if lire("ParentKeyName").is_some() || nombre(racine, &k, "SystemComponent") == Some(1) { continue; }
                v.push(Programme { nom, retrait, editeur: lire("Publisher").unwrap_or_default(), version: lire("DisplayVersion").unwrap_or_default() });
            }
            let _ = RegCloseKey(h);
        }
    }
    v.sort_by(|a, b| crate::fichiers::comparer(&a.nom, &b.nom));
    v.dedup_by(|a, b| a.nom == b.nom && a.version == b.version);
    v
}
fn nombre(racine: HKEY, cle: &str, nom: &str) -> Option<u32> {
    let (c, n) = (large(cle), large(nom));
    let (mut v, mut o) = (0u32, 4u32);
    unsafe { (RegGetValueW(racine, ptr(&c), ptr(&n), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut o)) == ERROR_SUCCESS).then_some(v) }
}

// ---- cartes reseau : nom, adresse IPv4, active ----
pub fn cartes() -> Vec<(String, String, bool)> {
    use windows::Win32::NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp};
    use windows::Win32::Networking::WinSock::*;
    let mut t = vec![0u64; 8192];
    let mut o = (t.len() * 8) as u32;
    let mut v = vec![];
    unsafe {
        if GetAdaptersAddresses(AF_INET.0 as u32, GET_ADAPTERS_ADDRESSES_FLAGS(0), None, Some(t.as_mut_ptr() as _), &mut o) != 0 { return v; }
        let mut p = t.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(c) = p.as_ref() {
            // 24 : la boucle locale, qui n'interesse personne ici.
            if c.IfType != 24 {
                let ip = c.FirstUnicastAddress.as_ref().and_then(|u| (u.Address.lpSockaddr as *const SOCKADDR_IN).as_ref()).map(|a| std::net::Ipv4Addr::from(a.sin_addr.S_un.S_addr.to_ne_bytes()).to_string());
                let active = c.OperStatus == IfOperStatusUp;
                v.push((c.FriendlyName.to_string().unwrap_or_default(), if active { ip.unwrap_or_default() } else { "Non connectée".into() }, active));
            }
            p = c.Next;
        }
    }
    v
}

// ---- delais d'extinction de l'ecran et de mise en veille, en secondes (0 : jamais) ----
fn reglage(veille: bool) -> (windows::core::GUID, windows::core::GUID) {
    use windows::Win32::System::SystemServices::*;
    if veille { (GUID_SLEEP_SUBGROUP, GUID_STANDBY_TIMEOUT) } else { (GUID_VIDEO_SUBGROUP, GUID_VIDEO_POWERDOWN_TIMEOUT) }
}
fn avec_plan<T>(f: impl FnOnce(*const windows::core::GUID) -> T) -> Option<T> {
    unsafe {
        let mut p = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut p) != ERROR_SUCCESS || p.is_null() { return None; }
        let r = f(p);
        let _ = LocalFree(HLOCAL(p as _));
        Some(r)
    }
}
pub fn delai(veille: bool) -> Option<u32> {
    let (g, r) = reglage(veille);
    let mut v = 0u32;
    avec_plan(|p| unsafe { PowerReadACValueIndex(None, Some(p), Some(&g), Some(&r), &mut v) == ERROR_SUCCESS })?.then_some(v)
}
/// Le meme delai sur secteur et sur batterie.
pub fn regler_delai(veille: bool, s: u32) {
    let (g, r) = reglage(veille);
    avec_plan(|p| unsafe {
        let _ = PowerWriteACValueIndex(None, p, Some(&g), Some(&r), s);
        let _ = PowerWriteDCValueIndex(None, p, Some(&g), Some(&r), s);
        let _ = PowerSetActiveScheme(None, Some(p));
    });
}
