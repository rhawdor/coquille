//! Le Dock : programmes epingles et ouverts, qui grossissent sous la souris.
use crate::{barre::{self, Tache}, commun::*, coque, lisse::*, menu};
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TAILLE: f32 = 48.0;
const ECART: f32 = 8.0;
const GAIN: f32 = 0.6;
/// Hauteur gardee libre sous les fenetres agrandies.
pub const RESERVE: i32 = 78;
const CLE: &str = r"Software\Coquille";
use crate::coque::CORBEILLE;

/// Notre fenetre de reglages a sa propre icone, a part de Fichiers.
pub const REGLAGES: &str = "coquille:reglages";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Genre { Lanceur, Fichiers, Prog, Corbeille }
struct App { genre: Genre, prog: String, nom: String, fenetres: Vec<isize>, appelle: bool }
/// Ce qui s'affiche a droite des icones.
#[derive(Clone, PartialEq, Default)]
pub struct Etat { pub volume: Option<(u32, bool)>, pub batterie: Option<(u8, bool)>, pub en_ligne: bool, pub sans_fil: bool, pub plateau: bool, pub heure: String, pub date: String }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Bloc { Plateau, Centre, Horloge }
static ANCRES: [std::sync::atomic::AtomicI32; 2] = [std::sync::atomic::AtomicI32::new(0), std::sync::atomic::AtomicI32::new(0)];
/// Bord droit du Dock, et milieu de la fleche des programmes en arriere-plan, en pixels d'ecran.
pub fn ancre() -> i32 { ANCRES[0].load(std::sync::atomic::Ordering::Relaxed) }
pub fn ancre_plateau() -> i32 { ANCRES[1].load(std::sync::atomic::Ordering::Relaxed) }
struct Dock {
    etat: Etat, bloc: Option<Bloc>,
    menu: HWND, apps: Vec<App>, taches: Vec<Tache>, active: isize, epingles: Vec<String>, images: HashMap<String, Option<Image>>,
    calque: Option<Calque>, souris: Option<f32>, derniere: f32, grossi: f32, sauts: HashMap<String, Instant>, anime: bool, suivi: bool,
}

/// Place de chaque icone : (centre, taille), autour de 0. Le point sous la souris ne bouge pas quand tout grossit.
fn disposer(n: usize, t: f32, e: f32, souris: f32, g: f32) -> Vec<(f32, f32)> {
    if n == 0 { return vec![]; }
    let pas = t + e;
    let gauche = -(n as f32) * pas / 2.0;
    let m = souris.clamp(gauche, -gauche);
    let portee = pas * 2.6;
    let tailles: Vec<f32> = (0..n).map(|i| {
        let d = (m - (gauche + (i as f32 + 0.5) * pas)).abs();
        if d >= portee { t } else { t * (1.0 + GAIN * g * (std::f32::consts::FRAC_PI_2 * d / portee).cos().powi(2)) }
    }).collect();
    let k = (((m - gauche) / pas) as usize).min(n - 1);
    let part = (m - gauche) / pas - k as f32;
    let avant: f32 = tailles[..k].iter().map(|x| x + e).sum();
    let mut x = m - avant - part * (tailles[k] + e);
    tailles.into_iter().map(|s| { let c = x + (s + e) / 2.0; x += s + e; (c, s) }).collect()
}

