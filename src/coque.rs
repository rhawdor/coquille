//! Ce qu'on emprunte au Shell de Windows : icones, clic droit natif, copies, corbeille.
use crate::commun::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use windows::core::{Interface, PCSTR, PSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Icone d'un chemin. `par_type` evite d'ouvrir le fichier (rapide, meme sur un reseau lent).
pub fn icone(chemin: &Path, dossier: bool, grande: bool, par_type: bool) -> isize {
    let c = large(chemin);
    let mut i = SHFILEINFOW::default();
    let mut f = SHGFI_ICON | if grande { SHGFI_LARGEICON } else { SHGFI_SMALLICON };
    if par_type { f |= SHGFI_USEFILEATTRIBUTES; }
    let a = if dossier { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    unsafe { SHGetFileInfoW(ptr(&c), a, Some(&mut i), std::mem::size_of::<SHFILEINFOW>() as u32, f); }
    i.hIcon.0 as isize
}
pub fn icone_pidl(p: *const ITEMIDLIST) -> isize {
    let mut i = SHFILEINFOW::default();
    unsafe { SHGetFileInfoW(windows::core::PCWSTR(p as *const u16), FILE_ATTRIBUTE_NORMAL, Some(&mut i), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_PIDL); }
    i.hIcon.0 as isize
}
pub fn dossier_connu(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub type Pixels = (Vec<u32>, i32, i32);
/// Grande icone, ou apercu du contenu pour une photo ou une video. Peut etre lent : a appeler d'un fil a part.
pub fn vignette(chemin: &std::ffi::OsStr, t: i32, icone: bool) -> Option<Pixels> {
    let v = lire_vignette(chemin, t, icone)?;
    // Windows entoure d'un cadre les vieilles icones trop petites ; a 48 pixels, elles viennent sans.
    if icone && t > 48 && encadree(&v) { return lire_vignette(chemin, 48, true).or(Some(v)); }
    Some(v)
}
fn encadree((px, l, h): &Pixels) -> bool {
    let a = |x: i32, y: i32| px[(y * l + x) as usize] >> 24;
    *l > 16 && *h > 16 && [(0, 0), (l - 1, 0), (0, h - 1), (l - 1, h - 1)].iter().all(|(x, y)| a(*x, *y) > 0) && [(3, 3), (l - 4, 3), (3, h - 4), (l - 4, h - 4)].iter().all(|(x, y)| a(*x, *y) == 0)
}
fn lire_vignette(chemin: &std::ffi::OsStr, t: i32, icone: bool) -> Option<Pixels> {
    use windows::Win32::Graphics::Gdi::*;
    let c = large(chemin);
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(ptr(&c), None).ok()?;
        let b = f.GetImage(SIZE { cx: t, cy: t }, if icone { SIIGBF_ICONONLY } else { SIIGBF_RESIZETOFIT }).ok()?;
        let mut i = BITMAP::default();
        GetObjectW(b, std::mem::size_of::<BITMAP>() as i32, Some(&mut i as *mut _ as _));
        let (l, h) = (i.bmWidth, i.bmHeight.abs());
        let mut px = vec![0u32; (l * h).max(0) as usize];
        let mut e = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: l, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let dc = CreateCompatibleDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(px.as_mut_ptr() as _), &mut e, DIB_RGB_COLORS);
        let _ = DeleteDC(dc); let _ = DeleteObject(b);
        if px.iter().all(|p| *p == 0) { return None; }
        // Une couleur plus forte que sa transparence : l'image n'est pas « premultipliee », il faut le faire.
        if px.iter().any(|p| { let a = p >> 24; a > 0 && (p >> 16 & 255 > a || p >> 8 & 255 > a || p & 255 > a) }) {
            for p in &mut px { let a = *p >> 24; let c = |d: u32| (*p >> d & 255) * a / 255 << d; *p = a << 24 | c(16) | c(8) | c(0); }
        }
        // Certains apercus n'ont pas de transparence du tout : sans cela, ils seraient invisibles.
        if px.iter().all(|p| p >> 24 == 0) { for p in &mut px { *p |= 0xFF00_0000; } }
        (n > 0).then_some((px, l, h))
    }
}

/// Lit « numero, tabulation, adresse » par ligne et ecrit les images. Dans un processus a part : Windows y garde
/// toutes ses grandes icones en memoire, et une extension fragile ne peut pas faire tomber la session.
pub fn servir_vignettes(t: i32) {
    use std::io::{BufRead, Write};
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    let mut s = std::io::stdout().lock();
    for l in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Some((n, (px, l, h))) = l.split_once('\t').and_then(|(n, a)| Some((n.parse::<i32>().ok()?, vignette(a.as_ref(), t, true)?))) else { continue };
        let mut o: Vec<u8> = [n, l, h].iter().flat_map(|v| v.to_le_bytes()).collect();
        o.extend(px.iter().flat_map(|p| p.to_le_bytes()));
        if s.write_all(&o).and_then(|_| s.flush()).is_err() { return; }
    }
}
/// Rend chaque image a `recu` des qu'elle arrive. Bloquant.
pub fn demander_vignettes(v: Vec<(usize, std::ffi::OsString)>, t: i32, mut recu: impl FnMut(usize, Pixels)) -> std::io::Result<()> {
    use std::{io::{Read, Write}, process::*};
    let mut e = Command::new(moi()).args(["--vignettes", &t.to_string()]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (mut vers, mut de) = (e.stdin.take().unwrap(), e.stdout.take().unwrap());
    // Deux fils : ecrire tout avant de lire bloquerait des que les tuyaux sont pleins.
    std::thread::spawn(move || { for (n, a) in v { if writeln!(vers, "{n}\t{}", a.to_string_lossy()).is_err() { return; } } });
    let mut t = [0u8; 12];
    while de.read_exact(&mut t).is_ok() {
        let i = |k: usize| i32::from_le_bytes(t[k..k + 4].try_into().unwrap());
        let (n, l, h) = (i(0), i(4), i(8));
        if !(1..=1024).contains(&l) || !(1..=1024).contains(&h) { break; }
        let mut o = vec![0u8; (l * h * 4) as usize];
        de.read_exact(&mut o)?;
        recu(n as usize, (o.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect(), l, h));
    }
    drop(de);
    e.wait().map(|_| ())
}

// ---- corbeille ----
/// La corbeille est un dossier virtuel, reparti sur tous les disques : seul le Shell sait la lire.
pub const CORBEILLE: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
pub struct Jete { pub nom: String, pub chemin: PathBuf, pub origine: String, pub taille: u64, pub date: u64 }
fn jetes(mut f: impl FnMut(&IShellItem, PathBuf)) -> windows::core::Result<()> {
    unsafe {
        let d: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let l: IEnumShellItems = d.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut un = [None];
            let mut n = 0;
            if l.Next(&mut un, Some(&mut n)).is_err() || n == 0 { return Ok(()); }
            let Some(i) = un[0].take() else { return Ok(()) };
            if let Ok(p) = i.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) { let c = PathBuf::from(p.to_string().unwrap_or_default()); CoTaskMemFree(Some(p.0 as _)); f(&i, c); }
        }
    }
}
pub fn lire_corbeille() -> windows::core::Result<Vec<Jete>> {
    use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
    const DEPLACE: windows::core::GUID = windows::core::GUID::from_u128(0x9b174b33_40ff_11d2_a27e_00c04fc30871);
    const TAILLE: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac), pid: 12 };
    let mut v = vec![];
    jetes(|i, chemin| unsafe {
        let texte = |p: windows::core::PWSTR| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s };
        let mut nom = i.GetDisplayName(SIGDN_NORMALDISPLAY).map(texte).unwrap_or_default();
        // Selon les Windows, ce nom est parfois le chemin d'origine en entier.
        if let Some((_, fin)) = nom.rsplit_once('\\') { nom = fin.to_string(); }
        // Windows peut cacher les extensions ; le nom de stockage, lui, les garde.
        if let Some(x) = chemin.extension().map(|x| format!(".{}", x.to_string_lossy())) { if !nom.to_lowercase().ends_with(&x.to_lowercase()) { nom += &x; } }
        let k = i.cast::<IShellItem2>().ok();
        let k = k.as_ref();
        let origine = k.and_then(|k| k.GetString(&PROPERTYKEY { fmtid: DEPLACE, pid: 2 }).ok()).map(texte).unwrap_or_default();
        let date = k.and_then(|k| k.GetFileTime(&PROPERTYKEY { fmtid: DEPLACE, pid: 3 }).ok()).map_or(0, |d| (d.dwHighDateTime as u64) << 32 | d.dwLowDateTime as u64);
        let taille = k.and_then(|k| k.GetUInt64(&TAILLE).ok()).unwrap_or(0);
        v.push(Jete { nom, chemin, origine, taille, date });
    })?;
    Ok(v)
}
/// Remet a leur place (ou detruit) des elements de la corbeille, avec les fenetres de Windows si besoin. Bloquant.
pub fn agir_corbeille(chemins: &[PathBuf], restaurer: bool, h: HWND) -> windows::core::Result<()> {
    let mut r = Ok(());
    jetes(|i, c| {
        if !chemins.contains(&c) { return; }
        let un = || -> windows::core::Result<()> { unsafe {
            let m: IContextMenu = i.BindToHandler(None, &BHID_SFUIObject)?;
            let p = CreatePopupMenu()?;
            let _ = m.QueryContextMenu(p, 0, 1, 0x7fff, CMF_NORMAL);
            // 0x100 : ne rendre la main qu'une fois le travail fini.
            let k = CMINVOKECOMMANDINFO { cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32, fMask: 0x100, hwnd: h, lpVerb: if restaurer { windows::core::s!("undelete") } else { windows::core::s!("delete") }, nShow: SW_SHOWNORMAL.0, ..Default::default() };
            let x = m.InvokeCommand(&k);
            let _ = DestroyMenu(p);
            x
        } };
        if let Err(e) = un() { r = Err(e); }
    })?;
    r
}

