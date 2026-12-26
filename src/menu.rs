//! Le menu : on tape, ca lance. Applis, calculs, arret du PC.
use crate::{barre, calcul, commun::*, coque, dessin::*, systeme};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::core::Interface;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const INDEX_PRET: u32 = WM_APP + 2;
const COMPTES: &str = r"Software\Coquille\Lancements";
const LIGNE: i32 = 38;

#[derive(Clone, Debug)]
pub enum Cible { Raccourci(PathBuf), Appli(String) }
#[derive(Clone, Debug)]
pub struct Entree { pub nom: String, cle: String, cible: Cible, icone: isize }
#[derive(Clone)]
enum Ligne { Appli(usize), Calcul(String), Executer(String) }

struct Menu { index: Vec<Entree>, comptes: HashMap<String, u32>, saisie: String, lignes: Vec<Ligne>, choix: usize, haut: usize, ferme_a: std::time::Instant }

/// Minuscules sans accents : « ete » doit trouver « Été ».
pub fn simplifier(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c { 'à' | 'â' | 'ä' | 'á' | 'ã' => 'a', 'ç' => 'c', 'é' | 'è' | 'ê' | 'ë' => 'e', 'î' | 'ï' | 'í' => 'i', 'ô' | 'ö' | 'ó' => 'o', 'ù' | 'û' | 'ü' | 'ú' => 'u', _ => c }).collect()
}
/// Plus c'est petit, mieux c'est ; rien si le nom ne correspond pas.
pub fn note(cle: &str, q: &str) -> Option<u32> {
    if cle.starts_with(q) { return Some(0); }
    let mots: Vec<&str> = cle.split([' ', '-', '_', '.']).filter(|m| !m.is_empty()).collect();
    if mots.iter().any(|m| m.starts_with(q)) { return Some(1); }
    let initiales: String = mots.iter().filter_map(|m| m.chars().next()).collect();
    if q.len() > 1 && initiales.starts_with(q) { return Some(2); }
    if cle.contains(q) { return Some(3); }
    (q.contains(' ') && q.split_whitespace().all(|p| cle.contains(p))).then_some(4)
}

fn parcourir(d: &Path, v: &mut Vec<Entree>, profondeur: u32) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { if profondeur < 6 { parcourir(&p, v, profondeur + 1); } continue; }
        if !p.extension().is_some_and(|x| ["lnk", "url", "appref-ms", "exe"].iter().any(|y| x.eq_ignore_ascii_case(y))) { continue; }
        let nom = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let bas = simplifier(&nom);
        if bas.contains("uninstall") || bas.contains("desinstaller") { continue; }
        v.push(Entree { cle: bas, icone: coque::icone(&p, false, true, false), cible: Cible::Raccourci(p), nom });
    }
}
/// Les applis du Store n'ont pas de raccourci : on les lit dans le dossier virtuel « Applications ».
fn applis_store(v: &mut Vec<Entree>) -> windows::core::Result<()> {
    unsafe {
        let d: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let l: IEnumShellItems = d.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut un = [None];
            let mut n = 0;
            if l.Next(&mut un, Some(&mut n)).is_err() || n == 0 { return Ok(()); }
            let Some(i) = un[0].take() else { return Ok(()) };
            let lire = |f| i.GetDisplayName(f).ok().map(|p: windows::core::PWSTR| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s });
            let (Some(nom), Some(id)) = (lire(SIGDN_NORMALDISPLAY), lire(SIGDN_PARENTRELATIVEPARSING)) else { continue };
            if !id.contains('!') { continue; }
            let icone = SHGetIDListFromObject(&i).map_or(0, |p| { let r = coque::icone_pidl(p); CoTaskMemFree(Some(p as _)); r });
            v.push(Entree { cle: simplifier(&nom), nom, cible: Cible::Appli(id), icone });
        }
    }
}
fn indexer(h: HWND) {
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut v = vec![];
        for id in [&FOLDERID_Programs, &FOLDERID_CommonPrograms] { if let Some(d) = coque::dossier_connu(id) { parcourir(&d, &mut v, 0); } }
        let _ = applis_store(&mut v);
        v.sort_by(|a, b| a.cle.cmp(&b.cle));
        v.dedup_by(|a, b| a.cle == b.cle);
        let p = Box::into_raw(Box::new(v));
        if PostMessageW(HWND(h as *mut _), INDEX_PRET, WPARAM(0), LPARAM(p as isize)).is_err() { drop(Box::from_raw(p)); }
    });
}

