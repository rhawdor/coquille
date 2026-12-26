//! Personne ne doit voir l'Explorateur : tout ce qui l'ouvre, chez nous ou ailleurs, arrive dans nos fenetres.
use crate::{centre::ouvrir_reglages, commun::*, coque::CORBEILLE};
use std::path::{Path, PathBuf};
use windows::core::Interface;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, PartialEq, Clone)]
pub enum Vers { Dossier(PathBuf), Choisir(PathBuf), Reglages(&'static str) }
impl Vers {
    pub fn aller(&self) {
        match self {
            Vers::Dossier(p) => ouvrir_dossier(p.as_os_str()),
            Vers::Choisir(p) => ouvrir_moi(&["--fichiers".as_ref(), p.as_os_str(), "--choisir".as_ref()]),
            Vers::Reglages(p) => ouvrir_reglages(p),
        }
    }
}
/// Ces commandes ouvrent une fenetre de l'Explorateur, meme si leur nom n'en dit rien.
fn commande(nom: &str) -> Option<&'static str> {
    let n = nom.trim_matches('"').rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    Some(match n.trim_end_matches(".exe").trim_end_matches(".cpl") { "appwiz" => "programmes", "ncpa" | "firewall" => "reseau", "powercfg" if n.ends_with(".cpl") => "energie", "control" => "outils", _ => return None })
}
fn est_explorer(nom: &str) -> bool { ["explorer", "explorer.exe"].contains(&nom.trim().trim_matches('"').rsplit(['\\', '/']).next().unwrap_or("").to_lowercase().as_str()) }
/// Un nom du Shell (chemin, « ::{…} » ) vers la fenetre qui convient.
fn nom_shell(n: &str) -> Option<Vers> {
    let g = n.to_uppercase();
    let a = |s: &str| g.contains(s);
    if a("645FF040") { return Some(Vers::Dossier(CORBEILLE.into())); }
    if a("7B81BE6A") { return Some(Vers::Reglages("programmes")); }
    if a("7007ACC7") || a("8E908FC9") || a("F02C1A0D") { return Some(Vers::Reglages("reseau")); }
    if a("025A5937") { return Some(Vers::Reglages("energie")); }
    if a("26EE0668") || a("21EC2020") || a("5399E694") { return Some(Vers::Reglages("outils")); }
    // Ce PC, l'accueil et l'acces rapide.
    if a("20D04FE0") || a("F874310E") || a("679F85CB") { return Some(Vers::Dossier(PathBuf::new())); }
    (!n.starts_with("::") && !n.is_empty()).then(|| Vers::Dossier(n.into()))
}
/// Les arguments donnes a explorer.exe. Rien si Windows l'a lance sans dire pourquoi.
pub fn analyser(args: &str) -> Option<Vers> {
    let a = args.trim();
    let bas = a.to_ascii_lowercase();
    if a.is_empty() { return Some(Vers::Dossier(PathBuf::new())); }
    if bas.contains("/factory") || bas.contains("-embedding") { return None; }
    let net = |s: &str| s.trim().trim_matches(['"', ',']).trim().to_string();
    if let Some(i) = bas.find("/select") { return Some(Vers::Choisir(net(a[i + 7..].trim_start_matches([',', ':', ' ', '"'])).into())); }
    // « /e, », « /n, » et « /root, » ne changent que la presentation.
    let mut r = a.trim_matches('"');
    while r.starts_with('/') { r = r.split_once([',', ' ']).map_or("", |x| x.1).trim_start(); }
    let r = net(r);
    if r.is_empty() { return Some(Vers::Dossier(PathBuf::new())); }
    if Path::new(&r).is_absolute() { return Some(Vers::Dossier(r.into())); }
    nom_shell(&resoudre(&r).unwrap_or(r))
}
/// « shell:Downloads » et ses cousins : Windows donne le vrai nom.
fn resoudre(s: &str) -> Option<String> {
    let t = large(s);
    unsafe {
        let mut p = std::ptr::null_mut();
        SHParseDisplayName(ptr(&t), None, &mut p, 0, None).ok()?;
        let n = nom_pidl(p);
        CoTaskMemFree(Some(p as _));
        n
    }
}
unsafe fn nom_pidl(p: *const Common::ITEMIDLIST) -> Option<String> {
    let n = SHGetNameFromIDList(p, SIGDN_DESKTOPABSOLUTEPARSING).ok()?;
    let s = n.to_string().ok();
    CoTaskMemFree(Some(n.0 as _));
    s
}
/// Cible d'un raccourci .lnk, quand c'est un dossier ou l'Explorateur.
fn raccourci(p: &Path) -> Option<Vers> {
    if !p.extension()?.eq_ignore_ascii_case("lnk") { return None; }
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let c = large(p);
        l.cast::<IPersistFile>().ok()?.Load(ptr(&c), STGM_READ).ok()?;
        let (mut t, mut a) = ([0u16; 1024], [0u16; 1024]);
        let _ = l.GetPath(&mut t, std::ptr::null_mut(), 0);
        let _ = l.GetArguments(&mut a);
        let (t, a) = (etroit(&t), etroit(&a));
        if est_explorer(&t) { return analyser(&a); }
        if let Some(r) = commande(&t).filter(|_| a.is_empty()) { return Some(Vers::Reglages(r)); }
        if t.is_empty() { let i = l.GetIDList().ok()?; let n = nom_pidl(i); CoTaskMemFree(Some(i as _)); return n.filter(|n| n.starts_with("::")).and_then(|n| nom_shell(&n)); }
        Path::new(&t).is_dir().then(|| Vers::Dossier(t.into()))
    }
}
/// Ou aller a la place, si ouvrir ceci montrerait l'Explorateur.
pub fn traduire(fichier: &Path, args: &str) -> Option<Vers> {
    let s = fichier.to_string_lossy();
    if est_explorer(&s) { return if args.trim().to_ascii_lowercase().starts_with("http") { None } else { analyser(args) }; }
    if let Some(p) = commande(&s).filter(|_| args.trim().is_empty()) { return Some(Vers::Reglages(p)); }
    if s.to_ascii_lowercase().starts_with("shell:") && !s.to_ascii_lowercase().starts_with("shell:appsfolder\\") { return analyser(&s); }
    if fichier.is_absolute() && fichier.is_dir() { return Some(Vers::Dossier(fichier.into())); }
    raccourci(fichier)
}

