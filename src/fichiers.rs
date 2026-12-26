//! Le gestionnaire de fichiers. Chaque fenetre est un processus : si une extension tierce plante, elle seule tombe.
use crate::{commun::*, coque::{self, Operation, CORBEILLE}, dessin::{cadre, police, redessiner}, lisse::*, menu::simplifier};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicUsize, Ordering}, mpsc::Sender, Arc};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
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
const IMAGE: u32 = WM_APP + 5;
const COTE: i32 = 200;
const OUTILS: i32 = 52;
const RANG: i32 = 30;
const PIED: i32 = 28;
/// Vue en icones : largeur et hauteur d'une case, cote de l'icone.
const CASE: (i32, i32) = (124, 128);
const ICONE: i32 = 64;
const CLE: &str = r"Software\Coquille";

#[derive(Clone, Debug, PartialEq)]
pub struct Fiche { pub nom: String, pub chemin: PathBuf, pub dossier: bool, pub taille: u64, pub date: u64, pub cache: bool, pub origine: String }
struct Lecture { jeton: usize, fiches: Result<Vec<Fiche>, String> }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tri { Nom, Date, Taille }

struct Onglet { chemin: PathBuf, avant: Vec<PathBuf>, apres: Vec<PathBuf>, fiches: Vec<Fiche>, vues: Vec<usize>, choisies: HashSet<PathBuf>, curseur: usize, ancre: usize, haut: usize, filtre: String, erreur: String, charge: bool, viser: Option<PathBuf> }
#[derive(Clone, Copy, PartialEq)]
enum Champ { Chemin, Nom }
/// Une entree de la colonne de gauche. `titre` ouvre une rubrique.
struct Cote { nom: String, chemin: PathBuf, symbole: &'static str, titre: Option<&'static str> }
struct Demande { cle: String, chemin: PathBuf, taille: i32, icone: bool }
struct Fenetre {
    onglets: Vec<Onglet>, actif: usize, tri: (Tri, bool), caches: bool, jeton: usize, veille: Arc<AtomicUsize>,
    cotes: Vec<Cote>, icones: HashMap<String, Option<Image>>, grandes: HashMap<String, Option<Image>>, demandes: Sender<Demande>, calque: Option<Calque>, vue_icones: bool, champ: HWND, genre: Option<Champ>, survol: Option<Cible>, glisse: Option<(i32, i32)>, a_reduire: Option<usize>, suivi: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cible { Feu(usize), Onglet(usize), FermerOnglet(usize), Plus, Retour, Suite, Parent, Chemin, Filtre, Vue(bool), Restaurer, Vider, Cote(usize), Colonne(Tri), Rang(usize), Vide }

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
            Fiche { nom: if e.is_empty() { r.clone() } else { format!("{e} ({})", &r[..2]) }, chemin: r.into(), dossier: true, taille: 0, date: 0, cache: false, origine: String::new() }
        }).collect()
    }
}
pub fn lire_dossier(p: &Path) -> Result<Vec<Fiche>, String> {
    use std::os::windows::fs::MetadataExt;
    if p.as_os_str().is_empty() { return Ok(lecteurs()); }
    if p == Path::new(CORBEILLE) {
        return coque::lire_corbeille().map_err(|e| format!("Corbeille illisible : {}", e.message()))
            .map(|v| v.into_iter().map(|j| Fiche { dossier: j.chemin.is_dir(), nom: j.nom, chemin: j.chemin, taille: j.taille, date: j.date, cache: false, origine: j.origine }).collect());
    }
    let l = std::fs::read_dir(p).map_err(|e| match e.kind() { std::io::ErrorKind::PermissionDenied => "Accès refusé à ce dossier.".to_string(), std::io::ErrorKind::NotFound => "Ce dossier n’existe pas ou plus.".into(), _ => format!("Lecture impossible : {e}") })?;
    Ok(l.flatten().filter_map(|e| {
        // Sous Windows, ces informations viennent avec la liste : aucun acces disque de plus.
        let m = e.metadata().ok()?;
        let a = m.file_attributes();
        Some(Fiche { nom: e.file_name().to_string_lossy().into_owned(), chemin: e.path(), dossier: a & 0x10 != 0, taille: m.file_size(), date: m.last_write_time(), cache: a & 6 != 0, origine: String::new() })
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
        let t = titre(&p);
        unsafe { let t = large(t); let _ = SetWindowTextW(h, ptr(&t)); }
        // Dans un fil a part : un disque reseau endormi ne fige pas la fenetre.
        let q = p.clone();
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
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
        let o = self.o();
        let existe: HashSet<&PathBuf> = o.fiches.iter().map(|f| &f.chemin).collect();
        o.choisies.retain(|c| existe.contains(c));
        if let Some(c) = o.viser.take() {
            if let Some(n) = o.vues.iter().position(|i| o.fiches[*i].chemin == c) { o.curseur = n; o.ancre = n; o.choisies = HashSet::from([c]); }
            self.suivre(h);
        }
        // La corbeille n'est pas un vrai dossier : on surveille celui ou Windows range ce qu'elle contient.
        let p = if p == Path::new(CORBEILLE) { self.o().fiches.first().and_then(|f| f.chemin.parent()).map(Path::to_path_buf).unwrap_or_default() } else { p };
        if !p.as_os_str().is_empty() { let j = l.jeton; coque::surveiller(p, h, CHANGE, j, move || veille.load(Ordering::Relaxed) == j); }
        redessiner(h);
    }
    fn filtrer(&mut self) {
        let caches = self.caches;
        let o = self.o();
        let q = simplifier(&o.filtre);
        o.vues = o.fiches.iter().enumerate().filter(|(_, f)| (caches || !f.cache) && (q.is_empty() || simplifier(&f.nom).contains(&q))).map(|(i, _)| i).collect();
        o.curseur = o.curseur.min(o.vues.len().saturating_sub(1));
        if o.haut >= o.vues.len() { o.haut = 0; }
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
    fn corbeille(&mut self) -> bool { self.o().chemin == Path::new(CORBEILLE) }
    /// Restaure ou detruit, sans figer la fenetre.
    fn vers_corbeille(&mut self, h: HWND, restaurer: bool) {
        let v = self.selection();
        if v.is_empty() { return; }
        if !restaurer && message(h, &format!("Supprimer définitivement {} élément{} ? C’est irréversible.", v.len(), if v.len() > 1 { "s" } else { "" }), MB_YESNO | MB_ICONWARNING) != IDYES { return; }
        if !restaurer { return coque::executer_a_cote(Operation::Oublier(v), h, CHANGE); }
        coque::executer_a_cote(Operation::Restaurer(v), h, CHANGE);
    }
    fn lancer(&mut self, h: HWND) {
        if self.corbeille() {
            let v = self.selection();
            if !v.is_empty() && message(h, "Un élément de la corbeille doit être restauré avant d’être ouvert. Le restaurer ?", MB_YESNO | MB_ICONQUESTION) == IDYES { self.vers_corbeille(h, true); }
            return;
        }
        let o = self.o();
        let l: Vec<(PathBuf, bool)> = o.vues.iter().map(|i| &o.fiches[*i]).filter(|f| o.choisies.contains(&f.chemin)).map(|f| (f.chemin.clone(), f.dossier)).collect();
        if let [(p, true)] = &l[..] { return self.aller(h, p.clone()); }
        if l.len() > 15 && message(h, &format!("Ouvrir {} éléments d’un coup ?", l.len()), MB_YESNO | MB_ICONQUESTION) != IDYES { return; }
        for (p, d) in l { if d { ouvrir_dossier(p.as_os_str()); } else if !ouvrir(&p, "") { unsafe { let c = large(&p); let i = OPENASINFO { pcszFile: ptr(&c), pcszClass: windows::core::PCWSTR::null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC }; let _ = SHOpenWithDialog(h, &i); } } }
    }
    /// Hauteur au-dessus de la liste : outils, onglets s'il y en a plusieurs, titres des colonnes.
    fn entete(&self) -> i32 { OUTILS + if self.onglets.len() > 1 { 36 } else { 0 } + if self.vue_icones { 6 } else { 28 } }
    fn cadre_liste(&self, h: HWND) -> RECT { let mut r = RECT::default(); unsafe { let _ = GetClientRect(h, &mut r); } RECT { left: ech(h, COTE), top: ech(h, self.entete()), right: r.right, bottom: (r.bottom - ech(h, PIED)).max(ech(h, self.entete()) + 1) } }
    fn cols(&self, h: HWND) -> usize { if !self.vue_icones { return 1; } let r = self.cadre_liste(h); ((r.right - r.left - ech(h, 20)) / ech(h, CASE.0)).max(1) as usize }
    fn visibles(&self, h: HWND) -> usize { let r = self.cadre_liste(h); ((r.bottom - r.top) / ech(h, if self.vue_icones { CASE.1 } else { RANG })).max(1) as usize * self.cols(h) }
    /// Le cadre d'un element, `n` etant sa place dans la liste affichee.
    fn case(&self, h: HWND, n: usize) -> RECT {
        let (r, c, k) = (self.cadre_liste(h), self.cols(h), n.saturating_sub(self.onglets[self.actif].haut));
        if !self.vue_icones { return cadre(r.left + ech(h, 8), r.top + k as i32 * ech(h, RANG), r.right - r.left - ech(h, 20), ech(h, RANG)); }
        let l = (r.right - r.left - ech(h, 20)) / c as i32;
        cadre(r.left + ech(h, 8) + (k % c) as i32 * l, r.top + (k / c) as i32 * ech(h, CASE.1), l, ech(h, CASE.1))
    }
    fn defiler(&mut self, h: HWND, d: isize) {
        let (c, v) = (self.cols(h), self.visibles(h));
        let o = self.o();
        o.haut = defiler(o.haut, o.vues.len(), c, v, d);
    }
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
    fn suivre(&mut self, h: HWND) {
        let (c, v) = (self.cols(h), self.visibles(h));
        let o = self.o();
        if o.curseur < o.haut { o.haut = o.curseur / c * c; }
        if o.curseur >= o.haut + v { o.haut = (o.curseur / c * c + c).saturating_sub(v); }
    }
    /// Prepare l'image d'un element. Les grandes se lisent a cote ; la petite sert en attendant.
    fn preparer(&mut self, f: &Fiche, t: i32) -> (String, String) {
        let x = f.chemin.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let propre = ["exe", "lnk", "ico", "url"].contains(&x.as_str()) || f.chemin.parent().is_none();
        // Les programmes ont chacun leur icone ; le reste se partage par extension.
        let k = if propre { f.chemin.to_string_lossy().into_owned() } else if f.dossier { "/".into() } else { format!(".{x}") };
        if self.icones.len() > 1000 { self.icones.clear(); }
        self.icones.entry(k.clone()).or_insert_with(|| {
            let i = if propre { coque::icone(&f.chemin, f.dossier, true, false) } else { coque::icone(Path::new(&format!("x.{x}")), f.dossier, true, true) };
            let r = Image::depuis_icone(i, 32);
            unsafe { let _ = DestroyIcon(HICON(i as *mut _)); }
            r
        });
        if !self.vue_icones { return (k, String::new()); }
        let apercu = ["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "tif", "tiff", "mp4", "mkv", "mov", "avi", "webm", "pdf"].contains(&x.as_str());
        let g = if apercu || propre || f.dossier { format!("{}|{}", f.chemin.display(), f.date) } else { k.clone() };
        if !self.grandes.contains_key(&g) {
            if self.grandes.len() > 600 { self.grandes.clear(); }
            self.grandes.insert(g.clone(), None);
            let _ = self.demandes.send(Demande { cle: g.clone(), chemin: f.chemin.clone(), taille: t, icone: !apercu });
        }
        (k, g)
    }
    fn zones(&self, h: HWND, l: i32, ht: i32) -> Vec<(RECT, Cible)> {
        let e = |v| ech(h, v);
        let o = &self.onglets[self.actif];
        let mut z = vec![];
        for i in 0..3 { z.push((cadre(e(12 + i as i32 * 20), e(10), e(20), e(20)), Cible::Feu(i))); }
        for (i, r) in self.places_cotes(h).into_iter().enumerate() { if r.bottom < ht { z.push((r, Cible::Cote(i))); } }
        for (i, c) in [Cible::Retour, Cible::Suite, Cible::Parent].into_iter().enumerate() { z.push((cadre(e(COTE + 10 + i as i32 * 34), e(10), e(32), e(32)), c)); }
        let mut x = l - e(12);
        let mut droite = |z: &mut Vec<_>, v: i32, c| { x -= e(v); z.push((cadre(x, e(11), e(v), e(30)), c)); x -= e(if c == Cible::Vue(true) { 0 } else { 8 }); };
        if o.chemin == Path::new(CORBEILLE) { droite(&mut z, 64, Cible::Vider); droite(&mut z, 88, Cible::Restaurer); } else { droite(&mut z, 150, Cible::Filtre); }
        droite(&mut z, 34, Cible::Vue(true)); droite(&mut z, 34, Cible::Vue(false));
        droite(&mut z, 32, Cible::Plus);
        if self.onglets.len() > 1 {
            let lo = (l - e(COTE + 16)) / self.onglets.len() as i32;
            for i in 0..self.onglets.len() {
                let x = e(COTE + 8) + i as i32 * lo;
                z.push((cadre(x + e(4), e(OUTILS + 5), e(20), e(20)), Cible::FermerOnglet(i)));
                z.push((cadre(x, e(OUTILS), lo - e(4), e(30)), Cible::Onglet(i)));
            }
        }
        if !self.vue_icones {
            let ([d, t], y) = (colonnes(h, l), e(self.entete() - 28));
            z.push((cadre(e(COTE), y, d - e(COTE), e(28)), Cible::Colonne(Tri::Nom)));
            z.push((cadre(d, y, t - d, e(28)), Cible::Colonne(Tri::Date)));
            z.push((cadre(t, y, l - t, e(28)), Cible::Colonne(Tri::Taille)));
        }
        for n in o.haut..o.vues.len().min(o.haut + self.visibles(h)) { z.push((self.case(h, n), Cible::Rang(n))); }
        z.push((self.cadre_liste(h), Cible::Vide));
        z.push((cadre(e(COTE), ht - e(PIED), (l - e(COTE)) * 2 / 3, e(PIED)), Cible::Chemin));
        z
    }
    fn places_cotes(&self, h: HWND) -> Vec<RECT> {
        let mut y = 42;
        self.cotes.iter().map(|c| { if c.titre.is_some() { y += 30; } y += 30; cadre(ech(h, 8), ech(h, y - 30), ech(h, COTE - 16), ech(h, 29)) }).collect()
    }
    fn peindre(&mut self, h: HWND, l: i32, ht: i32) {
        const FOND: u32 = 0xFF1E1E20; const COLONNE: u32 = 0xFF2A2A2E; const LEGER: u32 = 0xFF333338; const BLEU: u32 = 0xFF2F7DF6;
        if self.calque.as_ref().map(|c| (c.l, c.h)) != Some((l, ht)) { self.calque = Calque::neuf(l, ht); }
        let Some(c) = self.calque.take() else { return };
        let k = ech(h, 100) as f32 / 100.0;
        let e = |v: f32| v * k;
        let f = |r: RECT| (r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let bouts = |r: Rect, g: f32, d: f32| (r.0 + e(g), r.1, (r.2 - e(g + d)).max(1.0), r.3);
        let uni = |r: Rect, a: f32, t: u32| c.carre(r, e(a), t, t);
        let (lf, hf, cote) = (l as f32, ht as f32, ech(h, COTE) as f32);
        uni((-20.0, -20.0, lf + 40.0, hf + 40.0), 1.0, FOND);
        uni((-20.0, -20.0, cote + 20.0, hf + 40.0), 1.0, COLONNE);
        uni((cote, 0.0, 1.0, hf), 0.1, 0xFF111113);
        for (r, q) in self.places_cotes(h).into_iter().zip(&self.cotes) { if let Some(t) = q.titre { let r = f(r); c.ecrire(t, (r.0 + e(6.0), r.1 - e(24.0), r.2, e(22.0)), e(11.0), true, 0xFF85858F, Sens::Gauche); } }
        let zones = self.zones(h, l, ht);
        let titre_x = cote + e(122.0);
        let titre_fin = zones.iter().find(|z| z.1 == Cible::Plus).map_or(lf, |z| z.0.left as f32);
        c.ecrire(&titre(&self.onglets[self.actif].chemin), (titre_x, e(10.0), (titre_fin - titre_x - e(8.0)).max(1.0), e(32.0)), e(15.0), true, BLANC, Sens::Gauche);
        let [d, tl] = colonnes(h, l).map(|x| x as f32);
        for (z, q) in zones {
            let (r, survol) = (f(z), self.survol == Some(q));
            let bouton = |s: &str, ok: bool| { if survol && ok { uni(r, 8.0, LEGER); } c.ecrire(s, (r.0, r.1 - e(1.0), r.2, r.3), e(20.0), false, if ok { 0xFFD8D8DE } else { 0xFF55555B }, Sens::Centre); };
            let pastille = |s: &str, ok: bool| { uni(r, 7.0, if survol && ok { 0xFF45454B } else { LEGER }); c.ecrire(s, r, e(12.5), false, if ok { BLANC } else { 0xFF77777F }, Sens::Centre); };
            match q {
                Cible::Vide => {}
                Cible::Feu(i) => {
                    let (x, y) = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
                    c.rond(x, y, e(12.5), [0xFFFF5E57, 0xFFFEBC2E, 0xFF28C840][i]);
                    // Le signe n'apparait qu'au survol, comme une invitation.
                    if matches!(self.survol, Some(Cible::Feu(_))) { c.ecrire(["×", "–", "+"][i], (r.0, r.1 - e(0.5), r.2, r.3), e(11.0), true, 0xC0000000, Sens::Centre); }
                }
                Cible::Cote(i) => {
                    let ici = self.cotes[i].chemin == self.onglets[self.actif].chemin;
                    if ici || survol { uni(r, 7.0, if ici { 0xFF47474E } else { 0xFF36363B }); }
                    c.symbole(self.cotes[i].symbole, (r.0 + e(4.0), r.1, e(26.0), r.3), e(14.5), 0xFF4C9BFF);
                    c.ecrire(&self.cotes[i].nom, bouts(r, 34.0, 6.0), e(13.0), false, BLANC, Sens::Gauche);
                }
                Cible::Retour => bouton("‹", !self.onglets[self.actif].avant.is_empty()),
                Cible::Suite => bouton("›", !self.onglets[self.actif].apres.is_empty()),
                Cible::Parent => bouton("↑", !self.onglets[self.actif].chemin.as_os_str().is_empty()),
                Cible::Plus => bouton("+", true),
                Cible::Vue(v) => { let ici = v == self.vue_icones; if ici || survol { uni(r, 7.0, if ici { 0xFF47474E } else { LEGER }); } c.symbole(if v { TUILES } else { LISTE }, r, e(14.0), if ici { BLANC } else { GRIS }); }
                Cible::Restaurer => pastille("Restaurer", !self.onglets[self.actif].choisies.is_empty()),
                Cible::Vider => pastille("Vider", !self.onglets[self.actif].fiches.is_empty()),
                Cible::Filtre => {
                    let t = &self.onglets[self.actif].filtre;
                    uni(r, 8.0, LEGER);
                    if !t.is_empty() { c.bord((r.0 + 0.5, r.1 + 0.5, r.2 - 1.0, r.3 - 1.0), e(8.0), BLEU, 1.5); }
                    c.symbole(LOUPE, (r.0 + e(4.0), r.1, e(24.0), r.3), e(12.0), GRIS);
                    c.ecrire(if t.is_empty() { "Tapez pour filtrer" } else { t }, bouts(r, 28.0, 4.0), e(12.5), false, if t.is_empty() { 0xFF85858F } else { BLANC }, Sens::Gauche);
                }
                Cible::Onglet(i) => {
                    let ici = i == self.actif;
                    uni(r, 8.0, if ici { 0xFF3C3C42 } else if survol { LEGER } else { 0xFF27272A });
                    c.ecrire(&titre(&self.onglets[i].chemin), bouts(r, 26.0, 26.0), e(12.5), false, if ici { BLANC } else { GRIS }, Sens::Centre);
                    if survol || self.survol == Some(Cible::FermerOnglet(i)) { c.ecrire("×", (r.0 + e(4.0), r.1, e(20.0), r.3), e(14.0), false, GRIS, Sens::Centre); }
                }
                Cible::FermerOnglet(_) => {}
                Cible::Colonne(t) => {
                    let n = match t { Tri::Nom => "Nom", Tri::Date if self.onglets[self.actif].chemin == Path::new(CORBEILLE) => "Supprimé le", Tri::Date => "Modifié le", Tri::Taille => "Taille" };
                    let ici = self.tri.0 == t;
                    let s = if ici { format!("{n}  {}", if self.tri.1 { "↓" } else { "↑" }) } else { n.into() };
                    c.ecrire(&s, if t == Tri::Taille { bouts(r, 0.0, 24.0) } else { bouts(r, 14.0, 4.0) }, e(11.5), ici, if ici || survol { BLANC } else { GRIS }, if t == Tri::Taille { Sens::Droite } else { Sens::Gauche });
                    uni((r.0, r.1 + r.3 - 1.0, r.2, 1.0), 0.1, 0xFF35353A);
                }
                Cible::Rang(n) => {
                    let o = &self.onglets[self.actif];
                    let g = o.fiches[o.vues[n]].clone();
                    let (choisie, curseur, vise) = (o.choisies.contains(&g.chemin), o.curseur == n, !o.choisies.is_empty());
                    let (petite, grande) = self.preparer(&g, ech(h, ICONE));
                    let petite = self.icones.get(&petite).and_then(Option::as_ref);
                    let encre = if g.cache { GRIS } else { BLANC };
                    if self.vue_icones {
                        let b = (r.0 + (r.2 - e(ICONE as f32)) / 2.0, r.1 + e(10.0), e(ICONE as f32), e(ICONE as f32));
                        if choisie || survol { uni((b.0 - e(8.0), b.1 - e(6.0), b.2 + e(16.0), b.3 + e(12.0)), 10.0, if choisie { 0xFF3F3F46 } else { 0xFF2B2B2F }); }
                        if let Some(i) = self.grandes.get(&grande).and_then(Option::as_ref).or(petite) { c.image_dans(i, b); }
                        let t = (r.0 + e(4.0), b.1 + b.3 + e(9.0), r.2 - e(8.0), e(36.0));
                        // Sur le nom d'un element choisi, une pastille de la largeur du texte.
                        if choisie { let (lt, hb) = c.mesurer(&g.nom, t.2, e(12.5)); uni((t.0 + (t.2 - lt) / 2.0 - e(3.0), t.1 - e(1.0), lt + e(6.0), hb.min(t.3) + e(2.0)), 5.0, BLEU); }
                        c.paragraphe(&g.nom, t, e(12.5), encre);
                    } else {
                        if choisie { uni(r, 6.0, 0xFF2A66CC); } else if survol { uni(r, 6.0, LEGER); } else if n % 2 == 1 { uni(r, 6.0, 0xFF242427); }
                        if curseur && !choisie && vise { c.bord((r.0 + 0.5, r.1 + 0.5, r.2 - 1.0, r.3 - 1.0), e(6.0), BLEU, 1.0); }
                        if let Some(i) = petite { c.image_dans(i, (r.0 + e(8.0), r.1 + e(5.0), e(20.0), e(20.0))); }
                        let second = if choisie { 0xFFDCE6FA } else { GRIS };
                        c.ecrire(&g.nom, (r.0 + e(36.0), r.1, (d - r.0 - e(40.0)).max(1.0), r.3), e(13.0), false, encre, Sens::Gauche);
                        c.ecrire(&date_lisible(g.date), (d + e(14.0), r.1, tl - d - e(14.0), r.3), e(12.0), false, second, Sens::Gauche);
                        if !g.dossier { c.ecrire(&taille_lisible(g.taille), (tl, r.1, (r.0 + r.2 - tl - e(12.0)).max(1.0), r.3), e(12.0), false, second, Sens::Droite); }
                    }
                }
                Cible::Chemin => {
                    uni((cote + 1.0, r.1, lf, 1.0), 0.1, 0xFF35353A);
                    let o = &self.onglets[self.actif];
                    // Dans la corbeille, on veut savoir d'ou vient ce qu'on a choisi.
                    let s = match o.fiches.iter().find(|f| o.choisies.contains(&f.chemin)) { Some(f) if !f.origine.is_empty() => format!("Vient de {}", f.origine), _ => chemin_lisible(&o.chemin) };
                    c.ecrire(&s, bouts(r, 14.0, 4.0), e(11.5), false, if survol { BLANC } else { GRIS }, Sens::Gauche);
                }
            }
        }
        let zone = f(self.cadre_liste(h));
        let v = self.visibles(h);
        let o = &self.onglets[self.actif];
        let vide = if o.charge { "Lecture…" } else if !o.erreur.is_empty() { &o.erreur } else if !o.filtre.is_empty() { "Aucun nom ne correspond" } else if o.chemin == Path::new(CORBEILLE) { "La corbeille est vide" } else { "Dossier vide" };
        if o.vues.is_empty() { c.ecrire(vide, zone, e(14.0), false, GRIS, Sens::Centre); }
        if o.vues.len() > v {
            let hp = (zone.3 * v as f32 / o.vues.len() as f32).max(e(28.0));
            let y = (zone.3 - hp) * (o.haut as f32 / (o.vues.len() - v) as f32).min(1.0);
            uni((lf - e(9.0), zone.1 + y, e(6.0), hp), 3.0, 0x70FFFFFF);
        }
        let s = |n: usize| if n > 1 { "s" } else { "" };
        let mut t = format!("{} élément{}", o.vues.len(), s(o.vues.len()));
        if !o.choisies.is_empty() {
            let total: u64 = o.fiches.iter().filter(|f| !f.dossier && o.choisies.contains(&f.chemin)).map(|f| f.taille).sum();
            t = format!("{} sur {} choisi{}", o.choisies.len(), o.vues.len(), s(o.choisies.len()));
            if total > 0 { t += &format!(", {}", taille_lisible(total)); }
        }
        c.ecrire(&t, (lf - e(260.0), hf - e(PIED as f32), e(246.0), e(PIED as f32)), e(11.5), false, GRIS, Sens::Droite);
        self.calque = Some(c);
        // Pour les essais.
        unsafe { let _ = SetPropW(h, w!("CoquilleChoix"), HANDLE(self.onglets[self.actif].choisies.len() as *mut _)); }
    }
    fn montrer_en(&mut self, h: HWND, icones: bool) {
        self.vue_icones = icones;
        reg_ecrire(CLE, "Vue", if icones { "icones" } else { "liste" });
        self.o().haut = 0; self.suivre(h);
    }
    // ---- champ de saisie partage : chemin ou nouveau nom ----
    fn editer(&mut self, h: HWND, g: Champ) {
        let mut r = RECT::default();
        unsafe { let _ = GetClientRect(h, &mut r); }
        let e = |v| ech(h, v);
        let (z, s, fin) = match g {
            Champ::Chemin => (cadre(e(COTE + 122), e(16), r.right - e(COTE + 122 + 290), e(20)), self.o().chemin.display().to_string(), usize::MAX),
            Champ::Nom => {
                self.suivre(h);
                let n = self.o().curseur;
                if self.corbeille() { return; }
                let Some(f) = ({ let o = self.o(); o.vues.get(n).map(|i| o.fiches[*i].clone()) }) else { return };
                if f.chemin.parent().is_none() { return; }
                self.choisir(n, false, false);
                // Comme partout : l'extension n'est pas selectionnee.
                let fin = if f.dossier { usize::MAX } else { Path::new(&f.nom).file_stem().map_or(usize::MAX, |s| s.to_string_lossy().encode_utf16().count()) };
                let c = self.case(h, n);
                (if self.vue_icones { cadre(c.left, c.top + e(ICONE + 18), c.right - c.left, e(20)) } else { cadre(c.left + e(38), c.top + e(6), colonnes(h, r.right)[0] - c.left - e(42), e(19)) }, f.nom, fin)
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
                let p = if s.eq_ignore_ascii_case("ce pc") { PathBuf::new() } else if s.eq_ignore_ascii_case("corbeille") || s == CORBEILLE { PathBuf::from(CORBEILLE) } else { PathBuf::from(developper(s)) };
                if p.as_os_str().is_empty() || p == Path::new(CORBEILLE) || p.is_dir() { self.aller(h, p); } else if p.is_file() { ouvrir(&p, ""); } else { message(h, &format!("« {s} » est introuvable."), MB_ICONINFORMATION); }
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
        if d.as_os_str().is_empty() || self.corbeille() { return; }
        if let Some((v, couper)) = prendre(h) {
            if couper { unsafe { if OpenClipboard(h).is_ok() { let _ = EmptyClipboard(); let _ = CloseClipboard(); } } }
            coque::executer_a_cote(if couper { Operation::Deplacer(v, d) } else { Operation::Copier(v, d) }, h, CHANGE);
        }
    }
    fn creer_dossier(&mut self, h: HWND) {
        let d = self.o().chemin.clone();
        if d.as_os_str().is_empty() || self.corbeille() { return; }
        match nouveau_dossier(&d) { Some(p) => { self.o().filtre.clear(); self.o().viser = Some(p); self.charger(h); } None => { message(h, "Impossible de créer un dossier ici.", MB_ICONWARNING); } }
    }
    fn vider(&mut self, h: HWND) { unsafe { let _ = SHEmptyRecycleBinW(h, None, 0); } self.charger(h); }
    fn clic_droit(&mut self, h: HWND, sur: bool) {
        if self.corbeille() {
            if sur { match menu(h, &["Restaurer", "", "Supprimer définitivement"]) { Some(0) => self.vers_corbeille(h, true), Some(2) => self.vers_corbeille(h, false), _ => {} } }
            else if menu(h, &["Vider la corbeille"]).is_some() { self.vider(h); }
            return;
        }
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
            VK_LEFT if self.vue_icones => va(self, c.saturating_sub(1)),
            VK_RIGHT if self.vue_icones => va(self, c + 1),
            VK_DOWN => { let i = if self.o().choisies.is_empty() && c == 0 { 0 } else { c + self.cols(h) }; va(self, i) }
            VK_UP => { let i = c.saturating_sub(self.cols(h)); va(self, i) }
            VK_NEXT => va(self, c + v),
            VK_PRIOR => va(self, c.saturating_sub(v)),
            VK_HOME => va(self, 0),
            VK_END => va(self, n),
            VK_RETURN => self.lancer(h),
            VK_F2 => self.editer(h, Champ::Nom),
            VK_F5 => self.charger(h),
            VK_DELETE if self.corbeille() => self.vers_corbeille(h, false),
            VK_DELETE => { let s = self.selection(); if !s.is_empty() && s.iter().all(|p| p.parent().is_some()) { coque::executer_a_cote(if maj { Operation::Detruire(s) } else { Operation::Corbeille(s) }, h, CHANGE); } }
            VK_ESCAPE => { if self.o().filtre.is_empty() { self.o().choisies.clear(); } self.o().filtre.clear(); self.filtrer(); }
            VK_BACK => { if self.o().filtre.pop().is_none() { self.parent(h); } else { self.filtrer(); } }
            VK_TAB if ctrl => { let n = self.onglets.len(); self.actif = (self.actif + if maj { n - 1 } else { 1 }) % n; self.charger(h); }
            _ if ctrl => match k.0 as u8 {
                b'A' => { let o = self.o(); o.choisies = o.vues.iter().map(|i| o.fiches[*i].chemin.clone()).collect(); }
                b'1' => self.montrer_en(h, true),
                b'2' => self.montrer_en(h, false),
                b'C' | b'X' if self.corbeille() => {}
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
        if self.corbeille() { return; }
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
fn colonnes(h: HWND, l: i32) -> [i32; 2] { let t = l - ech(h, 110); [(t - ech(h, 150)).max(ech(h, COTE + 100)), t.max(ech(h, COTE + 200))] }
/// Avance de `d` lignes sans jamais depasser la derniere page. `c` : elements par ligne, `v` : elements visibles.
fn defiler(haut: usize, n: usize, c: usize, v: usize, d: isize) -> usize {
    let fin = n.div_ceil(c).saturating_sub(v / c);
    (haut / c).saturating_add_signed(d).min(fin) * c
}
fn titre(p: &Path) -> String {
    if p.as_os_str().is_empty() { "Ce PC".into() } else if p == Path::new(CORBEILLE) { "Corbeille".into() } else { p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned() }
}
fn chemin_lisible(p: &Path) -> String { if p.as_os_str().is_empty() || p == Path::new(CORBEILLE) { titre(p) } else { p.display().to_string() } }
/// Le fil qui lit les grandes icones et les apercus, un par un.
fn atelier(h: HWND, r: std::sync::mpsc::Receiver<Demande>) {
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        for d in r {
            let Some(p) = coque::vignette(d.chemin.as_os_str(), d.taille, d.icone) else { continue };
            let b = Box::into_raw(Box::new((d.cle, p)));
            if PostMessageW(HWND(h as *mut _), IMAGE, WPARAM(0), LPARAM(b as isize)).is_err() { drop(Box::from_raw(b)); }
        }
    });
}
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
    if let Some(r) = sans_titre(h, m, w, l, |x, y| y < ech(h, OUTILS) && cible(f, x, y).is_none()) { return r; }
    match m {
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut p);
            f.peindre(h, r.right.max(1), r.bottom.max(1));
            if let Some(c) = &f.calque { c.copier(dc); }
            let _ = EndPaint(h, &p);
        }
        IMAGE => { let (k, (p, l, ht)) = *Box::from_raw(l.0 as *mut (String, coque::Pixels)); f.grandes.insert(k, Image::depuis_pixels(p, l, ht)); redessiner(h); }
        // Le champ de saisie, aux couleurs de la fenetre.
        WM_CTLCOLOREDIT => { let dc = HDC(w.0 as *mut _); SetTextColor(dc, COLORREF(0xF7F2F2)); SetBkColor(dc, COLORREF(0x423C3C)); SetDCBrushColor(dc, COLORREF(0x423C3C)); return LRESULT(GetStockObject(DC_BRUSH).0 as isize); }
        WM_ERASEBKGND => return LRESULT(1),
        LU => f.arriver(h, *Box::from_raw(l.0 as *mut Lecture)),
        CHANGE => if (w.0 == 0 || w.0 == f.jeton) && f.genre.is_none() { f.charger(h); },
        VALIDER => f.valider(h, true),
        ANNULER => f.valider(h, false),
        WM_GETMINMAXINFO => { let i = &mut *(l.0 as *mut MINMAXINFO); i.ptMinTrackSize = POINT { x: ech(h, 720), y: ech(h, 360) }; }
        WM_KEYDOWN | WM_SYSKEYDOWN => if !f.touche(h, VIRTUAL_KEY(w.0 as u16)) { return DefWindowProcW(h, m, w, l); },
        WM_SYSCHAR => {}
        WM_CHAR => if let Some(c) = char::from_u32(w.0 as u32).filter(|c| !c.is_control()) {
            // Taper filtre la liste ; une espace en tete serait invisible.
            if GetKeyState(VK_CONTROL.0 as i32) >= 0 || GetKeyState(VK_MENU.0 as i32) < 0 { if c != ' ' || !f.o().filtre.is_empty() { f.o().filtre.push(c); f.o().curseur = 0; f.filtrer(); f.choisir(0, false, false); redessiner(h); } }
        },
        WM_MOUSEWHEEL => { let n = if f.vue_icones { 1 } else { 3 }; f.defiler(h, if (w.0 >> 16) as i16 > 0 { -n } else { n }); redessiner(h); }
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
                Some(Cible::Filtre) => { f.o().filtre.clear(); f.filtrer(); }
                Some(Cible::Vue(v)) => f.montrer_en(h, v),
                Some(Cible::Restaurer) => f.vers_corbeille(h, true),
                Some(Cible::Vider) => if !f.o().fiches.is_empty() { f.vider(h); },
                Some(Cible::Chemin) => f.editer(h, Champ::Chemin),
                Some(Cible::Cote(i)) => { let p = f.cotes[i].chemin.clone(); f.aller(h, p); }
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
            Some(Cible::Cote(i)) => { let p = f.cotes[i].chemin.clone(); f.ouvrir_onglet(h, p); }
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
                Some(Cible::Cote(i)) => f.cotes[i].chemin.clone(),
                _ => ici,
            };
            if dest == Path::new(CORBEILLE) { coque::executer_a_cote(Operation::Corbeille(v), h, CHANGE); } else { deplacer_ou_copier(h, v, dest); }
        }
        WM_DPICHANGED => { let n = &*(l.0 as *const RECT); let _ = SetWindowPos(h, None, n.left, n.top, n.right - n.left, n.bottom - n.top, SWP_NOZORDER | SWP_NOACTIVATE); redessiner(h); }
        WM_SIZE => { f.valider(h, false); f.defiler(h, 0); redessiner(h); }
        // « 1 » : un disque ou une cle vient d'etre branche ou retire.
        WM_DEVICECHANGE => { f.cotes = cotes(); if f.o().chemin.as_os_str().is_empty() { f.charger(h); } redessiner(h); }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
fn cotes() -> Vec<Cote> {
    let mut v = vec![];
    for (n, symbole, id) in [("Dossier personnel", MAISON, &FOLDERID_Profile), ("Bureau", ECRAN, &FOLDERID_Desktop), ("Téléchargements", RECU, &FOLDERID_Downloads), ("Documents", PAPIER, &FOLDERID_Documents), ("Images", PHOTO, &FOLDERID_Pictures), ("Musique", MUSIQUE, &FOLDERID_Music), ("Vidéos", FILM, &FOLDERID_Videos)] {
        if let Some(chemin) = coque::dossier_connu(id) { v.push(Cote { nom: n.into(), chemin, symbole, titre: v.is_empty().then_some("Favoris") }); }
    }
    v.push(Cote { nom: "Ce PC".into(), chemin: PathBuf::new(), symbole: ORDI, titre: Some("Emplacements") });
    v.extend(lecteurs().into_iter().map(|f| Cote { nom: f.nom, chemin: f.chemin, symbole: DISQUE, titre: None }));
    v.push(Cote { nom: "Corbeille".into(), chemin: CORBEILLE.into(), symbole: POUBELLE, titre: None });
    v
}
/// `choisir` : montrer le dossier parent, avec cet element selectionne.
pub fn fenetre(depart: Option<PathBuf>, choisir: bool) {
    unsafe {
        let _ = OleInitialize(None);
        demarrer();
        let (demandes, recues) = std::sync::mpsc::channel();
        let vue_icones = reg_lire(windows::Win32::System::Registry::HKEY_CURRENT_USER, CLE, "Vue").as_deref() == Some("icones");
        let mut p = depart.unwrap_or_default();
        // « C: » seul designerait le dossier courant de ce disque.
        if p.as_os_str().len() == 2 { p.push("\\"); }
        let mut viser = None;
        if (choisir && p.exists()) || p.is_file() { if let Some(q) = p.parent().map(Path::to_path_buf) { viser = Some(std::mem::replace(&mut p, q)); } }
        let f = Fenetre { onglets: vec![onglet(p)], actif: 0, tri: (Tri::Nom, false), caches: false, jeton: 0, veille: Arc::new(AtomicUsize::new(0)), cotes: cotes(), icones: HashMap::new(), grandes: HashMap::new(), demandes, calque: None, vue_icones, champ: HWND::default(), genre: None, survol: None, glisse: None, a_reduire: None, suivi: false };
        let h = creer(Forme { classe: "CoquilleFichiers", titre: "Fichiers", ex: WS_EX_ACCEPTFILES, style: WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, cadre: RECT { left: CW_USEDEFAULT, top: CW_USEDEFAULT, right: CW_USEDEFAULT + 1000, bottom: CW_USEDEFAULT + 640 }, double_clic: true }, procedure, f);
        atelier(h, recues);
        centrer(h, 1000, 640);
        let champ = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), None, WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32), 0, 0, 10, 10, h, None, None, None).unwrap_or_default();
        let _ = SetWindowSubclass(champ, Some(procedure_champ), 1, 0);
        let _ = SHAutoComplete(champ, SHACF_FILESYS_DIRS);
        let f = etat::<Fenetre>(h).unwrap();
        f.champ = champ;
        f.o().viser = viser;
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
    fn f(nom: &str, dossier: bool, taille: u64) -> Fiche { Fiche { nom: nom.into(), chemin: nom.into(), dossier, taille, date: taille, cache: false, origine: String::new() } }
    #[test]
    fn tri_humain() {
        let mut v = vec![f("photo 10", false, 1), f("photo 2", false, 5), f("zoo", true, 0), f("Abri", true, 0)];
        trier(&mut v, (Tri::Nom, false));
        assert_eq!(v.iter().map(|x| x.nom.as_str()).collect::<Vec<_>>(), ["Abri", "zoo", "photo 2", "photo 10"]);
        trier(&mut v, (Tri::Taille, true));
        assert_eq!(v[2].nom, "photo 2");
    }
    #[test]
    fn defilement() {
        // 23 elements par 5, 2 lignes visibles : 5 lignes, donc on s'arrete a la quatrieme.
        assert_eq!([defiler(0, 23, 5, 10, 1), defiler(10, 23, 5, 10, 9), defiler(5, 23, 5, 10, -3), defiler(7, 23, 5, 10, 0), defiler(3, 2, 1, 10, 3)], [5, 15, 0, 5, 0]);
        assert_eq!([titre(Path::new("")), titre(Path::new(CORBEILLE)), titre(Path::new(r"C:\Users\moi"))], ["Ce PC", "Corbeille", "moi"]);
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