// ---- clic droit natif ----
thread_local! { static ACTIF: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) }; }

unsafe extern "system" fn hote(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(m, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        // Les sous-menus (Envoyer vers, Ouvrir avec) se remplissent par ces messages.
        if let Some(c) = ACTIF.with(|a| a.borrow().clone()) {
            if let Ok(c3) = c.cast::<IContextMenu3>() {
                let mut r = LRESULT(0);
                if c3.HandleMenuMsg2(m, w, l, Some(&mut r)).is_ok() { return r; }
            } else if c.HandleMenuMsg(m, w, l).is_ok() { return LRESULT(0); }
        }
    }
    DefWindowProcW(h, m, w, l)
}

/// Affiche le vrai menu de Windows. Rend le verbe quand c'est a nous d'agir (renommer).
pub fn menu_fichiers(chemins: &[PathBuf]) -> Option<String> {
    unsafe {
        let mut pidls: Vec<*mut ITEMIDLIST> = vec![];
        for c in chemins {
            let t = large(c);
            let mut p = std::ptr::null_mut();
            if SHParseDisplayName(ptr(&t), None, &mut p, 0, None).is_ok() { pidls.push(p); }
        }
        let r = (|| {
            let parent: IShellFolder = SHBindToParent(*pidls.first()?, None).ok()?;
            let enfants: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| ILFindLastID(*p) as *const _).collect();
            let hote = creer(Forme { classe: "CoquilleHoteMenu", titre: "", ex: WS_EX_TOOLWINDOW, style: WS_POPUP, cadre: RECT::default(), double_clic: false }, hote, ());
            let c: IContextMenu = parent.GetUIObjectOf(hote, &enfants, None).ok()?;
            let m = CreatePopupMenu().ok()?;
            let _ = c.QueryContextMenu(m, 0, 1, 0x7fff, CMF_NORMAL | CMF_CANRENAME);
            ACTIF.with(|a| *a.borrow_mut() = c.cast().ok());
            let p = souris();
            let _ = SetForegroundWindow(hote);
            let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, hote, None).0;
            ACTIF.with(|a| *a.borrow_mut() = None);
            let _ = DestroyMenu(m);
            let mut verbe = None;
            if n > 0 {
                let mut t = [0u16; 128];
                if c.GetCommandString(n as usize - 1, GCS_VERBW, None, PSTR(t.as_mut_ptr() as *mut u8), 128).is_ok() { verbe = Some(etroit(&t).to_lowercase()); }
                if verbe.as_deref() != Some("rename") {
                    let i = CMINVOKECOMMANDINFO {
                        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd: hote,
                        lpVerb: PCSTR((n as usize - 1) as *const u8), nShow: SW_SHOWNORMAL.0, ..Default::default()
                    };
                    let _ = c.InvokeCommand(&i);
                }
            }
            verbe
        })();
        for p in pidls { CoTaskMemFree(Some(p as _)); }
        r
    }
}
pub fn proprietes(chemin: &Path) {
    let c = large(chemin);
    unsafe { let _ = SHObjectProperties(None, SHOP_FILEPATH, ptr(&c), None); }
}