const BOUTONS: [&str; 7] = ["Fichiers", "Réglages", "Verrouiller", "Session", "Veille", "Redémarrer", "Éteindre"];

impl Menu {
    fn chercher(&mut self) {
        let q = simplifier(self.saisie.trim());
        let compte = |e: &Entree| self.comptes.get(&e.cle).copied().unwrap_or(0);
        let mut l: Vec<(u32, u32, usize)> = self.index.iter().enumerate().filter_map(|(i, e)| {
            let n = if q.is_empty() { 0 } else { note(&e.cle, &q)? };
            Some((n, u32::MAX - compte(e), i))
        }).collect();
        l.sort();
        self.lignes = l.into_iter().map(|x| Ligne::Appli(x.2)).collect();
        if let Some(r) = calcul::calculer(&self.saisie) { self.lignes.insert(0, Ligne::Calcul(r)); }
        if !q.is_empty() { self.lignes.push(Ligne::Executer(self.saisie.trim().into())); }
        self.choix = 0; self.haut = 0;
    }
    fn lancer(&mut self, h: HWND, n: usize) {
        let Some(l) = self.lignes.get(n).cloned() else { return };
        cacher(h, self);
        match l {
            Ligne::Calcul(r) => copier_texte(h, &r),
            Ligne::Executer(s) => if !ouvrir(&s, "") {
                let ok = s.split_once(' ').is_some_and(|(p, a)| ouvrir(p, a));
                if !ok { message(h, &format!("Impossible d’ouvrir « {s} »."), MB_ICONINFORMATION); }
            },
            Ligne::Appli(i) => {
                let e = self.index[i].clone();
                let c = self.comptes.entry(e.cle.clone()).or_insert(0);
                *c += 1;
                reg_ecrire(COMPTES, &e.cle, &c.to_string());
                let ok = match &e.cible { Cible::Raccourci(p) => ouvrir(p, ""), Cible::Appli(id) => lancer_appli(id) };
                if !ok { message(h, &format!("« {} » n’a pas voulu démarrer.", e.nom), MB_ICONWARNING); }
            }
        }
    }
    fn visibles(&self, h: HWND, haut: i32) -> usize { ((haut - ech(h, 60 + 48)) / ech(h, LIGNE)).max(1) as usize }
    fn suivre(&mut self, v: usize) {
        if self.choix < self.haut { self.haut = self.choix; }
        if self.choix >= self.haut + v { self.haut = self.choix + 1 - v; }
    }
    fn dessiner(&self, h: HWND, t: &Toile) {
        let e = |v| ech(h, v);
        t.plein(cadre(0, 0, t.l, t.h), PANNEAU);
        t.arrondi(cadre(e(12), e(12), t.l - e(24), e(38)), FOND, e(10));
        let (s, c) = if self.saisie.is_empty() { ("Tapez pour chercher ou calculer".to_string(), DISCRET) } else { (format!("{}|", self.saisie), TEXTE) };
        t.texte(&s, cadre(e(24), e(12), t.l - e(48), e(38)), c, e(15), false, GAUCHE);
        if self.lignes.is_empty() { t.texte(if self.index.is_empty() { "Lecture des applications…" } else { "Rien trouvé" }, cadre(0, e(80), t.l, e(30)), DISCRET, e(13), false, CENTRE); }
        for (i, l) in self.lignes.iter().enumerate().skip(self.haut).take(self.visibles(h, t.h)) {
            let y = e(60) + (i - self.haut) as i32 * e(LIGNE);
            if i == self.choix { t.arrondi(cadre(e(12), y, t.l - e(24), e(LIGNE - 2)), CHOISI, e(8)); }
            let texte = |s: &str, g| t.texte(s, cadre(e(56), y, t.l - e(76), e(LIGNE - 2)), TEXTE, e(14), g, GAUCHE);
            match l {
                Ligne::Appli(n) => {
                    let a = &self.index[*n];
                    if a.icone != 0 { t.icone(a.icone, e(20), y + e(6), e(24)); } else {
                        t.arrondi(cadre(e(20), y + e(6), e(24), e(24)), SURVOL, e(6));
                        t.texte(&a.nom.chars().next().unwrap_or('?').to_uppercase().to_string(), cadre(e(20), y + e(6), e(24), e(24)), ACCENT, e(13), true, CENTRE);
                    }
                    texte(&a.nom, false);
                }
                Ligne::Calcul(r) => { t.texte("=", cadre(e(20), y, e(24), e(LIGNE - 2)), ACCENT, e(18), true, CENTRE); texte(&format!("{r}   (Entrée pour copier)"), true); }
                Ligne::Executer(s) => { t.texte("›", cadre(e(20), y, e(24), e(LIGNE - 2)), ACCENT, e(18), true, CENTRE); texte(&format!("Ouvrir « {s} »"), false); }
            }
        }
        t.plein(cadre(0, t.h - e(44), t.l, e(44)), FOND);
        let l = t.l / BOUTONS.len() as i32;
        for (i, b) in BOUTONS.iter().enumerate() { t.texte(b, cadre(i as i32 * l, t.h - e(44), l, e(44)), DISCRET, e(12), false, CENTRE); }
    }
}
fn lancer_appli(id: &str) -> bool {
    unsafe {
        let i = large(id);
        let r: windows::core::Result<u32> = (|| { let a: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?; let _ = CoAllowSetForegroundWindow(&a.cast::<windows::core::IUnknown>()?, None); a.ActivateApplication(ptr(&i), None, AO_NONE) })();
        r.is_ok()
    }
}
pub fn copier_texte(h: HWND, s: &str) {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        if OpenClipboard(h).is_err() { return; }
        let _ = EmptyClipboard();
        let t = large(s);
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, t.len() * 2) {
            std::ptr::copy_nonoverlapping(t.as_ptr(), GlobalLock(g) as *mut u16, t.len());
            let _ = GlobalUnlock(g);
            let _ = SetClipboardData(13, HANDLE(g.0));
        }
        let _ = CloseClipboard();
    }
}
fn cacher(h: HWND, m: &mut Menu) {
    m.ferme_a = std::time::Instant::now();
    unsafe { let _ = ShowWindow(h, SW_HIDE); }
}
pub fn basculer(h: HWND) {
    let Some(m) = etat::<Menu>(h) else { return };
    unsafe {
        if IsWindowVisible(h).as_bool() { cacher(h, m); return; }
        // Le clic sur la barre vient de fermer le menu : ne pas le rouvrir aussitot.
        if m.ferme_a.elapsed().as_millis() < 200 { return; }
        m.saisie.clear(); m.chercher();
        let e = barre::ecran();
        let mut t = e;
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut t as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let (l, ht) = (ech(h, 520).min(e.right), ech(h, 620).min(t.bottom - ech(h, 16)));
        let _ = SetWindowPos(h, HWND_TOPMOST, ech(h, 8), t.bottom - ht - ech(h, 8), l, ht, SWP_SHOWWINDOW);
        premier_plan(h);
        redessiner(h);
    }
}
/// Windows refuse le premier plan a qui n'a pas recu la derniere touche ; une touche fictive l'accorde.
fn premier_plan(h: HWND) {
    unsafe {
        if !SetForegroundWindow(h).as_bool() || GetForegroundWindow() != h {
            keybd_event(0xE8, 0, KEYBD_EVENT_FLAGS(0), 0); keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
            let _ = SetForegroundWindow(h);
        }
        let _ = SetFocus(h);
    }
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(s) = etat::<Menu>(h) else { return DefWindowProcW(h, m, w, l) };
    let mut r = RECT::default();
    let _ = GetClientRect(h, &mut r);
    let v = s.visibles(h, r.bottom);
    let ligne = |s: &Menu| { let y = point(l).1 - ech(h, 60); (y >= 0 && point(l).1 < r.bottom - ech(h, 44)).then(|| s.haut + (y / ech(h, LIGNE)) as usize).filter(|n| *n < s.lignes.len()) };
    match m {
        WM_PAINT => { peindre(h, |t| s.dessiner(h, t)); return LRESULT(0); }
        WM_ERASEBKGND => return LRESULT(1),
        INDEX_PRET => { s.index = *Box::from_raw(l.0 as *mut Vec<Entree>); s.chercher(); }
        WM_ACTIVATE if w.0 & 0xffff == 0 => cacher(h, s),
        WM_CHAR => {
            match char::from_u32(w.0 as u32) { Some('\u{8}') => { s.saisie.pop(); } Some(c) if !c.is_control() && s.saisie.len() < 200 => s.saisie.push(c), _ => return LRESULT(0) }
            s.chercher();
        }
        WM_KEYDOWN => {
            let fin = s.lignes.len().saturating_sub(1);
            match VIRTUAL_KEY(w.0 as u16) {
                VK_ESCAPE => cacher(h, s),
                VK_RETURN => s.lancer(h, s.choix),
                VK_DOWN => s.choix = (s.choix + 1).min(fin),
                VK_UP => s.choix = s.choix.saturating_sub(1),
                VK_NEXT => s.choix = (s.choix + v).min(fin),
                VK_PRIOR => s.choix = s.choix.saturating_sub(v),
                _ => return DefWindowProcW(h, m, w, l),
            }
            s.suivre(v);
        }
        WM_MOUSEWHEEL => s.haut = if (w.0 >> 16) as i16 > 0 { s.haut.saturating_sub(3) } else { (s.haut + 3).min(s.lignes.len().saturating_sub(v)) },
        WM_MOUSEMOVE => match ligne(s) { Some(n) if n != s.choix => s.choix = n, _ => return LRESULT(0) },
        WM_LBUTTONUP => {
            if let Some(n) = ligne(s) { s.lancer(h, n); } else if point(l).1 >= r.bottom - ech(h, 44) {
                cacher(h, s);
                match point(l).0 * BOUTONS.len() as i32 / r.right.max(1) {
                    0 => ouvrir_dossier("".as_ref()), 1 => reglages(h), 2 => systeme::verrouiller(), 3 => systeme::deconnecter(), 4 => systeme::veille(), 5 => systeme::redemarrer(), _ => systeme::eteindre(),
                }
            }
        }
        WM_CLOSE => cacher(h, s),
        _ => return DefWindowProcW(h, m, w, l),
    }
    redessiner(h);
    LRESULT(0)
}
/// L'appli Parametres est liee a explorer : on propose les outils classiques, qui marchent sans lui.
fn reglages(h: HWND) {
    let l = [("Panneau de configuration", "control.exe"), ("Paramètres Windows (selon la version)", "ms-settings:"), ("Affichage", "desk.cpl"), ("Son", "mmsys.cpl"), ("Réseau", "ncpa.cpl"), ("Programmes installés", "appwiz.cpl"), ("Périphériques", "devmgmt.msc"), ("Gestionnaire des tâches", "taskmgr.exe")];
    let noms: Vec<&str> = l.iter().map(|x| x.0).collect();
    if let Some(i) = crate::commun::menu(h, &noms) { if !ouvrir(l[i].1, "") { message(h, "Cet outil n’est pas disponible sur ce Windows.", MB_ICONINFORMATION); } }
}
pub fn creer_menu() -> HWND {
    let comptes = reg_valeurs(HKEY_CURRENT_USER, COMPTES).into_iter().filter_map(|(n, v)| Some((n, v.parse().ok()?))).collect();
    let m = Menu { index: vec![], comptes, saisie: String::new(), lignes: vec![], choix: 0, haut: 0, ferme_a: std::time::Instant::now() - std::time::Duration::from_secs(1) };
    let h = creer(Forme { classe: "CoquilleMenu", titre: "Menu Coquille", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW, style: WS_POPUP, cadre: cadre(0, 0, 520, 620), double_clic: false }, procedure, m);
    habiller(h);
    indexer(h);
    h
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recherche() {
        assert_eq!(simplifier("Éditeur À Façon"), "editeur a facon");
        assert_eq!(note("visual studio code", "vis"), Some(0));
        assert_eq!(note("visual studio code", "code"), Some(1));
        assert_eq!(note("visual studio code", "vsc"), Some(2));
        assert_eq!(note("visual studio code", "tudi"), Some(3));
        assert_eq!(note("visual studio code", "ode vis"), Some(4));
        assert_eq!(note("visual studio code", "word"), None);
    }
}