/// Nom lisible d'un programme, lu dans le fichier (« Bloc-notes » plutot que « notepad »).
pub fn nom_programme(p: &str) -> String {
    use windows::Win32::Storage::FileSystem::*;
    let simple = || Path::new(p).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    unsafe {
        let c = large(p);
        let n = GetFileVersionInfoSizeW(ptr(&c), None);
        if n == 0 { return simple(); }
        let mut t = vec![0u8; n as usize];
        if GetFileVersionInfoW(ptr(&c), 0, n, t.as_mut_ptr() as _).is_err() { return simple(); }
        let lire = |k: &str| { let k = large(k); let (mut q, mut l) = (std::ptr::null_mut(), 0u32); (VerQueryValueW(t.as_ptr() as _, ptr(&k), &mut q, &mut l).as_bool() && l > 0 && !q.is_null()).then_some((q, l)) };
        let Some((q, _)) = lire(r"\VarFileInfo\Translation") else { return simple() };
        let (langue, page) = (*(q as *const u16), *(q as *const u16).add(1));
        let Some((q, l)) = lire(&format!(r"\StringFileInfo\{langue:04x}{page:04x}\FileDescription")) else { return simple() };
        let s = etroit(std::slice::from_raw_parts(q as *const u16, l as usize)).trim().trim_end_matches(".exe").to_string();
        if s.is_empty() || s.chars().count() > 40 { simple() } else { s }
    }
}
fn navigateur() -> Option<String> {
    let mut t = [0u16; 520];
    let mut n = 520;
    let r = unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, windows::core::w!("http"), windows::core::w!("open"), windows::core::PWSTR(t.as_mut_ptr()), &mut n) };
    Some(etroit(&t)).filter(|p| r.is_ok() && Path::new(p).is_file() && !p.to_lowercase().ends_with("openwith.exe") && !p.to_lowercase().ends_with("launchwinapp.exe"))
}