// ---- les fenetres qu'un autre programme ouvre quand meme ----
pub fn est_fenetre_explorer(h: HWND) -> bool {
    let mut c = [0u16; 32];
    unsafe { GetClassNameW(h, &mut c); }
    ["CabinetWClass", "ExploreWClass"].contains(&etroit(&c).as_str())
}
/// « explorer /select » confie sa fenetre a un autre Explorateur et disparait aussitot : on note ce qu'il
/// demandait des sa premiere fenetre, meme cachee.
static DEMANDES: std::sync::Mutex<Vec<(std::time::Instant, PathBuf)>> = std::sync::Mutex::new(vec![]);
static VU: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
unsafe fn retenir(h: HWND) {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    if pid == 0 || VU.swap(pid, std::sync::atomic::Ordering::Relaxed) == pid { return; }
    let Some(l) = ligne_recente(pid) else { return };
    let programme = l.trim().strip_prefix('"').map_or_else(|| l.trim().split(' ').next(), |r| r.split('"').next()).unwrap_or("");
    if !est_explorer(programme) { return; }
    trace(&format!("vu {pid} : {l}"));
    if let Some(Vers::Choisir(p)) = analyser(&sans_programme(&l)) {
        let mut d = DEMANDES.lock().unwrap();
        d.retain(|(t, _)| t.elapsed().as_secs() < 5);
        d.push((std::time::Instant::now(), p));
    }
}
pub unsafe extern "system" fn creation(_: HWINEVENTHOOK, _: u32, h: HWND, objet: i32, _: i32, _: u32, _: u32) {
    if objet != 0 { return; }
    retenir(h);
    if !est_fenetre_explorer(h) { return; }
    // Invisible avant meme d'avoir ete dessinee ; elle ne sert plus qu'a dire ce qu'elle voulait montrer.
    SetWindowLongW(h, GWL_EXSTYLE, GetWindowLongW(h, GWL_EXSTYLE) | (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as i32);
    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let h = HWND(h as *mut _);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let ligne = ligne_recente(pid);
        let demandes: Vec<PathBuf> = DEMANDES.lock().unwrap().iter().filter(|(t, _)| t.elapsed().as_secs() < 5).map(|(_, p)| p.clone()).collect();
        trace(&format!("fenetre de {pid}, ligne {ligne:?}, fichiers demandes {demandes:?}"));
        let v = ligne.and_then(|l| analyser(&sans_programme(&l))).or_else(|| {
            for _ in 0..25 { std::thread::sleep(std::time::Duration::from_millis(120)); match lieu(h) {
                // Le fichier a montrer est choisi un peu apres l'arrivee dans le dossier.
                Some(Vers::Dossier(d)) => {
                    if let Some(p) = demandes.iter().find(|p| p.parent().is_some_and(|q| q.as_os_str().eq_ignore_ascii_case(&d))) { return Some(Vers::Choisir(p.clone())); }
                    let d = Vers::Dossier(d);
                    for _ in 0..6 { trace(&format!("  {}", apercu(h))); std::thread::sleep(std::time::Duration::from_millis(100)); if let Some(c @ Vers::Choisir(_)) = lieu(h) { return Some(c); } } return Some(d); }
                None if IsWindow(h).as_bool() => {}
                v => return v,
            } }
            None
        });
        trace(&format!("  vers {v:?}"));
        v.unwrap_or(Vers::Dossier(PathBuf::new())).aller();
        for _ in 0..20 { if !IsWindow(h).as_bool() { break; } let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0)); std::thread::sleep(std::time::Duration::from_millis(250)); }
        CoUninitialize();
    });
}
fn sans_programme(l: &str) -> String {
    let l = l.trim();
    match l.strip_prefix('"') { Some(r) => r.split_once('"').map_or("", |x| x.1), None => l.split_once(' ').map_or("", |x| x.1) }.trim().into()
}
/// Seulement pendant les essais : ce que le detournement a compris.
fn trace(s: &str) {
    use std::io::Write;
    if std::env::var_os("COQUILLE_ESSAI").is_none() { return; }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("coquille-detour.txt")) { let _ = writeln!(f, "{s}"); }
}
/// La ligne de commande, seulement si le processus vient de naitre : ensuite, elle ne parle plus de cette fenetre.
fn ligne_recente(pid: u32) -> Option<String> {
    use windows::Win32::System::LibraryLoader::*;
    type Lire = unsafe extern "system" fn(HANDLE, i32, *mut u8, u32, *mut u32) -> i32;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let r = (|| {
            let (mut ne, mut a, mut b, mut c) = Default::default();
            GetProcessTimes(p, &mut ne, &mut a, &mut b, &mut c).ok()?;
            let dix = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
            if dix(windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime()).saturating_sub(dix(ne)) > 40_000_000 { return None; }
            let f: Lire = std::mem::transmute(GetProcAddress(GetModuleHandleW(windows::core::w!("ntdll.dll")).ok()?, windows::core::s!("NtQueryInformationProcess"))?);
            // 60 : ligne de commande. Une UNICODE_STRING (longueur en octets, puis adresse) suivie du texte.
            let mut t = vec![0u64; 8200];
            let mut n = 0;
            if f(p, 60, t.as_mut_ptr() as *mut u8, 65600, &mut n) != 0 { return None; }
            let q = t.as_ptr() as *const u8;
            let texte = *(q.add(8) as *const *const u16);
            Some(String::from_utf16_lossy(std::slice::from_raw_parts(texte, *(q as *const u16) as usize / 2)))
        })();
        let _ = CloseHandle(p);
        r
    }
}
/// Pour la trace : combien d'elements, combien de choisis, lequel a le curseur.
fn apercu(h: HWND) -> String {
    if std::env::var_os("COQUILLE_ESSAI").is_none() { return String::new(); }
    let r = || unsafe {
        let l: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
        for i in 0..l.Count().ok()? {
            let Ok(d) = l.Item(&windows::core::VARIANT::from(i)) else { continue };
            let Ok(w) = d.cast::<IWebBrowser2>() else { continue };
            if w.HWND().map(|x| x.0 as isize) != Ok(h.0 as isize) { continue; }
            let b: IShellBrowser = d.cast::<IServiceProvider>().ok()?.QueryService(&SID_STopLevelBrowser).ok()?;
            let v: IFolderView = b.QueryActiveShellView().ok()?.cast().ok()?;
            return Some(format!("elements {:?}, choisis {:?}, curseur {:?}", v.ItemCount(SVGIO_ALLVIEW).ok(), v.ItemCount(SVGIO_SELECTION).ok(), v.GetFocusedItem().ok()));
        }
        None
    };
    r().unwrap_or_else(|| "vue illisible".into())
}
/// Demande a la fenetre elle-meme quel dossier elle montre, et ce qui y est choisi.
fn lieu(h: HWND) -> Option<Vers> {
    unsafe {
        let l: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
        for i in 0..l.Count().ok()? {
            let Ok(d) = l.Item(&windows::core::VARIANT::from(i)) else { continue };
            let Ok(w) = d.cast::<IWebBrowser2>() else { continue };
            if w.HWND().map(|x| x.0 as isize) != Ok(h.0 as isize) { continue; }
            let b: IShellBrowser = d.cast::<IServiceProvider>().ok()?.QueryService(&SID_STopLevelBrowser).ok()?;
            let v: IFolderView = b.QueryActiveShellView().ok()?.cast().ok()?;
            if let Some(p) = v.Items::<IShellItemArray>(SVGIO_SELECTION).ok().filter(|a| a.GetCount().unwrap_or(0) > 0).and_then(|a| a.GetItemAt(0).ok()).and_then(|i| i.GetDisplayName(SIGDN_FILESYSPATH).ok()) {
                let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _));
                return Some(Vers::Choisir(s.into()));
            }
            let p = v.GetFolder::<IPersistFolder2>().ok()?.GetCurFolder().ok()?;
            let n = nom_pidl(p);
            CoTaskMemFree(Some(p as _));
            return nom_shell(&n?);
        }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lignes_de_commande() {
        let d = |s: &str| Some(Vers::Dossier(s.into()));
        assert_eq!(analyser(&sans_programme(r"C:\Windows\explorer.exe")), d(""));
        assert_eq!(analyser(&sans_programme(r#""C:\Windows\explorer.exe" "C:\Mes documents""#)), d(r"C:\Mes documents"));
        assert_eq!(analyser(r"/e,C:\Temp"), d(r"C:\Temp"));
        for s in [r#"/select,"C:\a b\c.txt""#, r#"/select, C:\a b\c.txt"#, r#""/select,C:\a b\c.txt""#, r#"/e,/select,"C:\a b\c.txt""#] { assert_eq!(analyser(s), Some(Vers::Choisir(r"C:\a b\c.txt".into())), "{s}"); }
        assert_eq!(analyser("/factory,{75dff2b7-6936-4c06-a8bb-676a7b00b24b} -Embedding"), None);
        assert_eq!(analyser("::{645FF040-5081-101B-9F08-00AA002F954E}"), d(CORBEILLE));
    }
    #[test]
    fn commandes() {
        let t = |f: &str, a: &str| traduire(Path::new(f), a);
        assert_eq!(t("appwiz.cpl", ""), Some(Vers::Reglages("programmes")));
        assert_eq!(t(r"C:\Windows\System32\control.exe", ""), Some(Vers::Reglages("outils")));
        assert_eq!(t("powercfg.cpl", ""), Some(Vers::Reglages("energie")));
        for (f, a) in [("powercfg.exe", "/list"), ("mmsys.cpl", ""), ("notepad.exe", ""), ("https://exemple.fr", ""), ("explorer.exe", "https://exemple.fr")] { assert_eq!(t(f, a), None, "{f}"); }
        assert_eq!(t("explorer", ""), Some(Vers::Dossier("".into())));
    }
}