// ---- operations sur les fichiers ----
#[derive(Clone, Debug)]
pub enum Operation {
    Copier(Vec<PathBuf>, PathBuf),
    Deplacer(Vec<PathBuf>, PathBuf),
    Corbeille(Vec<PathBuf>),
    Detruire(Vec<PathBuf>),
    Renommer(PathBuf, String),
    Restaurer(Vec<PathBuf>),
    /// Detruire ce qui est deja dans la corbeille.
    Oublier(Vec<PathBuf>),
}
/// Execute avec les fenetres de progression et de conflit de Windows. Bloquant.
pub fn executer(op: &Operation, proprio: HWND, muet: bool) -> windows::core::Result<()> {
    match op { Operation::Restaurer(v) => return agir_corbeille(v, true, proprio), Operation::Oublier(v) => return agir_corbeille(v, false, proprio), _ => {} }
    unsafe {
        let o: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        let element = |p: &Path| -> windows::core::Result<IShellItem> { let t = large(p); SHCreateItemFromParsingName(ptr(&t), None) };
        // NOCONFIRMMKDIR | WANTNUKEWARNING : prevenir quand la corbeille ne peut pas prendre le fichier.
        let mut f = FILEOPERATION_FLAGS(0x0200 | 0x4000);
        if muet { f |= FILEOPERATION_FLAGS(0x0004 | 0x0010 | 0x0400); }
        match op {
            Operation::Corbeille(_) => f |= FILEOPERATION_FLAGS(0x0040 | 0x0008_0000),
            Operation::Detruire(_) => {}
            // Coller dans le dossier d'origine doit creer une copie, pas se plaindre.
            Operation::Copier(s, d) if s.iter().all(|p| p.parent() == Some(d)) => f |= FILEOPERATION_FLAGS(0x0040 | 0x0008),
            _ => f |= FILEOPERATION_FLAGS(0x0040),
        }
        o.SetOperationFlags(f)?;
        if !proprio.is_invalid() { o.SetOwnerWindow(proprio)?; }
        match op {
            Operation::Copier(s, d) => { let d = element(d)?; for p in s { o.CopyItem(&element(p)?, &d, None, None)?; } }
            Operation::Deplacer(s, d) => { let d = element(d)?; for p in s { o.MoveItem(&element(p)?, &d, None, None)?; } }
            Operation::Corbeille(s) | Operation::Detruire(s) => for p in s { o.DeleteItem(&element(p)?, None)?; },
            Operation::Restaurer(_) | Operation::Oublier(_) => {}
            Operation::Renommer(p, n) => { let n = large(n); o.RenameItem(&element(p)?, ptr(&n), None)?; }
        }
        o.PerformOperations()
    }
}
/// Meme chose sans figer l'interface. `h` recoit `msg` a la fin.
pub fn executer_a_cote(op: Operation, h: HWND, msg: u32) {
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let h = HWND(h as *mut _);
        if let Err(e) = executer(&op, h, false) {
            // 0x80270000 et 0x800704C7 : la personne a annule, ce n'est pas une erreur.
            if e.code().0 as u32 != 0x8027_0000 && e.code().0 as u32 != 0x8007_04C7 { message(h, &format!("L’opération a échoué : {}", e.message()), MB_ICONWARNING); }
        }
        let _ = PostMessageW(h, msg, WPARAM(0), LPARAM(0));
        CoUninitialize();
    });
}

