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
}
/// Execute avec les fenetres de progression et de conflit de Windows. Bloquant.
pub fn executer(op: &Operation, proprio: HWND, muet: bool) -> windows::core::Result<()> {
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
        executer(&Operation::Detruire(vec![d.clone()]), nul, true).unwrap();
        assert!(!d.exists());
        std::fs::remove_dir_all(&b).unwrap();
    }
}
