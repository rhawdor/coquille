//! La recherche, au centre de l'ecran : on tape, ca lance. Applis, calculs, commandes.
use crate::{barre, calcul, commun::*, coque, dessin::*};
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
const LIGNE: i32 = 40;
const CHAMP: i32 = 58;
const LIGNES: usize = 9;

#[derive(Clone, Debug)]
pub enum Cible { Raccourci(PathBuf), Appli(String), Reglages, Fichiers }
#[derive(Clone, Debug)]
pub struct Entree { pub nom: String, pub cle: String, cible: Cible, icone: isize }
impl Entree {
    pub fn symbole(&self) -> Option<&'static str> { match self.cible { Cible::Reglages => Some(crate::lisse::ENGRENAGE), Cible::Fichiers => Some(crate::lisse::DOSSIER), _ => None } }
    /// L'adresse que le Shell comprend, pour lui demander une grande icone.
    pub fn adresse(&self) -> Option<std::ffi::OsString> { match &self.cible { Cible::Raccourci(p) => Some(p.into()), Cible::Appli(id) => Some(format!("shell:AppsFolder\\{id}").into()), Cible::Reglages | Cible::Fichiers => None } }
}
#[derive(Clone)]
enum Ligne { Appli(usize), Calcul(String), Executer(String) }

