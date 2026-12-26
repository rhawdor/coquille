//! Le gestionnaire de fichiers. Chaque fenetre est un processus : si une extension tierce plante, elle seule tombe.
use crate::{commun::*, coque::{self, Operation}, dessin::*, menu::simplifier};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicUsize, Ordering}, Arc};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::{Com::*, DataExchange::*, Memory::*, Ole::*, Time::*};
use windows::Win32::UI::Controls::{EM_SETSEL, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const LU: u32 = WM_APP + 1;
const CHANGE: u32 = WM_APP + 2;
const VALIDER: u32 = WM_APP + 3;
const ANNULER: u32 = WM_APP + 4;
const COTE: i32 = 190;
const ENTETE: i32 = 112;
const RANG: i32 = 28;
const PIED: i32 = 26;
const FEUX: i32 = 84;

#[derive(Clone, Debug, PartialEq)]
pub struct Fiche { pub nom: String, pub chemin: PathBuf, pub dossier: bool, pub taille: u64, pub date: u64, pub cache: bool }
struct Lecture { jeton: usize, fiches: Result<Vec<Fiche>, String> }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tri { Nom, Date, Taille }

struct Onglet { chemin: PathBuf, avant: Vec<PathBuf>, apres: Vec<PathBuf>, fiches: Vec<Fiche>, vues: Vec<usize>, choisies: HashSet<PathBuf>, curseur: usize, ancre: usize, haut: usize, filtre: String, erreur: String, charge: bool, viser: Option<PathBuf> }
#[derive(Clone, Copy, PartialEq)]
enum Champ { Chemin, Nom }
struct Fenetre {
    onglets: Vec<Onglet>, actif: usize, tri: (Tri, bool), caches: bool, jeton: usize, veille: Arc<AtomicUsize>,
    cotes: Vec<(String, PathBuf)>, icones: HashMap<String, isize>, champ: HWND, genre: Option<Champ>, survol: Option<Cible>, glisse: Option<(i32, i32)>, a_reduire: Option<usize>, suivi: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cible { Feu(usize), Onglet(usize), FermerOnglet(usize), Plus, Retour, Suite, Parent, Chemin, Cote(usize), Colonne(Tri), Rang(usize), Vide }

fn onglet(chemin: PathBuf) -> Onglet {
    Onglet { chemin, avant: vec![], apres: vec![], fiches: vec![], vues: vec![], choisies: HashSet::new(), curseur: 0, ancre: 0, haut: 0, filtre: String::new(), erreur: String::new(), charge: true, viser: None }
}
/// Ordre humain : « photo 2 » avant « photo 10 ».
pub fn comparer(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (large(a), large(b));
    unsafe { StrCmpLogicalW(ptr(&a), ptr(&b)) }.cmp(&0)
}
pub fn trier(v: &mut [Fiche], (t, inverse): (Tri, bool)) {
    v.sort_by(|a, b| b.dossier.cmp(&a.dossier).then_with(|| {
        let o = match t { Tri::Nom => comparer(&a.nom, &b.nom), Tri::Date => a.date.cmp(&b.date), Tri::Taille => a.taille.cmp(&b.taille) };
        if inverse { o.reverse() } else { o }.then_with(|| comparer(&a.nom, &b.nom))
    }));
}
pub fn taille_lisible(o: u64) -> String {
    let mut v = o as f64;
    let mut u = 0;
    while v >= 1023.5 && u < 5 { v /= 1024.0; u += 1; }
    let n = ["o", "Ko", "Mo", "Go", "To", "Po"][u];
    if u == 0 || v >= 99.95 { format!("{v:.0} {n}") } else { format!("{v:.1} {n}").replace('.', ",") }
}
fn date_lisible(d: u64) -> String {
    if d == 0 { return String::new(); }
    let f = FILETIME { dwLowDateTime: d as u32, dwHighDateTime: (d >> 32) as u32 };
    let (mut u, mut s) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe { if FileTimeToSystemTime(&f, &mut u).is_err() || SystemTimeToTzSpecificLocalTime(None, &u, &mut s).is_err() { return String::new(); } }
    format!("{:02}/{:02}/{} {:02}:{:02}", s.wDay, s.wMonth, s.wYear, s.wHour, s.wMinute)
}
fn lecteurs() -> Vec<Fiche> {
    unsafe {
        let m = GetLogicalDrives();
        (0..26).filter(|i| m >> i & 1 == 1).map(|i| {
            let r = format!("{}:\\", (b'A' + i as u8) as char);
            let c = large(&r);
            let mut n = [0u16; 64];
            // Un lecteur reseau absent peut repondre au bout de 20 secondes : on ne l'interroge pas.
            let lent = GetDriveTypeW(ptr(&c)) == 4;
            if !lent { let _ = GetVolumeInformationW(ptr(&c), Some(&mut n), None, None, None, None); }
            let e = etroit(&n);
            Fiche { nom: if e.is_empty() { r.clone() } else { format!("{e} ({})", &r[..2]) }, chemin: r.into(), dossier: true, taille: 0, date: 0, cache: false }
        }).collect()
    }
}
pub fn lire_dossier(p: &Path) -> Result<Vec<Fiche>, String> {
    use std::os::windows::fs::MetadataExt;
    if p.as_os_str().is_empty() { return Ok(lecteurs()); }
    let l = std::fs::read_dir(p).map_err(|e| match e.kind() { std::io::ErrorKind::PermissionDenied => "Accès refusé à ce dossier.".to_string(), std::io::ErrorKind::NotFound => "Ce dossier n’existe pas ou plus.".into(), _ => format!("Lecture impossible : {e}") })?;
    Ok(l.flatten().filter_map(|e| {
        // Sous Windows, ces informations viennent avec la liste : aucun acces disque de plus.
        let m = e.metadata().ok()?;
        let a = m.file_attributes();
        Some(Fiche { nom: e.file_name().to_string_lossy().into_owned(), chemin: e.path(), dossier: a & 0x10 != 0, taille: m.file_size(), date: m.last_write_time(), cache: a & 6 != 0 })
    }).collect())
}
/// Cree « Nouveau dossier », « Nouveau dossier (2) »…
pub fn nouveau_dossier(d: &Path) -> Option<PathBuf> {
    (1..1000).map(|i| d.join(if i == 1 { "Nouveau dossier".into() } else { format!("Nouveau dossier ({i})") })).find_map(|p| match std::fs::create_dir(&p) {
        Ok(()) => Some(Some(p)), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None, Err(_) => Some(None),
    }).flatten()
}
/// Meme disque : on deplace vite ; la question se pose sinon.
fn deplacer_ou_copier(h: HWND, v: Vec<PathBuf>, d: PathBuf) {
    if d.as_os_str().is_empty() || v.iter().all(|p| p.parent() == Some(&d)) || v.iter().any(|p| d.starts_with(p)) { return; }
    match menu(h, &["Déplacer ici", "Copier ici", "", "Annuler"]) {
        Some(0) => coque::executer_a_cote(Operation::Deplacer(v, d), h, CHANGE),
        Some(1) => coque::executer_a_cote(Operation::Copier(v, d), h, CHANGE),
        _ => {}
    }
}

// ---- presse-papiers, au format que comprennent tous les programmes ----
fn poser(h: HWND, v: &[PathBuf], couper: bool) {
    unsafe {
        if v.is_empty() || OpenClipboard(h).is_err() { return; }
        let _ = EmptyClipboard();
        let mut noms: Vec<u16> = v.iter().flat_map(large).collect();
        noms.push(0);
        let e = std::mem::size_of::<DROPFILES>();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, e + noms.len() * 2) {
            let p = GlobalLock(g) as *mut u8;
            (p as *mut DROPFILES).write_unaligned(DROPFILES { pFiles: e as u32, fWide: TRUE, ..Default::default() });
            std::ptr::copy_nonoverlapping(noms.as_ptr() as *const u8, p.add(e), noms.len() * 2);
            let _ = GlobalUnlock(g);
            let _ = SetClipboardData(CF_HDROP.0 as u32, HANDLE(g.0));
        }
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, 4) {
            *(GlobalLock(g) as *mut u32) = if couper { 2 } else { 5 };
            let _ = GlobalUnlock(g);
            let _ = SetClipboardData(RegisterClipboardFormatW(w!("Preferred DropEffect")), HANDLE(g.0));
        }
        let _ = CloseClipboard();
    }
}
unsafe fn noms_deposes(d: HDROP) -> Vec<PathBuf> {
    (0..DragQueryFileW(d, u32::MAX, None)).map(|i| {
        let mut t = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
        DragQueryFileW(d, i, Some(&mut t));
        PathBuf::from(etroit(&t))
    }).collect()
}
fn prendre(h: HWND) -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        OpenClipboard(h).ok()?;
        let r = GetClipboardData(CF_HDROP.0 as u32).ok().map(|d| {
            let v = noms_deposes(HDROP(d.0));
            let couper = GetClipboardData(RegisterClipboardFormatW(w!("Preferred DropEffect"))).is_ok_and(|e| { let g = HGLOBAL(e.0); let p = GlobalLock(g) as *const u32; let c = !p.is_null() && *p & 2 != 0; let _ = GlobalUnlock(g); c });
            (v, couper)
        });
        let _ = CloseClipboard();
        r
    }
}