impl Dock {
    fn enregistrer(&self) { reg_ecrire(CLE, "Dock", &self.epingles.join("|")); }
    fn composer(&mut self) {
        let moi = moi().to_string_lossy().into_owned();
        let pareil = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        let app = |genre, prog: &str, nom: &str| App { genre, prog: prog.into(), nom: nom.into(), fenetres: vec![], appelle: false };
        let mut noms: HashMap<String, String> = self.apps.drain(..).map(|a| (a.prog, a.nom)).collect();
        let mut nom = |p: &str| noms.remove(p).unwrap_or_else(|| nom_programme(p));
        let mut v = vec![app(Genre::Lanceur, "", "Applications"), app(Genre::Fichiers, &moi, "Fichiers")];
        for p in &self.epingles { v.push(app(Genre::Prog, p, &nom(p))); }
        for t in &self.taches {
            let i = v.iter().position(|a| a.genre != Genre::Lanceur && pareil(&a.prog, &t.prog)).unwrap_or_else(|| {
                // Sans chemin connu (applis du Store, programme protege), la fenetre fait foi.
                let n = if t.prog == REGLAGES { "Réglages".into() } else if Path::new(&t.prog).is_absolute() { nom(&t.prog) } else { t.titre.clone() };
                v.push(app(Genre::Prog, &t.prog, &n)); v.len() - 1
            });
            v[i].fenetres.push(t.h);
            v[i].appelle |= t.appelle;
        }
        v.push(app(Genre::Corbeille, CORBEILLE, "Corbeille"));
        self.apps = v;
        for a in &self.apps {
            if a.genre != Genre::Prog || self.images.contains_key(&a.prog) { continue; }
            let secours = self.taches.iter().find(|t| t.prog == a.prog).map_or(0, |t| t.icone);
            self.images.insert(a.prog.clone(), image_de(&a.prog, secours));
        }
        let apps = &self.apps;
        self.images.retain(|k, _| apps.iter().any(|a| a.prog == *k));
    }
    fn places(&self, e: f32) -> Vec<(f32, f32)> { disposer(self.apps.len(), TAILLE * e, ECART * e, self.derniere, self.grossi) }
    /// Trop d'icones : tout retrecit plutot que de deborder.
    fn echelle(&self) -> f32 {
        let e = unsafe { GetDpiForSystem() as f32 / 96.0 };
        e.min((barre::ecran().right as f32 - 40.0) / (self.apps.len() as f32 * (TAILLE + ECART) + 180.0 + self.largeur()))
    }
    fn blocs(&self) -> Vec<(Bloc, f32)> {
        let mut v = vec![];
        if self.etat.plateau { v.push((Bloc::Plateau, 30.0)); }
        v.push((Bloc::Centre, 38.0 + if self.etat.volume.is_some() { 24.0 } else { 0.0 } + if self.etat.batterie.is_some() { 44.0 } else { 0.0 }));
        v.push((Bloc::Horloge, 84.0));
        v
    }
    fn largeur(&self) -> f32 { self.blocs().iter().map(|b| b.1).sum::<f32>() + 10.0 }
    /// Le milieu des icones, dans le calque : elles laissent la place aux blocs de droite.
    fn milieu(&self, e: f32) -> f32 { self.calque.as_ref().map_or(0.0, |c| c.l as f32 / 2.0) - self.largeur() * e / 2.0 }
    fn bloc_sous(&self, x: f32) -> Option<Bloc> {
        let e = self.echelle();
        let z = *self.places(e).last()?;
        let mut g = self.milieu(e) + z.0 + (z.1 + ECART * e) / 2.0;
        if x < g { return None; }
        g += 5.0 * e;
        self.blocs().into_iter().find(|(_, l)| { g += l * e; x < g }).map(|b| b.0)
    }
    fn sous(&self, l: LPARAM) -> Option<usize> {
        let e = self.echelle();
        let x = point(l).0 as f32 - self.milieu(e);
        self.places(e).iter().position(|(m, t)| (x - m).abs() <= (t + ECART * e) / 2.0)
    }
    fn dessiner(&mut self, h: HWND) {
        let e = self.echelle();
        let ecr = barre::ecran();
        let l = ((self.apps.len() as f32 * (TAILLE + ECART) + 180.0 + self.largeur()) * e) as i32;
        let ht = (150.0 * e) as i32;
        if self.calque.as_ref().map(|c| (c.l, c.h)) != Some((l, ht)) { self.calque = Calque::neuf(l, ht); }
        let Some(c) = &self.calque else { return };
        let p = self.places(e);
        let (Some(a), Some(z)) = (p.first(), p.last()) else { return };
        c.vider();
        let (mx, bas) = (self.milieu(e), ht as f32 - 6.0 * e);
        let (g, d) = (mx + a.0 - a.1 / 2.0 - 10.0 * e, mx + z.0 + (z.1 + ECART * e) / 2.0 + self.largeur() * e);
        let plaque = (g, bas - 68.0 * e, d - g, 67.0 * e);
        c.carre(plaque, 18.0 * e, 0xC8404046, 0xD02A2A2E);
        c.bord(plaque, 18.0 * e, 0x38FFFFFF, 1.0);
        let xs = mx + z.0 - (z.1 + ECART * e) / 2.0;
        c.carre((xs - 0.5, bas - 56.0 * e, 1.0, 42.0 * e), 0.5, 0x50FFFFFF, 0x50FFFFFF);
        let survol = self.souris.and_then(|x| p.iter().position(|(m, t)| (x - m).abs() <= (t + ECART * e) / 2.0));
        for (i, (app, (m, t))) in self.apps.iter().zip(&p).enumerate() {
            let saut = self.sauts.get(&app.prog).map_or(0.0, |s| { let x = s.elapsed().as_secs_f32(); if x < 1.0 { (x * std::f32::consts::TAU).sin().abs() * 14.0 * e } else { 0.0 } });
            let (x, y) = (mx + m - t / 2.0, bas - 12.0 * e - t - saut);
            dessin(c, app, self.images.get(&app.prog).and_then(|i| i.as_ref()), x, y, *t);
            if !app.fenetres.is_empty() { c.rond(mx + m, bas - 6.0 * e, 4.0 * e, if app.appelle { 0xFFFF9F0A } else { 0xE0F2F2F7 }); }
            if survol == Some(i) && self.grossi > 0.6 { c.etiquette(&app.nom, mx + m, y - 6.0 * e, 13.0 * e); }
        }
        let (gauche, mut x) = ((ecr.right - l) / 2, mx + z.0 + (z.1 + ECART * e) / 2.0);
        c.carre((x, bas - 56.0 * e, 1.0, 42.0 * e), 0.5, 0x50FFFFFF, 0x50FFFFFF);
        x += 5.0 * e;
        for (q, lb) in self.blocs() {
            let r = (x, bas - 58.0 * e, lb * e, 47.0 * e);
            if self.bloc == Some(q) { c.carre((r.0 + e, r.1, r.2 - 2.0 * e, r.3), 11.0 * e, 0x2CFFFFFF, 0x2CFFFFFF); }
            let s = &self.etat;
            match q {
                Bloc::Plateau => { c.symbole(HAUT, r, 12.0 * e, BLANC); ANCRES[1].store(gauche + (r.0 + r.2 / 2.0) as i32, std::sync::atomic::Ordering::Relaxed); }
                Bloc::Centre => {
                    let mut k = r.0 + 7.0 * e;
                    c.symbole(if s.sans_fil { WIFI } else { CABLE }, (k, r.1, 24.0 * e, r.3), 15.0 * e, if s.en_ligne { BLANC } else { 0xFFE0A050 });
                    k += 24.0 * e;
                    // Haut-parleur avec zero a trois ondes, selon le volume.
                    if let Some((v, m)) = s.volume { c.symbole(if m { MUET } else { ONDES[(v as usize + 33) / 34] }, (k, r.1, 24.0 * e, r.3), 15.0 * e, if m { 0xFFE0A050 } else { BLANC }); k += 24.0 * e; }
                    if let Some((p, sec)) = s.batterie { c.ecrire(&format!("{p} %"), (k, r.1, 46.0 * e, r.3), 12.0 * e, false, if sec { 0xFF7BD88F } else if p < 20 { 0xFFE0A050 } else { BLANC }, Sens::Centre); }
                }
                Bloc::Horloge => {
                    c.ecrire(&s.heure, (r.0, r.1 + 4.0 * e, r.2, 22.0 * e), 16.0 * e, true, BLANC, Sens::Centre);
                    c.ecrire(&s.date, (r.0, r.1 + 25.0 * e, r.2, 16.0 * e), 11.0 * e, false, 0xFFC8C8D0, Sens::Centre);
                }
            }
            let info = match q { Bloc::Plateau => "Applications en arrière-plan", Bloc::Centre => "Centre de contrôle", Bloc::Horloge => "" };
            if self.bloc == Some(q) && !info.is_empty() { c.etiquette(info, r.0 + r.2 / 2.0, r.1 - 14.0 * e, 13.0 * e); }
            x += r.2;
        }
        ANCRES[0].store(gauche + d as i32, std::sync::atomic::Ordering::Relaxed);
        // Pour les essais : ou se trouvent les icones, en pixels d'ecran.
        unsafe { let _ = SetPropW(h, windows::core::w!("CoquilleMilieu"), HANDLE((gauche + mx as i32) as isize as *mut _)); }
        c.montrer(h, gauche, ecr.bottom - ht);
    }
    fn animer(&mut self, h: HWND) { if !self.anime { self.anime = true; unsafe { SetTimer(h, 1, 15, None); } } }
    fn lancer(&mut self, h: HWND, n: usize) {
        let Some(a) = self.apps.get(n) else { return };
        match a.genre {
            Genre::Lanceur => return menu::tout_montrer(self.menu),
            Genre::Corbeille => { ouvrir_dossier(CORBEILLE.as_ref()); }
            _ if a.fenetres.is_empty() => { if a.genre == Genre::Fichiers { ouvrir_dossier("".as_ref()); } else { ouvrir(&a.prog, ""); } }
            _ => unsafe {
                let ici = a.fenetres.iter().position(|f| *f == self.active && !IsIconic(HWND(*f as *mut _)).as_bool());
                match ici {
                    Some(_) if a.fenetres.len() == 1 => { let _ = ShowWindowAsync(HWND(self.active as *mut _), SW_MINIMIZE); }
                    // Un clic de plus passe a la fenetre suivante du meme programme.
                    Some(i) => barre::activer(HWND(a.fenetres[(i + 1) % a.fenetres.len()] as *mut _)),
                    None => barre::activer(HWND(a.fenetres[0] as *mut _)),
                }
                return;
            },
        }
        self.sauts.insert(self.apps[n].prog.clone(), Instant::now());
        self.animer(h);
    }
    fn clic_droit(&mut self, h: HWND, n: usize) {
        let Some(a) = self.apps.get(n) else { return };
        let (genre, prog, fen) = (a.genre, a.prog.clone(), a.fenetres.clone());
        match genre {
            Genre::Lanceur => menu::tout_montrer(self.menu),
            Genre::Corbeille => match menu(h, &["Ouvrir", "Vider la corbeille"]) { Some(0) => self.lancer(h, n), Some(1) => unsafe { let _ = SHEmptyRecycleBinW(h, None, 0); }, _ => {} },
            _ => {
                let mut l: Vec<String> = fen.iter().map(|f| self.taches.iter().find(|t| t.h == *f).map_or("…".into(), |t| t.titre.replace('&', "&&"))).collect();
                let nf = l.len();
                if nf > 0 { l.push(String::new()); }
                l.push(if prog == REGLAGES { "Ouvrir les réglages" } else { "Nouvelle fenêtre" }.into());
                let garde = self.epingles.iter().any(|p| p.eq_ignore_ascii_case(&prog));
                let ici = l.len();
                if genre == Genre::Prog && Path::new(&prog).is_absolute() { l.push(if garde { "Retirer du Dock".into() } else { "Garder dans le Dock".into() }); }
                let fermer = l.len() + 1;
                if nf > 0 { l.push(String::new()); l.push(if nf > 1 { "Fermer toutes les fenêtres".into() } else { "Fermer".into() }); }
                let v: Vec<&str> = l.iter().map(|s| s.as_str()).collect();
                match menu(h, &v) {
                    Some(i) if i < nf => barre::activer(HWND(fen[i] as *mut _)),
                    Some(i) if i + 1 == ici => { if genre == Genre::Fichiers { ouvrir_dossier("".as_ref()); } else if prog == REGLAGES { crate::centre::ouvrir_reglages("affichage"); } else { ouvrir(&prog, ""); } }
                    Some(i) if i == fermer => for f in fen { unsafe { let _ = PostMessageW(HWND(f as *mut _), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)); } },
                    Some(i) if i == ici => {
                        if garde { self.epingles.retain(|p| !p.eq_ignore_ascii_case(&prog)); } else { self.epingles.push(prog); }
                        self.enregistrer(); self.composer();
                    }
                    _ => {}
                }
            }
        }
        self.dessiner(h);
    }
}
fn menu(h: HWND, l: &[&str]) -> Option<usize> { crate::commun::menu(h, l) }
fn image_de(prog: &str, secours: isize) -> Option<Image> {
    unsafe {
        // Demander 96 pixels au fichier lui-meme : l'icone reste nette une fois grossie.
        let mut c = [0u16; 260];
        for (a, b) in c.iter_mut().zip(prog.encode_utf16().take(259)) { *a = b; }
        let mut i = [HICON::default()];
        let n = if Path::new(prog).is_absolute() { PrivateExtractIconsW(&c, 0, 96, 96, Some(&mut i), None, 0) } else { 0 };
        if n > 0 && n != u32::MAX && !i[0].is_invalid() { let r = Image::depuis_icone(i[0].0 as isize, 96); let _ = DestroyIcon(i[0]); return r; }
        Image::depuis_icone(if secours != 0 { secours } else { coque::icone(Path::new("x.exe"), false, true, true) }, 48)
    }
}
/// Les icones de Coquille sont dessinees ici ; aucune image embarquee.
fn dessin(c: &Calque, a: &App, i: Option<&Image>, x: f32, y: f32, t: f32) {
    let u = t / 48.0;
    let r = |dx: f32, dy: f32, l: f32, h: f32| (x + dx * u, y + dy * u, l * u, h * u);
    match a.genre {
        Genre::Prog if a.prog == REGLAGES => {
            let haut = y;
            c.carre(r(2.0, 2.0, 44.0, 44.0), 11.0 * u, 0xFFB4B8C4, 0xFF6C7080);
            for (k, p) in [30.0, 16.0, 25.0].into_iter().enumerate() { let y = 13.0 + k as f32 * 11.0; c.carre(r(10.0, y - 1.5, 28.0, 3.0), 1.5 * u, 0xD0FFFFFF, 0xD0FFFFFF); c.rond(x + p * u, haut + y * u, 8.0 * u, 0xFFFFFFFF); }
        }
        Genre::Prog => if let Some(i) = i { c.image(i, x, y, t); } else { c.carre(r(3.0, 3.0, 42.0, 42.0), 10.0 * u, 0xFF6E6E78, 0xFF4A4A52); },
        Genre::Lanceur => {
            c.carre(r(2.0, 2.0, 44.0, 44.0), 11.0 * u, 0xFF5A5F73, 0xFF343747);
            for k in 0..9 { c.rond(x + (13.0 + (k % 3) as f32 * 11.0) * u, y + (13.0 + (k / 3) as f32 * 11.0) * u, 7.0 * u, [0xFFFF8A5C, 0xFFFFD25A, 0xFF7BD88F, 0xFF5CC8C0, 0xFFF2F2F7, 0xFF7AA8FF, 0xFFC79BFF, 0xFFFF8FB4, 0xFF9AA4B2][k]); }
        }
        Genre::Fichiers => {
            c.carre(r(2.0, 2.0, 44.0, 44.0), 11.0 * u, 0xFF7FE0D6, 0xFF2A9D9A);
            c.carre(r(10.0, 13.0, 14.0, 10.0), 3.0 * u, 0xFFE8FBF9, 0xFFE8FBF9);
            c.carre(r(10.0, 16.5, 28.0, 19.0), 3.5 * u, 0xFFFFFFFF, 0xFFD5F3F0);
        }
        Genre::Corbeille => {
            c.carre(r(11.0, 12.0, 26.0, 32.0), 6.0 * u, 0xD0E4E6EC, 0xD0A9AEBA);
            c.carre(r(7.0, 7.0, 34.0, 5.0), 2.5 * u, 0xF0F2F2F7, 0xF0D0D3DB);
            c.carre(r(19.0, 3.5, 10.0, 4.0), 2.0 * u, 0xF0F2F2F7, 0xF0F2F2F7);
            for k in 0..3 { c.carre(r(17.0 + k as f32 * 6.0, 18.0, 2.0, 20.0), 1.0 * u, 0x805A5F6B, 0x805A5F6B); }
        }
    }
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(d) = etat::<Dock>(h) else { return DefWindowProcW(h, m, w, l) };
    match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            if !d.suivi { let mut s = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; d.suivi = TrackMouseEvent(&mut s).is_ok(); }
            let b = d.bloc_sous(point(l).0 as f32);
            if b.is_some() {
                if b != d.bloc || d.souris.is_some() { d.bloc = b; d.souris = None; d.animer(h); }
                return LRESULT(0);
            }
            d.bloc = None;
            let x = point(l).0 as f32 - d.milieu(d.echelle());
            // Windows renvoie des mouvements immobiles quand la fenetre se redessine : les suivre ferait tourner a vide.
            if d.souris == Some(x) { return LRESULT(0); }
            d.souris = Some(x); d.derniere = x;
            if d.grossi < 1.0 { d.animer(h); } else { d.dessiner(h); }
        }
        WM_MOUSELEAVE => { d.suivi = false; d.souris = None; d.bloc = None; d.animer(h); }
        WM_TIMER => {
            let but = if d.souris.is_some() { 1.0 } else { 0.0 };
            d.grossi += (but - d.grossi) * 0.3;
            if (but - d.grossi).abs() < 0.02 { d.grossi = but; }
            d.sauts.retain(|_, s| s.elapsed().as_secs_f32() < 1.0);
            if d.grossi == but && d.sauts.is_empty() { d.anime = false; let _ = KillTimer(h, 1); }
            d.dessiner(h);
        }
        WM_LBUTTONUP if d.bloc_sous(point(l).0 as f32).is_some() => { let _ = PostMessageW(barre::poignee(), if d.bloc_sous(point(l).0 as f32) == Some(Bloc::Plateau) { barre::POCHES } else { crate::session::CENTRE }, WPARAM(0), LPARAM(0)); }
        WM_RBUTTONUP if d.bloc_sous(point(l).0 as f32).is_some() => match d.bloc_sous(point(l).0 as f32) {
            Some(Bloc::Horloge) => if menu(h, &["Régler la date et l’heure"]).is_some() { ouvrir("timedate.cpl", ""); },
            Some(Bloc::Centre) => match menu(h, &["Réglages…", "Réglages du son…", "Gestionnaire des tâches", "", "Revenir à l’interface Windows"]) { Some(0) => crate::centre::ouvrir_reglages("affichage"), Some(1) => crate::centre::ouvrir_reglages("son"), Some(2) => { ouvrir("taskmgr.exe", ""); } Some(4) => crate::session::revenir(h), _ => {} },
            _ => {}
        },
        WM_MOUSEWHEEL if d.bloc == Some(Bloc::Centre) => { crate::systeme::changer_volume(if (w.0 >> 16) as i16 > 0 { 2 } else { -2 }); d.etat.volume = crate::systeme::volume(); d.dessiner(h); }
        WM_LBUTTONUP => if let Some(n) = d.sous(l) { d.lancer(h, n); },
        WM_MBUTTONUP => if let Some(a) = d.sous(l).and_then(|n| d.apps.get(n)) { match a.genre { Genre::Fichiers => ouvrir_dossier("".as_ref()), Genre::Prog => { ouvrir(&a.prog, ""); } _ => {} } },
        WM_RBUTTONUP => if let Some(n) = d.sous(l) { d.clic_droit(h, n); },
        crate::session::NUMERO => { let n = w.0 + 1; if n + 1 < d.apps.len() { d.lancer(h, n); } }
        WM_DISPLAYCHANGE => { d.calque = None; d.dessiner(h); }
        WM_CLOSE => {}
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
pub fn recevoir_etat(h: HWND, e: Etat) {
    let Some(d) = etat::<Dock>(h) else { return };
    if d.etat != e { d.etat = e; d.dessiner(h); }
}
/// La barre tient la liste des fenetres et nous la passe quand elle change.
pub fn recevoir(h: HWND, taches: &[Tache], active: isize) {
    let Some(d) = etat::<Dock>(h) else { return };
    d.active = active;
    if d.taches == taches && !d.apps.is_empty() { return; }
    d.taches = taches.to_vec();
    d.composer(); d.dessiner(h);
}
pub fn creer_dock(menu: HWND) -> HWND {
    demarrer();
    let epingles = match reg_lire(HKEY_CURRENT_USER, CLE, "Dock") { Some(s) => s.split('|').filter(|p| !p.is_empty()).map(String::from).collect(), None => navigateur().into_iter().collect() };
    let d = Dock { etat: Etat::default(), bloc: None, menu, apps: vec![], taches: vec![], active: 0, epingles, images: HashMap::new(), calque: None, souris: None, derniere: 0.0, grossi: 0.0, sauts: HashMap::new(), anime: false, suivi: false };
    let h = creer(Forme { classe: "CoquilleDock", titre: "", ex: WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, style: WS_POPUP, cadre: RECT { right: 10, bottom: 10, ..Default::default() }, double_clic: false }, procedure, d);
    unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
    h
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grossissement() {
        let repos = disposer(7, 48.0, 8.0, 0.0, 0.0);
        assert!(repos.iter().all(|p| p.1 == 48.0) && repos[3].0.abs() < 0.01);
        for m in -210..=210 {
            let (m, p) = (m as f32, disposer(7, 48.0, 8.0, m as f32, 1.0));
            for k in p.windows(2) { assert!(((k[1].0 - k[1].1 / 2.0) - (k[0].0 + k[0].1 / 2.0) - 8.0).abs() < 0.01, "ecart constant"); }
            // L'icone sous la souris au repos reste sous la souris.
            if m.abs() < 195.0 { let i = ((m + 196.0) / 56.0) as usize; assert!((m - p[i].0).abs() <= p[i].1 / 2.0 + 4.01, "souris {m}"); }
        }
        assert!(disposer(0, 48.0, 8.0, 0.0, 1.0).is_empty());
    }
}