/// Surveille un dossier et envoie `msg` (wParam = `jeton`) a chaque changement, tant que la fenetre vit.
pub fn surveiller(dossier: PathBuf, h: HWND, msg: u32, jeton: usize, encore: impl Fn() -> bool + Send + 'static) {
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let c = large(&dossier);
        let Ok(s) = FindFirstChangeNotificationW(ptr(&c), false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE) else { return };
        let h = HWND(h as *mut _);
        while encore() && IsWindow(h).as_bool() {
            if windows::Win32::System::Threading::WaitForSingleObject(HANDLE(s.0), 1500) == WAIT_OBJECT_0 {
                // Une copie de mille fichiers ne doit pas faire mille relectures.
                std::thread::sleep(std::time::Duration::from_millis(150));
                let _ = PostMessageW(h, msg, WPARAM(jeton), LPARAM(0));
                if FindNextChangeNotification(s).is_err() { break; }
            }
        }
        let _ = FindCloseChangeNotification(s);
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    // Wine ne sait pas faire IFileOperation : cet essai compte sur un vrai Windows (integration continue).
    #[test]
    fn copies_et_corbeille() {
        if std::env::var("COQUILLE_WINE").is_ok() { return; }
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        let b = std::env::temp_dir().join(format!("coquille-essai-{}", std::process::id()));
        let d = b.join("dest");
        std::fs::create_dir_all(&d).unwrap();
        let a = b.join("été.txt");
        std::fs::write(&a, "x").unwrap();
        let nul = HWND::default();
        executer(&Operation::Copier(vec![a.clone()], d.clone()), nul, true).unwrap();
        assert!(d.join("été.txt").exists() && a.exists());
        executer(&Operation::Copier(vec![a.clone()], b.clone()), nul, true).unwrap();
        assert_eq!(std::fs::read_dir(&b).unwrap().count(), 3);
        executer(&Operation::Renommer(a.clone(), "hiver.txt".into()), nul, true).unwrap();
        let v = b.join("hiver.txt");
        assert!(v.exists() && !a.exists());
        executer(&Operation::Corbeille(vec![v.clone()]), nul, true).unwrap();
        assert!(!v.exists());
        let trouver = || lire_corbeille().unwrap().into_iter().find(|j| j.nom == "hiver.txt" && j.origine.contains(&format!("coquille-essai-{}", std::process::id())));
        let j = trouver().expect("dans la corbeille");
        assert!(j.date > 0 && j.taille == 1, "{} {}", j.date, j.taille);
        executer(&Operation::Restaurer(vec![j.chemin]), nul, true).unwrap();
        assert!(v.exists() && trouver().is_none());
        executer(&Operation::Detruire(vec![d.clone()]), nul, true).unwrap();
        assert!(!d.exists());
        std::fs::remove_dir_all(&b).unwrap();
    }
}