impl Fenetre {
    fn o(&mut self) -> &mut Onglet { let a = self.actif; &mut self.onglets[a] }
    fn charger(&mut self, h: HWND) {
        self.jeton += 1;
        let (j, p, hw) = (self.jeton, self.o().chemin.clone(), h.0 as isize);
        self.veille.store(j, Ordering::Relaxed);
        self.o().charge = true;
        let t = if p.as_os_str().is_empty() { "Ce PC".into() } else { p.file_name().map_or(p.display().to_string(), |n| n.to_string_lossy().into_owned()) };
        unsafe { let t = large(t); let _ = SetWindowTextW(h, ptr(&t)); }
        // Dans un fil a part : un disque reseau endormi ne fige pas la fenetre.
        let q = p.clone();
        std::thread::spawn(move || unsafe {
            let l = Box::into_raw(Box::new(Lecture { jeton: j, fiches: lire_dossier(&q) }));
            if PostMessageW(HWND(hw as *mut _), LU, WPARAM(0), LPARAM(l as isize)).is_err() { drop(Box::from_raw(l)); }
        });
        redessiner(h);
    }
    fn arriver(&mut self, h: HWND, l: Lecture) {
        if l.jeton != self.jeton { return; }
        let (tri, veille) = (self.tri, self.veille.clone());
        let o = self.o();
        o.charge = false;
        match l.fiches { Ok(f) => { o.fiches = f; o.erreur.clear(); } Err(e) => { o.fiches.clear(); o.erreur = e; } }
        if !o.chemin.as_os_str().is_empty() { trier(&mut o.fiches, tri); }
        let p = o.chemin.clone();
        self.filtrer();
        let v = self.visibles(h);
        let o = self.o();
        let existe: HashSet<&PathBuf> = o.fiches.iter().map(|f| &f.chemin).collect();
        o.choisies.retain(|c| existe.contains(c));
        if let Some(c) = o.viser.take() {
            if let Some(n) = o.vues.iter().position(|i| o.fiches[*i].chemin == c) { o.curseur = n; o.ancre = n; o.choisies = HashSet::from([c]); o.haut = o.haut.max((n + 1).saturating_sub(v)); }
        }
        if !p.as_os_str().is_empty() { let j = l.jeton; coque::surveiller(p, h, CHANGE, j, move || veille.load(Ordering::Relaxed) == j); }
        redessiner(h);
    }
    fn filtrer(&mut self) {
        let caches = self.caches;
        let o = self.o();
        let q = simplifier(&o.filtre);
        o.vues = o.fiches.iter().enumerate().filter(|(_, f)| (caches || !f.cache) && (q.is_empty() || simplifier(&f.nom).contains(&q))).map(|(i, _)| i).collect();
        o.curseur = o.curseur.min(o.vues.len().saturating_sub(1));
        o.haut = o.haut.min(o.vues.len().saturating_sub(1));
    }
    fn aller(&mut self, h: HWND, p: PathBuf) {
        let o = self.o();
        if o.chemin == p { return; }
        let a = std::mem::replace(&mut o.chemin, p);
        o.avant.push(a); o.apres.clear();
        self.neuf(h);
    }
    fn neuf(&mut self, h: HWND) {
        let o = self.o();
        o.fiches.clear(); o.vues.clear(); o.choisies.clear(); o.filtre.clear(); o.haut = 0; o.curseur = 0; o.ancre = 0;
        self.charger(h);
    }
    fn historique(&mut self, h: HWND, retour: bool) {
        let o = self.o();
        let p = if retour { o.avant.pop() } else { o.apres.pop() };
        let Some(p) = p else { return };
        let a = std::mem::replace(&mut o.chemin, p);
        if retour { o.viser = Some(a.clone()); o.apres.push(a) } else { o.avant.push(a) }
        self.neuf(h);
    }
    fn parent(&mut self, h: HWND) {
        let c = self.o().chemin.clone();
        if c.as_os_str().is_empty() { return; }
        self.aller(h, c.parent().map(|p| p.to_path_buf()).unwrap_or_default());
        self.o().viser = Some(c);
    }
    fn ouvrir_onglet(&mut self, h: HWND, p: PathBuf) { self.onglets.insert(self.actif + 1, onglet(p)); self.actif += 1; self.charger(h); }
    fn fermer_onglet(&mut self, h: HWND, n: usize) {
        if self.onglets.len() == 1 { unsafe { let _ = DestroyWindow(h); } return; }
        self.onglets.remove(n);
        if self.actif >= n && self.actif > 0 { self.actif -= 1; }
        self.charger(h);
    }
    fn selection(&mut self) -> Vec<PathBuf> { let o = self.o(); o.vues.iter().map(|i| &o.fiches[*i].chemin).filter(|c| o.choisies.contains(*c)).cloned().collect() }
    fn lancer(&mut self, h: HWND) {
        let o = self.o();
        let l: Vec<(PathBuf, bool)> = o.vues.iter().map(|i| &o.fiches[*i]).filter(|f| o.choisies.contains(&f.chemin)).map(|f| (f.chemin.clone(), f.dossier)).collect();
        if let [(p, true)] = &l[..] { return self.aller(h, p.clone()); }
        if l.len() > 15 && message(h, &format!("Ouvrir {} éléments d’un coup ?", l.len()), MB_YESNO | MB_ICONQUESTION) != IDYES { return; }
        for (p, d) in l { if d { ouvrir_dossier(p.as_os_str()); } else if !ouvrir(&p, "") { unsafe { let c = large(&p); let i = OPENASINFO { pcszFile: ptr(&c), pcszClass: windows::core::PCWSTR::null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC }; let _ = SHOpenWithDialog(h, &i); } } }
    }
    fn visibles(&self, h: HWND) -> usize { let mut r = RECT::default(); unsafe { let _ = GetClientRect(h, &mut r); } ((r.bottom - ech(h, ENTETE + PIED)) / ech(h, RANG)).max(1) as usize }
    fn choisir(&mut self, n: usize, maj: bool, ctrl: bool) {
        let o = self.o();
        if o.vues.is_empty() { return; }
        let n = n.min(o.vues.len() - 1);
        let c = |i: usize| o.fiches[o.vues[i]].chemin.clone();
        if maj {
            let (a, b) = (o.ancre.min(n), o.ancre.max(n));
            let plage: Vec<PathBuf> = (a..=b.min(o.vues.len() - 1)).map(c).collect();
            if !ctrl { o.choisies.clear(); }
            o.choisies.extend(plage);
        } else if ctrl { let p = c(n); if !o.choisies.remove(&p) { o.choisies.insert(p); } o.ancre = n; }
        else { o.choisies = HashSet::from([c(n)]); o.ancre = n; }
        o.curseur = n;
    }
    fn suivre(&mut self, h: HWND) { let v = self.visibles(h); let o = self.o(); if o.curseur < o.haut { o.haut = o.curseur; } if o.curseur >= o.haut + v { o.haut = o.curseur + 1 - v; } }
    fn icone(&mut self, f: &Fiche) -> isize {
        let x = f.chemin.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let propre = ["exe", "lnk", "ico", "url"].contains(&x.as_str()) || f.chemin.parent().is_none();
        // Les programmes ont chacun leur icone ; le reste se partage par extension.
        let k = if propre { f.chemin.to_string_lossy().into_owned() } else if f.dossier { "/".into() } else { format!(".{x}") };
        if self.icones.len() > 3000 { for (_, i) in self.icones.drain() { unsafe { let _ = DestroyIcon(HICON(i as *mut _)); } } }
        *self.icones.entry(k).or_insert_with(|| if propre { coque::icone(&f.chemin, f.dossier, false, false) } else { coque::icone(Path::new(&format!("x.{x}")), f.dossier, false, true) })
    }
    fn zones(&self, h: HWND, l: i32, ht: i32) -> Vec<(RECT, Cible)> {
        let e = |v| ech(h, v);
        let mut z = vec![];
        for i in 0..3 { z.push((cadre(e(11 + i as i32 * 20), e(9), e(20), e(20)), Cible::Feu(i))); }
        let lo = ((l - e(FEUX + 90)) / self.onglets.len() as i32).min(e(200));
        for i in 0..self.onglets.len() {
            let x = e(FEUX) + i as i32 * lo;
            z.push((cadre(x + lo - e(26), e(8), e(20), e(20)), Cible::FermerOnglet(i)));
            z.push((cadre(x, e(4), lo - e(4), e(30)), Cible::Onglet(i)));
        }
        z.push((cadre(e(FEUX) + self.onglets.len() as i32 * lo, e(4), e(30), e(30)), Cible::Plus));
        for (i, c) in [Cible::Retour, Cible::Suite, Cible::Parent].into_iter().enumerate() { z.push((cadre(e(8 + i as i32 * 36), e(42), e(32), e(32)), c)); }
        z.push((cadre(e(122), e(42), l - e(134), e(32)), Cible::Chemin));
        for i in 0..self.cotes.len() { z.push((cadre(e(6), e(ENTETE - 30 + i as i32 * 30), e(COTE - 12), e(28)), Cible::Cote(i))); }
        let [d, t] = colonnes(h, l);
        z.push((cadre(e(COTE), e(82), d - e(COTE), e(28)), Cible::Colonne(Tri::Nom)));
        z.push((cadre(d, e(82), t - d, e(28)), Cible::Colonne(Tri::Date)));
        z.push((cadre(t, e(82), l - t, e(28)), Cible::Colonne(Tri::Taille)));
        let o = &self.onglets[self.actif];
        for n in o.haut..o.vues.len().min(o.haut + self.visibles(h)) { z.push((cadre(e(COTE), e(ENTETE) + (n - o.haut) as i32 * e(RANG), l - e(COTE + 8), e(RANG)), Cible::Rang(n))); }
        z.push((cadre(e(COTE), e(ENTETE), l - e(COTE), ht - e(ENTETE + PIED)), Cible::Vide));
        z
    }
    fn dessiner(&mut self, h: HWND, t: &Toile) {
        let e = |v| ech(h, v);
        t.plein(cadre(0, 0, t.l, t.h), PANNEAU);
        t.plein(cadre(0, 0, t.l, e(36)), FOND);
        t.plein(cadre(0, e(80), e(COTE - 4), t.h), FOND);
        let [d, tl] = colonnes(h, t.l);
        for (r, c) in self.zones(h, t.l, t.h) {
            let survol = self.survol == Some(c);
            let fleche = |s: &str, ok: bool| { if survol && ok { t.arrondi(r, SURVOL, e(8)); } t.texte(s, r, if ok { TEXTE } else { SURVOL }, e(18), false, CENTRE); };
            match c {
                Cible::Onglet(i) => {
                    t.arrondi(r, if i == self.actif { PANNEAU } else if survol { SURVOL } else { FOND }, e(8));
                    let p = &self.onglets[i].chemin;
                    let n = if p.as_os_str().is_empty() { "Ce PC".into() } else { p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned() };
                    t.texte(&n, RECT { left: r.left + e(12), right: r.right - e(26), ..r }, if i == self.actif { TEXTE } else { DISCRET }, e(13), false, GAUCHE);
                    t.texte("×", cadre(r.right - e(24), r.top, e(20), r.bottom - r.top), DISCRET, e(15), false, CENTRE);
                }
                Cible::Feu(i) => {
                    // Le signe n'apparait qu'au survol, comme une invitation.
                    let d = cadre(r.left + e(4), r.top + e(4), e(12), e(12));
                    t.arrondi(d, COLORREF([0x575eff, 0x2ebcfe, 0x40c828][i]), e(12));
                    if matches!(self.survol, Some(Cible::Feu(_))) { t.texte(["×", "–", "+"][i], d, COLORREF(0x202020), e(11), true, CENTRE); }
                }
                Cible::FermerOnglet(_) | Cible::Vide => {}
                Cible::Plus => fleche("+", true),
                Cible::Retour => fleche("‹", !self.onglets[self.actif].avant.is_empty()),
                Cible::Suite => fleche("›", !self.onglets[self.actif].apres.is_empty()),
                Cible::Parent => fleche("↑", !self.onglets[self.actif].chemin.as_os_str().is_empty()),
                Cible::Chemin => {
                    t.arrondi(r, FOND, e(8));
                    let p = &self.onglets[self.actif].chemin;
                    let s = if p.as_os_str().is_empty() { "Ce PC".into() } else { p.display().to_string() };
                    t.texte(&s, RECT { left: r.left + e(12), right: r.right - e(8), ..r }, TEXTE, e(14), false, GAUCHE);
                }
                Cible::Cote(i) => {
                    let ici = self.cotes[i].1 == self.onglets[self.actif].chemin;
                    if ici || survol { t.arrondi(r, if ici { CHOISI } else { SURVOL }, e(8)); }
                    t.texte(&self.cotes[i].0, RECT { left: r.left + e(12), ..r }, if ici { TEXTE } else { DISCRET }, e(13), false, GAUCHE);
                }
                Cible::Colonne(k) => {
                    let n = match k { Tri::Nom => "Nom", Tri::Date => "Modifié", Tri::Taille => "Taille" };
                    let s = if self.tri.0 == k { format!("{n} {}", if self.tri.1 { "↓" } else { "↑" }) } else { n.into() };
                    t.texte(&s, RECT { left: r.left + e(12), right: r.right - e(20), ..r }, DISCRET, e(12), false, if k == Tri::Taille { DROITE } else { GAUCHE });
                }
                Cible::Rang(n) => {
                    let o = &self.onglets[self.actif];
                    let f = o.fiches[o.vues[n]].clone();
                    let (choisie, curseur) = (o.choisies.contains(&f.chemin), o.curseur == n);
                    if choisie { t.arrondi(r, CHOISI, e(6)); } else if survol { t.arrondi(r, SURVOL, e(6)); }
                    if curseur { t.plein(cadre(r.left, r.top + e(6), e(3), e(RANG - 12)), ACCENT); }
                    let i = self.icone(&f);
                    t.icone(i, r.left + e(12), r.top + e(6), e(16));
                    t.texte(&f.nom, RECT { left: r.left + e(38), right: d, ..r }, if f.cache { DISCRET } else { TEXTE }, e(13), false, GAUCHE);
                    t.texte(&date_lisible(f.date), RECT { left: d + e(12), right: tl, ..r }, DISCRET, e(12), false, GAUCHE);
                    if !f.dossier { t.texte(&taille_lisible(f.taille), RECT { left: tl, right: r.right - e(12), ..r }, DISCRET, e(12), false, DROITE); }
                }
            }
        }
        let o = &self.onglets[self.actif];
        let vide = if o.charge { "Lecture…" } else if !o.erreur.is_empty() { &o.erreur } else if !o.filtre.is_empty() { "Aucun nom ne correspond" } else { "Dossier vide" };
        if o.vues.is_empty() { t.texte(vide, cadre(e(COTE), e(ENTETE + 30), t.l - e(COTE), e(30)), DISCRET, e(14), false, CENTRE); }
        let v = self.visibles(h);
        if o.vues.len() > v {
            let hz = t.h - e(ENTETE + PIED);
            let hp = (hz as i64 * v as i64 / o.vues.len() as i64).max(e(20) as i64) as i32;
            let y = ((hz - hp) as i64 * o.haut as i64 / (o.vues.len() - v) as i64) as i32;
            t.arrondi(cadre(t.l - e(7), e(ENTETE) + y, e(4), hp), DISCRET, e(4));
        }
        let mut s = format!("{} élément{}", o.vues.len(), if o.vues.len() > 1 { "s" } else { "" });
        if !o.choisies.is_empty() {
            let total: u64 = o.fiches.iter().filter(|f| !f.dossier && o.choisies.contains(&f.chemin)).map(|f| f.taille).sum();
            s += &format!("   ·   {} choisi{}", o.choisies.len(), if o.choisies.len() > 1 { "s" } else { "" });
            if total > 0 { s += &format!(", {}", taille_lisible(total)); }
        }
        if !o.filtre.is_empty() { s += &format!("   ·   Filtre : {}   (Échap pour l’enlever)", o.filtre); }
        t.texte(&s, cadre(e(COTE + 12), t.h - e(PIED), t.l - e(COTE + 24), e(PIED)), DISCRET, e(12), false, GAUCHE);
    }
    // ---- champ de saisie partage : chemin ou nouveau nom ----
    fn editer(&mut self, h: HWND, g: Champ) {
        let mut r = RECT::default();
        unsafe { let _ = GetClientRect(h, &mut r); }
        let e = |v| ech(h, v);
        let (z, s, fin) = match g {
            Champ::Chemin => (cadre(e(130), e(48), r.right - e(150), e(22)), self.o().chemin.display().to_string(), usize::MAX),
            Champ::Nom => {
                self.suivre(h);
                let (n, haut) = (self.o().curseur, self.o().haut);
                let Some(f) = ({ let o = self.o(); o.vues.get(n).map(|i| o.fiches[*i].clone()) }) else { return };
                if f.chemin.parent().is_none() { return; }
                self.choisir(n, false, false);
                // Comme partout : l'extension n'est pas selectionnee.
                let fin = if f.dossier { usize::MAX } else { Path::new(&f.nom).file_stem().map_or(usize::MAX, |s| s.to_string_lossy().encode_utf16().count()) };
                (cadre(e(COTE + 36), e(ENTETE) + (n - haut) as i32 * e(RANG) + e(3), colonnes(h, r.right)[0] - e(COTE + 40), e(22)), f.nom, fin)
            }
        };
        unsafe {
            let t = large(s);
            let _ = SetWindowTextW(self.champ, ptr(&t));
            SendMessageW(self.champ, WM_SETFONT, WPARAM(police(e(14), false).0 as usize), LPARAM(1));
            let _ = SetWindowPos(self.champ, HWND_TOP, z.left, z.top, z.right - z.left, z.bottom - z.top, SWP_SHOWWINDOW);
            self.genre = Some(g);
            let _ = SetFocus(self.champ);
            SendMessageW(self.champ, EM_SETSEL, WPARAM(0), LPARAM(if fin == usize::MAX { -1 } else { fin as isize }));
        }
    }
    fn valider(&mut self, h: HWND, oui: bool) {
        // Vide d'abord : cacher le champ provoque une perte de focus, donc un second appel.
        let Some(g) = self.genre.take() else { return };
        let mut t = vec![0u16; 4096];
        unsafe { GetWindowTextW(self.champ, &mut t); let _ = ShowWindow(self.champ, SW_HIDE); let _ = SetFocus(h); }
        let s = etroit(&t).trim().to_string();
        if !oui { return; }
        match g {
            Champ::Chemin => {
                let s = s.trim_matches('"');
                let p = if s.eq_ignore_ascii_case("ce pc") { PathBuf::new() } else { PathBuf::from(developper(s)) };
                if p.as_os_str().is_empty() || p.is_dir() { self.aller(h, p); } else if p.is_file() { ouvrir(&p, ""); } else { message(h, &format!("« {s} » est introuvable."), MB_ICONINFORMATION); }
            }
            Champ::Nom => {
                let Some(p) = self.selection().first().cloned() else { return };
                if s.is_empty() || p.file_name() == Some(OsStr::new(&s)) { return; }
                if s.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) { message(h, "Un nom ne peut pas contenir \\ / : * ? \" < > |", MB_ICONINFORMATION); return; }
                self.o().viser = Some(p.with_file_name(&s));
                coque::executer_a_cote(Operation::Renommer(p, s), h, CHANGE);
            }
        }
    }
    fn coller(&mut self, h: HWND) {
        let d = self.o().chemin.clone();
        if d.as_os_str().is_empty() { return; }
        if let Some((v, couper)) = prendre(h) {
            if couper { unsafe { if OpenClipboard(h).is_ok() { let _ = EmptyClipboard(); let _ = CloseClipboard(); } } }
            coque::executer_a_cote(if couper { Operation::Deplacer(v, d) } else { Operation::Copier(v, d) }, h, CHANGE);
        }
    }
    fn creer_dossier(&mut self, h: HWND) {
        let d = self.o().chemin.clone();
        if d.as_os_str().is_empty() { return; }
        match nouveau_dossier(&d) { Some(p) => { self.o().filtre.clear(); self.o().viser = Some(p); self.charger(h); } None => { message(h, "Impossible de créer un dossier ici.", MB_ICONWARNING); } }
    }
    fn clic_droit(&mut self, h: HWND, sur: bool) {
        if sur {
            let v = self.selection();
            if coque::menu_fichiers(&v).as_deref() == Some("rename") { self.editer(h, Champ::Nom); }
            self.charger(h);
            return;
        }
        let c = self.o().chemin.clone();
        if c.as_os_str().is_empty() { return; }
        match menu(h, &["Nouveau dossier", "Coller", "", "Ouvrir un terminal ici", if self.caches { "Masquer les fichiers cachés" } else { "Afficher les fichiers cachés" }, "Actualiser", "", "Propriétés"]) {
            Some(0) => self.creer_dossier(h),
            Some(1) => self.coller(h),
            Some(3) => { let mut p = std::process::Command::new("powershell.exe"); p.arg("-NoLogo").current_dir(&c); use std::os::windows::process::CommandExt; let _ = p.creation_flags(0x10).spawn(); }
            Some(4) => { self.caches = !self.caches; self.filtrer(); }
            Some(5) => self.charger(h),
            Some(7) => coque::proprietes(&c),
            _ => {}
        }
        redessiner(h);
    }
    fn touche(&mut self, h: HWND, k: VIRTUAL_KEY) -> bool {
        let bas = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
        let (ctrl, maj, alt) = (bas(VK_CONTROL), bas(VK_SHIFT), bas(VK_MENU));
        let (n, v, c) = (self.o().vues.len(), self.visibles(h), self.o().curseur);
        let va = |s: &mut Self, i: usize| { s.choisir(i, maj, false); s.suivre(h); };
        match k {
            VK_LEFT if alt => self.historique(h, true),
            VK_RIGHT if alt => self.historique(h, false),
            VK_UP if alt => self.parent(h),
            VK_RETURN if alt => for p in self.selection().iter().take(5) { coque::proprietes(p) },
            VK_DOWN => { let i = if self.o().choisies.is_empty() && c == 0 { 0 } else { c + 1 }; va(self, i) }
            VK_UP => va(self, c.saturating_sub(1)),
            VK_NEXT => va(self, c + v),
            VK_PRIOR => va(self, c.saturating_sub(v)),
            VK_HOME => va(self, 0),
            VK_END => va(self, n),
            VK_RETURN => self.lancer(h),
            VK_F2 => self.editer(h, Champ::Nom),
            VK_F5 => self.charger(h),
            VK_DELETE => { let s = self.selection(); if !s.is_empty() && s.iter().all(|p| p.parent().is_some()) { coque::executer_a_cote(if maj { Operation::Detruire(s) } else { Operation::Corbeille(s) }, h, CHANGE); } }
            VK_ESCAPE => { if self.o().filtre.is_empty() { self.o().choisies.clear(); } self.o().filtre.clear(); self.filtrer(); }
            VK_BACK => { if self.o().filtre.pop().is_none() { self.parent(h); } else { self.filtrer(); } }
            VK_TAB if ctrl => { let n = self.onglets.len(); self.actif = (self.actif + if maj { n - 1 } else { 1 }) % n; self.charger(h); }
            _ if ctrl => match k.0 as u8 {
                b'A' => { let o = self.o(); o.choisies = o.vues.iter().map(|i| o.fiches[*i].chemin.clone()).collect(); }
                b'C' => poser(h, &self.selection(), false),
                b'X' => poser(h, &self.selection(), true),
                b'V' => self.coller(h),
                b'T' => { let c = self.o().chemin.clone(); self.ouvrir_onglet(h, c); }
                b'W' => self.fermer_onglet(h, self.actif),
                b'L' => self.editer(h, Champ::Chemin),
                b'H' => { self.caches = !self.caches; self.filtrer(); }
                b'N' if maj => self.creer_dossier(h),
                b'N' => { let c = self.o().chemin.clone(); ouvrir_dossier(c.as_os_str()); }
                _ => return false,
            },
            _ => return false,
        }
        redessiner(h);
        true
    }
    fn glisser(&mut self, h: HWND) {
        let v = self.selection();
        unsafe {
            let mut pidls = vec![];
            for p in &v { let t = large(p); let mut q = std::ptr::null_mut(); if SHParseDisplayName(ptr(&t), None, &mut q, 0, None).is_ok() { pidls.push(q as *const Common::ITEMIDLIST); } }
            if let Ok(d) = SHCreateDataObject::<_, IDataObject>(None, Some(&pidls), None) { let _ = SHDoDragDrop(h, &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK); }
            for p in pidls { CoTaskMemFree(Some(p as _)); }
        }
        self.charger(h);
    }
}
fn colonnes(h: HWND, l: i32) -> [i32; 2] { let t = l - ech(h, 100); [(t - ech(h, 150)).max(ech(h, COTE + 100)), t.max(ech(h, COTE + 200))] }
/// Remplace %USERPROFILE% et les autres variables.
fn developper(s: &str) -> String {
    let c = large(s);
    let mut t = vec![0u16; 4096];
    unsafe { windows::Win32::System::Environment::ExpandEnvironmentStringsW(ptr(&c), Some(&mut t)); }
    etroit(&t)
}
unsafe extern "system" fn procedure_champ(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    let parent = GetParent(h).unwrap_or_default();
    match m {
        WM_KEYDOWN if w.0 == 13 || w.0 == 27 => { let _ = PostMessageW(parent, if w.0 == 13 { VALIDER } else { ANNULER }, WPARAM(0), LPARAM(0)); return LRESULT(0); }
        // Sans cela, Windows fait « ding » a chaque validation.
        WM_CHAR if w.0 == 13 || w.0 == 27 => return LRESULT(0),
        WM_KILLFOCUS => { let _ = PostMessageW(parent, ANNULER, WPARAM(0), LPARAM(0)); }
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(f) = etat::<Fenetre>(h) else { return DefWindowProcW(h, m, w, l) };
    let mut r = RECT::default();
    let _ = GetClientRect(h, &mut r);
    let cible = |f: &Fenetre, x, y| f.zones(h, r.right, r.bottom).into_iter().find(|(z, _)| dans(z, x, y)).map(|z| z.1);
    let (x, y) = point(l);
    match m {
        WM_PAINT => { peindre(h, |t| f.dessiner(h, t)); return LRESULT(0); }
        WM_ERASEBKGND => return LRESULT(1),
        // Pas de barre de titre Windows : tout le cadre est a nous.
        WM_NCCALCSIZE if w.0 != 0 => {
            if IsZoomed(h).as_bool() {
                // Agrandie, une fenetre deborde de la taille de son ancienne bordure.
                let b = GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                let r = &mut (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                r.left += b; r.top += b; r.right -= b; r.bottom -= b;
            }
            return LRESULT(0);
        }
        WM_NCHITTEST => {
            let mut p = POINT { x, y };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
            let b = ech(h, 5);
            if !IsZoomed(h).as_bool() {
                let (g, d, ht, bs) = (p.x < b, p.x >= r.right - b, p.y < b, p.y >= r.bottom - b);
                let c = match (ht, bs, g, d) { (true, _, true, _) => HTTOPLEFT, (true, _, _, true) => HTTOPRIGHT, (_, true, true, _) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT, (true, ..) => HTTOP, (_, true, ..) => HTBOTTOM, (_, _, true, _) => HTLEFT, (_, _, _, true) => HTRIGHT, _ => 0 };
                if c != 0 { return LRESULT(c as isize); }
            }
            return LRESULT(if p.y < ech(h, 40) && cible(f, p.x, p.y).is_none() { HTCAPTION } else { HTCLIENT } as isize);
        }
        LU => f.arriver(h, *Box::from_raw(l.0 as *mut Lecture)),
        CHANGE => if (w.0 == 0 || w.0 == f.jeton) && f.genre.is_none() { f.charger(h); },
        VALIDER => f.valider(h, true),
        ANNULER => f.valider(h, false),
        WM_GETMINMAXINFO => { let i = &mut *(l.0 as *mut MINMAXINFO); i.ptMinTrackSize = POINT { x: ech(h, 560), y: ech(h, 320) }; }
        WM_KEYDOWN | WM_SYSKEYDOWN => if !f.touche(h, VIRTUAL_KEY(w.0 as u16)) { return DefWindowProcW(h, m, w, l); },
        WM_SYSCHAR => {}
        WM_CHAR => if let Some(c) = char::from_u32(w.0 as u32).filter(|c| !c.is_control()) {
            // Taper filtre la liste ; une espace en tete serait invisible.
            if GetKeyState(VK_CONTROL.0 as i32) >= 0 || GetKeyState(VK_MENU.0 as i32) < 0 { if c != ' ' || !f.o().filtre.is_empty() { f.o().filtre.push(c); f.o().curseur = 0; f.filtrer(); f.choisir(0, false, false); redessiner(h); } }
        },
        WM_MOUSEWHEEL => { let v = f.visibles(h); let o = f.o(); o.haut = if (w.0 >> 16) as i16 > 0 { o.haut.saturating_sub(3) } else { (o.haut + 3).min(o.vues.len().saturating_sub(v)) }; redessiner(h); }
        WM_MOUSEMOVE => {
            if let Some((gx, gy)) = f.glisse { if w.0 & 1 != 0 && (x - gx).abs() + (y - gy).abs() > ech(h, 8) { f.glisse = None; f.a_reduire = None; let _ = ReleaseCapture(); f.glisser(h); return LRESULT(0); } }
            if !f.suivi { let mut s = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; f.suivi = TrackMouseEvent(&mut s).is_ok(); }
            let c = cible(f, x, y);
            if c != f.survol { f.survol = c; redessiner(h); }
        }
        WM_MOUSELEAVE => { f.suivi = false; f.survol = None; redessiner(h); }
        WM_LBUTTONDOWN => {
            let _ = SetFocus(h);
            let (maj, ctrl) = (w.0 & 4 != 0, w.0 & 8 != 0);
            match cible(f, x, y) {
                Some(Cible::Rang(n)) => {
                    let deja = { let o = f.o(); o.choisies.contains(&o.fiches[o.vues[n]].chemin) };
                    // Cliquer dans une selection multiple ne la defait qu'au relachement : on veut peut-etre la glisser.
                    if deja && !maj && !ctrl { f.o().curseur = n; f.a_reduire = Some(n); } else { f.choisir(n, maj, ctrl); }
                    f.glisse = Some((x, y));
                }
                Some(Cible::Vide) => if !ctrl { f.o().choisies.clear(); },
                Some(Cible::Feu(_)) => {}
                Some(Cible::Onglet(i)) => if i != f.actif { f.actif = i; f.charger(h); },
                Some(Cible::FermerOnglet(i)) => { f.fermer_onglet(h, i); return LRESULT(0); }
                Some(Cible::Plus) => f.ouvrir_onglet(h, PathBuf::new()),
                Some(Cible::Retour) => f.historique(h, true),
                Some(Cible::Suite) => f.historique(h, false),
                Some(Cible::Parent) => f.parent(h),
                Some(Cible::Chemin) => f.editer(h, Champ::Chemin),
                Some(Cible::Cote(i)) => { let p = f.cotes[i].1.clone(); f.aller(h, p); }
                Some(Cible::Colonne(t)) => { f.tri = (t, if f.tri.0 == t { !f.tri.1 } else { t != Tri::Nom }); let k = f.tri; let o = f.o(); if !o.chemin.as_os_str().is_empty() { trier(&mut o.fiches, k); } f.filtrer(); }
                None => {}
            }
            redessiner(h);
        }
        WM_LBUTTONUP => {
            f.glisse = None;
            if let Some(Cible::Feu(i)) = cible(f, x, y) {
                match i { 0 => { let _ = DestroyWindow(h); } 1 => { let _ = ShowWindow(h, SW_MINIMIZE); } _ => { let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); } }
                return LRESULT(0);
            }
            if let Some(n) = f.a_reduire.take() { f.choisir(n, false, false); redessiner(h); } }
        WM_LBUTTONDBLCLK => { f.glisse = None; f.a_reduire = None; match cible(f, x, y) { Some(Cible::Rang(n)) => { f.choisir(n, false, false); f.lancer(h); } Some(_) => { let _ = SendMessageW(h, WM_LBUTTONDOWN, w, l); } None => {} } }
        WM_MBUTTONUP => match cible(f, x, y) {
            Some(Cible::Onglet(i)) => { f.fermer_onglet(h, i); }
            Some(Cible::Cote(i)) => { let p = f.cotes[i].1.clone(); f.ouvrir_onglet(h, p); }
            Some(Cible::Rang(n)) => { let o = f.o(); let c = o.fiches[o.vues[n]].clone(); if c.dossier { f.ouvrir_onglet(h, c.chemin); } }
            _ => {}
        },
        WM_XBUTTONUP => f.historique(h, (w.0 >> 16) & 1 != 0),
        WM_RBUTTONUP => match cible(f, x, y) {
            Some(Cible::Rang(n)) => { let deja = { let o = f.o(); o.choisies.contains(&o.fiches[o.vues[n]].chemin) }; if !deja { f.choisir(n, false, false); } f.o().curseur = n; redessiner(h); f.clic_droit(h, true); }
            Some(Cible::Vide) => { f.o().choisies.clear(); f.clic_droit(h, false); }
            _ => {}
        },
        WM_DROPFILES => {
            let d = HDROP(w.0 as *mut _);
            let mut p = POINT::default();
            let _ = DragQueryPoint(d, &mut p);
            let v = noms_deposes(d);
            DragFinish(d);
            let ici = f.o().chemin.clone();
            let dest = match cible(f, p.x, p.y) {
                Some(Cible::Rang(n)) => { let o = f.o(); let c = &o.fiches[o.vues[n]]; if c.dossier && !v.contains(&c.chemin) { c.chemin.clone() } else { ici } }
                Some(Cible::Cote(i)) => f.cotes[i].1.clone(),
                _ => ici,
            };
            deplacer_ou_copier(h, v, dest);
        }
        WM_DPICHANGED => { let n = &*(l.0 as *const RECT); let _ = SetWindowPos(h, None, n.left, n.top, n.right - n.left, n.bottom - n.top, SWP_NOZORDER | SWP_NOACTIVATE); redessiner(h); }
        WM_SIZE => { f.valider(h, false); redessiner(h); }
        // « 1 » : un disque ou une cle vient d'etre branche ou retire.
        WM_DEVICECHANGE => { f.cotes = cotes(); if f.o().chemin.as_os_str().is_empty() { f.charger(h); } redessiner(h); }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
fn cotes() -> Vec<(String, PathBuf)> {
    let mut v = vec![("Ce PC".to_string(), PathBuf::new())];
    for (n, id) in [("Dossier personnel", &FOLDERID_Profile), ("Bureau", &FOLDERID_Desktop), ("Téléchargements", &FOLDERID_Downloads), ("Documents", &FOLDERID_Documents), ("Images", &FOLDERID_Pictures), ("Musique", &FOLDERID_Music), ("Vidéos", &FOLDERID_Videos)] {
        if let Some(p) = coque::dossier_connu(id) { v.push((n.into(), p)); }
    }
    v.extend(lecteurs().into_iter().map(|f| (f.nom, f.chemin)));
    v
}
pub fn fenetre(depart: Option<PathBuf>) {
    unsafe {
        let _ = OleInitialize(None);
        let mut p = depart.unwrap_or_default();
        // « C: » seul designerait le dossier courant de ce disque.
        if p.as_os_str().len() == 2 { p.push("\\"); }
        if p.is_file() { p = p.parent().map(Path::to_path_buf).unwrap_or_default(); }
        let f = Fenetre { onglets: vec![onglet(p)], actif: 0, tri: (Tri::Nom, false), caches: false, jeton: 0, veille: Arc::new(AtomicUsize::new(0)), cotes: cotes(), icones: HashMap::new(), champ: HWND::default(), genre: None, survol: None, glisse: None, a_reduire: None, suivi: false };
        let h = creer(Forme { classe: "CoquilleFichiers", titre: "Fichiers", ex: WS_EX_ACCEPTFILES, style: WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, cadre: RECT { left: CW_USEDEFAULT, top: CW_USEDEFAULT, right: CW_USEDEFAULT + 1000, bottom: CW_USEDEFAULT + 640 }, double_clic: true }, procedure, f);
        // Centree entre la barre et le Dock, decalee pour ne pas couvrir la precedente.
        let mut t = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut t as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let (l, ht) = (ech(h, 1000).min(t.right - t.left - 20), ech(h, 640).min(t.bottom - t.top - 20));
        let d = (std::process::id() / 4 % 5) as i32 * ech(h, 14);
        let _ = SetWindowPos(h, None, ((t.left + t.right - l) / 2 + d).min(t.right - l), ((t.top + t.bottom - ht) / 2 + d).min(t.bottom - ht), l, ht, SWP_NOZORDER | SWP_FRAMECHANGED);
        habiller(h);
        // Un pixel de cadre suffit pour garder l'ombre de Windows.
        let _ = windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea(h, &windows::Win32::UI::Controls::MARGINS { cyTopHeight: 1, ..Default::default() });
        let champ = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), None, WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32), 0, 0, 10, 10, h, None, None, None).unwrap_or_default();
        let _ = SetWindowSubclass(champ, Some(procedure_champ), 1, 0);
        let _ = SHAutoComplete(champ, SHACF_FILESYS_DIRS);
        let f = etat::<Fenetre>(h).unwrap();
        f.champ = champ;
        f.charger(h);
        let _ = ShowWindow(h, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(h);
        boucle();
        let _ = f.veille.fetch_add(1, Ordering::Relaxed);
        OleUninitialize();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn f(nom: &str, dossier: bool, taille: u64) -> Fiche { Fiche { nom: nom.into(), chemin: nom.into(), dossier, taille, date: taille, cache: false } }
    #[test]
    fn tri_humain() {
        let mut v = vec![f("photo 10", false, 1), f("photo 2", false, 5), f("zoo", true, 0), f("Abri", true, 0)];
        trier(&mut v, (Tri::Nom, false));
        assert_eq!(v.iter().map(|x| x.nom.as_str()).collect::<Vec<_>>(), ["Abri", "zoo", "photo 2", "photo 10"]);
        trier(&mut v, (Tri::Taille, true));
        assert_eq!(v[2].nom, "photo 2");
    }
    #[test]
    fn tailles() {
        for (o, s) in [(0, "0 o"), (1023, "1023 o"), (1024, "1,0 Ko"), (1536, "1,5 Ko"), (150 * 1024 * 1024, "150 Mo")] { assert_eq!(taille_lisible(o), s); }
    }
    #[test]
    fn dossiers() {
        let d = std::env::temp_dir().join(format!("coquille-dossiers-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(nouveau_dossier(&d).unwrap().file_name().unwrap(), "Nouveau dossier");
        assert_eq!(nouveau_dossier(&d).unwrap().file_name().unwrap(), "Nouveau dossier (2)");
        std::fs::write(d.join("a.txt"), "abc").unwrap();
        let l = lire_dossier(&d).unwrap();
        assert_eq!((l.len(), l.iter().find(|x| x.nom == "a.txt").unwrap().taille), (3, 3));
        assert!(lire_dossier(&d.join("absent")).is_err());
        assert!(!lire_dossier(Path::new("")).unwrap().is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