struct Menu { index: Vec<Entree>, comptes: HashMap<String, u32>, saisie: String, lignes: Vec<Ligne>, choix: usize, haut: usize, ferme_a: std::time::Instant, grille: HWND, pret: bool }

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
        // Ces raccourcis de Windows menent a l'Explorateur ; leur nom sur le disque est toujours en anglais.
        if ["file explorer", "control panel", "administrative tools", "this pc", "computer"].contains(&bas.as_str()) { continue; }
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
            // L'appli Parametres ne s'affiche pas sans explorer : les notres prennent sa place.
            if id.to_lowercase().contains("immersivecontrolpanel") { continue; }
            let icone = SHGetIDListFromObject(&i).map_or(0, |p| { let r = coque::icone_pidl(p); CoTaskMemFree(Some(p as _)); r });
            v.push(Entree { cle: simplifier(&nom), nom, cible: Cible::Appli(id), icone });
        }
    }
}
fn indexer(h: HWND) {
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut v = vec![Entree { cle: "reglages parametres settings".into(), nom: "Réglages".into(), cible: Cible::Reglages, icone: 0 }, Entree { cle: "fichiers explorateur dossiers".into(), nom: "Fichiers".into(), cible: Cible::Fichiers, icone: 0 }];
        for id in [&FOLDERID_Programs, &FOLDERID_CommonPrograms] { if let Some(d) = coque::dossier_connu(id) { parcourir(&d, &mut v, 0); } }
        let _ = applis_store(&mut v);
        v.sort_by(|a, b| a.cle.cmp(&b.cle));
        v.dedup_by(|a, b| a.cle == b.cle);
        let p = Box::into_raw(Box::new(v));
        if PostMessageW(HWND(h as *mut _), INDEX_PRET, WPARAM(0), LPARAM(p as isize)).is_err() { drop(Box::from_raw(p)); }
    });
}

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
        if q.is_empty() { self.lignes.clear(); }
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
            Ligne::Appli(i) => self.demarrer(h, i),
        }
    }
    fn demarrer(&mut self, h: HWND, i: usize) {
        let Some(e) = self.index.get(i).cloned() else { return };
        let c = self.comptes.entry(e.cle.clone()).or_insert(0);
        *c += 1;
        reg_ecrire(COMPTES, &e.cle, &c.to_string());
        let ok = match &e.cible { Cible::Raccourci(p) => ouvrir(p, ""), Cible::Appli(id) => lancer_appli(id), Cible::Reglages => { crate::centre::ouvrir_reglages("affichage"); true } Cible::Fichiers => { ouvrir_dossier("".as_ref()); true } };
        if !ok { message(h, &format!("« {} » n’a pas voulu démarrer.", e.nom), MB_ICONWARNING); }
    }
    fn visibles(&self) -> usize { self.lignes.len().clamp(1, LIGNES) }
    /// La fenetre n'est jamais plus haute que ses resultats.
    fn ajuster(&self, h: HWND) {
        let n = if self.lignes.is_empty() { 0 } else { self.visibles() as i32 };
        let (e, l) = (barre::ecran(), ech(h, 640).min(barre::ecran().right));
        let ht = ech(h, CHAMP) + if n > 0 { n * ech(h, LIGNE) + ech(h, 12) } else { 0 };
        unsafe { let _ = SetWindowPos(h, HWND_TOPMOST, (e.right - l) / 2, (e.bottom / 5).min((e.bottom - ht) / 2).max(0), l, ht, SWP_NOACTIVATE); }
    }
    fn suivre(&mut self, v: usize) {
        if self.choix < self.haut { self.haut = self.choix; }
        if self.choix >= self.haut + v { self.haut = self.choix + 1 - v; }
    }
    fn dessiner(&self, h: HWND, t: &Toile) {
        let e = |v| ech(h, v);
        t.plein(cadre(0, 0, t.l, t.h), PANNEAU);
        t.loupe(e(20), e(CHAMP - 20) / 2, e(20), DISCRET);
        let (s, c) = if self.saisie.is_empty() { (if !self.pret { "Lecture des applications…" } else { "Rechercher ou calculer" }.to_string(), DISCRET) } else { (format!("{}|", self.saisie), TEXTE) };
        t.texte(&s, cadre(e(54), 0, t.l - e(74), e(CHAMP)), c, e(22), false, GAUCHE);
        if !self.lignes.is_empty() { t.plein(cadre(0, e(CHAMP) - 1, t.l, 1), SURVOL); }
        for (i, l) in self.lignes.iter().enumerate().skip(self.haut).take(self.visibles()) {
            let y = e(CHAMP + 6) + (i - self.haut) as i32 * e(LIGNE);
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
/// Depuis le Dock : toutes les applis, en grandes icones.
pub fn tout_montrer(h: HWND) { if let Some(m) = etat::<Menu>(h) { crate::grille::basculer(m.grille); } }
pub fn index(h: HWND) -> &'static [Entree] { etat::<Menu>(h).map_or(&[], |m| &m.index) }
pub fn demarrer(h: HWND, i: usize) { if let Some(m) = etat::<Menu>(h) { m.demarrer(h, i); } }
pub fn basculer(h: HWND) {
    let Some(m) = etat::<Menu>(h) else { return };
    unsafe {
        if IsWindowVisible(h).as_bool() { cacher(h, m); return; }
        // Le clic sur la barre vient de fermer le menu : ne pas le rouvrir aussitot.
        if m.ferme_a.elapsed().as_millis() < 200 { return; }
        m.saisie.clear(); m.chercher(); m.ajuster(h);
        let _ = ShowWindow(h, SW_SHOW);
        premier_plan(h);
        redessiner(h);
    }
}
/// Windows refuse le premier plan a qui n'a pas recu la derniere touche ; une touche fictive l'accorde.
pub fn premier_plan(h: HWND) {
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
    let v = s.visibles();
    let ligne = |s: &Menu| { let y = point(l).1 - ech(h, CHAMP + 6); (y >= 0).then(|| s.haut + (y / ech(h, LIGNE)) as usize).filter(|n| *n < s.lignes.len()) };
    match m {
        WM_PAINT => { peindre(h, |t| s.dessiner(h, t)); return LRESULT(0); }
        WM_ERASEBKGND => return LRESULT(1),
        INDEX_PRET => { s.index = *Box::from_raw(l.0 as *mut Vec<Entree>); s.pret = true; s.chercher(); s.ajuster(h); crate::grille::actualiser(s.grille); }
        WM_ACTIVATE if w.0 & 0xffff == 0 => cacher(h, s),
        WM_CHAR => {
            match char::from_u32(w.0 as u32) { Some('\u{8}') => { s.saisie.pop(); } Some(c) if !c.is_control() && s.saisie.len() < 200 => s.saisie.push(c), _ => return LRESULT(0) }
            s.chercher(); s.ajuster(h);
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
            if let Some(n) = ligne(s) { s.lancer(h, n); }
        }
        WM_CLOSE => cacher(h, s),
        _ => return DefWindowProcW(h, m, w, l),
    }
    redessiner(h);
    LRESULT(0)
}
pub fn creer_menu() -> HWND {
    let comptes = reg_valeurs(HKEY_CURRENT_USER, COMPTES).into_iter().filter_map(|(n, v)| Some((n, v.parse().ok()?))).collect();
    let m = Menu { index: vec![], comptes, saisie: String::new(), lignes: vec![], choix: 0, haut: 0, ferme_a: std::time::Instant::now() - std::time::Duration::from_secs(1), grille: HWND::default(), pret: false };
    let h = creer(Forme { classe: "CoquilleMenu", titre: "Menu Coquille", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW, style: WS_POPUP, cadre: cadre(0, 0, 520, 620), double_clic: false }, procedure, m);
    habiller(h);
    if let Some(m) = etat::<Menu>(h) { m.grille = crate::grille::creer_grille(h); }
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
