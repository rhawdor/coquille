//! La barre du haut : menus, programme actif, zone systeme, reseau, son, batterie, horloge.
//! Elle suit aussi les fenetres ouvertes, pour le Dock.
use crate::{apercu, avis::Avis, commun::*, coque, dessin::*, dock, menu, plateau::Plateau, systeme, wifi};
use std::collections::HashMap;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Profile};
use windows::Win32::UI::WindowsAndMessaging::*;

const HAUTEUR: i32 = 28;
pub const BASCULER_MENU: u32 = WM_APP + 1;
const PREMIER_PLAN: u32 = WM_APP + 3;
static FENETRE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Le crochet du Shell oublie certains changements de fenetre active ; celui-ci, non.
unsafe extern "system" fn premier_plan(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let _ = PostMessageW(HWND(FENETRE.load(std::sync::atomic::Ordering::Relaxed) as *mut _), PREMIER_PLAN, WPARAM(0), LPARAM(h.0 as isize));
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zone { Coquille, Programme, Aller, Fenetres, Plateau(usize), Reseau, Volume, Batterie, Recherche, Horloge }

#[derive(Clone, PartialEq)]
pub struct Tache { pub h: isize, pub titre: String, pub prog: String, pub icone: isize, pub appelle: bool }
struct Barre {
    menu: HWND, dock: HWND, apercu: HWND, noms: HashMap<String, String>, avis: Avis, taches: Vec<Tache>, icones: HashMap<isize, isize>, plateau: Plateau,
    zones: Vec<(RECT, Zone)>, survol: Option<Zone>, active: isize, crochet: u32,
    volume: Option<(u32, bool)>, batterie: Option<(u8, bool)>, en_ligne: bool, heure: (u16, u16), tours: u32,
    reduites: Vec<isize>, suivi: bool, haut: i32,
}

pub fn ecran() -> RECT { unsafe { cadre(0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) } }

/// Vraie fenetre de programme, celle qui merite un bouton.
fn est_tache(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() { return false; }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        if ex.contains(WS_EX_APPWINDOW) { return !masquee(h); }
        if ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) { return false; }
        if GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) { return false; }
        GetWindowTextLengthW(h) > 0 && !masquee(h)
    }
}
/// Fenetres « voilees » : applis suspendues ou bureaux virtuels, visibles pour l'API seulement.
fn masquee(h: HWND) -> bool {
    let mut c = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as _, 4).is_ok() && c != 0 }
}
unsafe extern "system" fn collecter(h: HWND, l: LPARAM) -> BOOL {
    if est_tache(h) { (*(l.0 as *mut Vec<isize>)).push(h.0 as isize); }
    TRUE
}
fn icone_de(h: HWND) -> isize {
    unsafe {
        for genre in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
            // Un programme bloque ne doit pas bloquer la barre.
            let mut r = 0usize;
            SendMessageTimeoutW(h, WM_GETICON, WPARAM(genre as usize), LPARAM(0), SMTO_ABORTIFHUNG, 60, Some(&mut r));
            if r != 0 { return r as isize; }
        }
        for g in [GCLP_HICON, GCLP_HICONSM] { let r = GetClassLongPtrW(h, g); if r != 0 { return r as isize; } }
        let p = programme(h);
        if std::path::Path::new(&p).is_absolute() { coque::icone(std::path::Path::new(&p), false, true, false) } else { 0 }
    }
}
/// Chemin du programme d'une fenetre. Les applis du Store partagent un meme hote : chacune compte alors a part.
fn programme(h: HWND) -> String {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let seule = format!("fenetre:{}", h.0 as isize);
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return seule };
        let mut t = [0u16; 1024];
        let mut n = 1024;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_FORMAT(0), windows::core::PWSTR(t.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        let c = etroit(&t);
        if ok && !c.to_lowercase().ends_with("applicationframehost.exe") { c } else { seule }
    }
}
pub fn activer(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); }
        let _ = SetForegroundWindow(h);
    }
}

impl Barre {
    fn actualiser_taches(&mut self) {
        let mut l: Vec<isize> = vec![];
        unsafe { let _ = EnumWindows(Some(collecter), LPARAM(&mut l as *mut _ as isize)); }
        // Les boutons gardent leur place ; les nouveaux arrivent a droite.
        self.taches.retain(|t| l.contains(&t.h));
        self.icones.retain(|h, _| l.contains(h));
        for h in l.into_iter().rev() {
            if !self.taches.iter().any(|t| t.h == h) { self.taches.push(Tache { h, titre: String::new(), prog: programme(HWND(h as *mut _)), icone: 0, appelle: false }); }
        }
        for t in &mut self.taches {
            let h = HWND(t.h as *mut _);
            let mut b = [0u16; 256];
            unsafe { GetWindowTextW(h, &mut b); }
            t.titre = etroit(&b);
            t.icone = *self.icones.entry(t.h).or_insert_with(|| icone_de(h));
        }
        dock::recevoir(self.dock, &self.taches, self.active);
    }
    fn nom_actif(&mut self) -> String {
        let Some(t) = self.taches.iter().find(|t| t.h == self.active) else { return "Bureau".into() };
        if t.prog.eq_ignore_ascii_case(&moi().to_string_lossy()) { return "Fichiers".into(); }
        if !std::path::Path::new(&t.prog).is_absolute() { return t.titre.clone(); }
        self.noms.entry(t.prog.clone()).or_insert_with(|| dock::nom_programme(&t.prog)).clone()
    }
    fn dessiner(&mut self, t: &Toile, e: &dyn Fn(i32) -> i32) {
        let (h, nom) = (t.h, self.nom_actif());
        self.zones.clear();
        let mut x = e(6);
        for (z, l) in [(Zone::Coquille, e(34)), (Zone::Programme, t.mesure(&nom, e(13), true).min(e(260)) + e(20)), (Zone::Aller, t.mesure("Aller", e(13), false) + e(20)), (Zone::Fenetres, t.mesure("Fenêtre", e(13), false) + e(20))] { self.zones.push((cadre(x, 0, l, h), z)); x += l; }
        let s = unsafe { GetLocalTime() };
        const JOURS: [&str; 7] = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
        const MOIS: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
        let heure = format!("{} {} {}  {:02}:{:02}", JOURS[s.wDayOfWeek as usize % 7], s.wDay, MOIS[(s.wMonth as usize + 11) % 12], s.wHour, s.wMinute);
        let son = self.volume.map(|(v, m)| if m { "Muet".to_string() } else { format!("Son {v} %") });
        let bat = self.batterie.map(|(p, s)| format!("{p} %{}", if s { " +" } else { "" }));
        let reseau = if self.en_ligne { "En ligne" } else { "Hors ligne" };
        let mut x = t.l - e(6);
        let mut droite = |z, l| { x -= l; self.zones.push((cadre(x, 0, l, h), z)); };
        droite(Zone::Horloge, t.mesure(&heure, e(13), false) + e(20));
        droite(Zone::Recherche, e(30));
        if let Some(b) = &bat { droite(Zone::Batterie, t.mesure(b, e(12), false) + e(18)); }
        if let Some(b) = &son { droite(Zone::Volume, t.mesure(b, e(12), false) + e(18)); }
        droite(Zone::Reseau, t.mesure(reseau, e(12), false) + e(18));
        let ids: Vec<usize> = self.plateau.visibles().map(|(i, _)| i).collect();
        for i in ids.into_iter().rev() { droite(Zone::Plateau(i), e(26)); }
        t.plein(cadre(0, 0, t.l, t.h), FOND);
        for (r, z) in &self.zones {
            if self.survol == Some(*z) { t.arrondi(RECT { left: r.left, top: e(3), right: r.right, bottom: h - e(3) }, SURVOL, e(8)); }
            let ecrit = |s: &str, c, taille, gras| t.texte(s, *r, c, e(taille), gras, CENTRE);
            match z {
                Zone::Coquille => for (dx, dy, c) in [(0, 0, ACCENT), (1, 0, TEXTE), (0, 1, ACCENT), (1, 1, ACCENT)] { t.arrondi(cadre(r.left + e(10) + dx * e(8), h / 2 - e(7) + dy * e(8), e(6), e(6)), c, e(4)); },
                Zone::Programme => t.texte(&nom, RECT { left: r.left + e(10), right: r.right - e(6), ..*r }, TEXTE, e(13), true, GAUCHE),
                Zone::Aller => ecrit("Aller", TEXTE, 13, false),
                Zone::Fenetres => ecrit("Fenêtre", TEXTE, 13, false),
                Zone::Horloge => ecrit(&heure, TEXTE, 13, false),
                Zone::Recherche => t.loupe(r.left + e(9), (h - e(12)) / 2, e(12), TEXTE),
                Zone::Reseau => ecrit(reseau, if self.en_ligne { DISCRET } else { ALERTE }, 12, false),
                Zone::Volume => ecrit(son.as_deref().unwrap_or(""), if self.volume.is_some_and(|v| v.1) { ALERTE } else { DISCRET }, 12, false),
                Zone::Batterie => ecrit(bat.as_deref().unwrap_or(""), if self.batterie.is_some_and(|b| b.0 < 20 && !b.1) { ALERTE } else { DISCRET }, 12, false),
                Zone::Plateau(i) => if let Some(q) = self.plateau.icones.get(*i) { t.icone(q.image, r.left + e(5), (h - e(16)) / 2, e(16)); },
            }
        }
    }
    fn mesurer(&mut self) -> bool {
        let n = (systeme::volume(), systeme::batterie(), systeme::en_ligne());
        let change = n != (self.volume, self.batterie, self.en_ligne);
        (self.volume, self.batterie, self.en_ligne) = n;
        change
    }
    /// La barre s'efface devant un jeu ou une video en plein ecran.
    fn laisser_passer(&self, h: HWND) {
        unsafe {
            let f = GetForegroundWindow();
            let mut r = RECT::default();
            let mut c = [0u16; 32];
            GetClassNameW(f, &mut c);
            let e = ecran();
            let plein = !f.is_invalid() && !["Progman", "CoquilleApercu"].contains(&etroit(&c).as_str()) && GetWindowRect(f, &mut r).is_ok() && r.left <= 0 && r.top <= 0 && r.right >= e.right && r.bottom >= e.bottom;
            let dessus = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32).contains(WS_EX_TOPMOST);
            if plein == dessus { let _ = ShowWindow(self.dock, if plein { SW_HIDE } else { SW_SHOWNOACTIVATE }); let _ = SetWindowPos(h, if plein { HWND_BOTTOM } else { HWND_TOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
        }
    }
    fn bureau(&mut self) {
        unsafe {
            let ouvertes: Vec<isize> = self.taches.iter().map(|t| t.h).filter(|h| !IsIconic(HWND(*h as *mut _)).as_bool()).collect();
            if ouvertes.is_empty() {
                for h in self.reduites.drain(..) { let _ = ShowWindowAsync(HWND(h as *mut _), SW_SHOWNOACTIVATE); }
            } else {
                for h in &ouvertes { let _ = ShowWindowAsync(HWND(*h as *mut _), SW_MINIMIZE); }
                self.reduites = ouvertes;
            }
        }
    }
    fn info(&self, z: Zone) -> Option<String> {
        Some(match z {
            Zone::Plateau(i) => self.plateau.icones.get(i)?.bulle.clone(),
            Zone::Volume => "Clic : muet. Molette : volume".into(),
            Zone::Recherche => "Rechercher (touche Windows)".into(),
            _ => return None,
        }).filter(|s| !s.is_empty())
    }
}

fn menu_wifi(h: HWND) {
    let r = wifi::reseaux();
    let mut l: Vec<String> = r.iter().take(20).map(|x| format!("{}{}   {} %{}", if x.connecte { "✓ " } else { "" }, x.nom.replace('&', "&&"), x.force, if x.protege { "" } else { "   (ouvert)" })).collect();
    let n = l.len();
    if n > 0 { l.push(String::new()); }
    l.push("Cartes réseau…".into());
    let v: Vec<&str> = l.iter().map(|s| s.as_str()).collect();
    match commun_menu(h, &v) { Some(i) if i < n => wifi::connecter(&r[i], h), Some(_) => { ouvrir("ncpa.cpl", ""); } None => {} }
}
/// Les menus de gauche, deroules sous leur titre.
fn ouvrir_menu(h: HWND, b: &mut Barre, z: Zone) {
    let x = b.zones.iter().find(|(_, q)| *q == z).map_or(0, |(r, _)| r.left);
    let (p, f) = (Some((x, b.haut)), HWND(b.active as *mut _));
    match z {
        Zone::Coquille => match menu_a(h, &["À propos de Coquille", "", "Réglages…", "Gestionnaire des tâches", "Exécuter…", "", "Veille", "Redémarrer", "Éteindre", "", "Verrouiller", "Fermer la session", "", "Revenir à l’interface Windows"], p) {
            Some(0) => { message(h, concat!("Coquille ", env!("CARGO_PKG_VERSION"), "\n\nUne interface légère à la place de celle de Windows.\nSecours : Ctrl + Alt + Maj + E"), MB_ICONINFORMATION); }
            Some(2) => menu::reglages(h), Some(3) => { ouvrir("taskmgr.exe", ""); } Some(4) => systeme::executer_dialogue(),
            Some(6) => systeme::veille(), Some(7) => systeme::redemarrer(), Some(8) => systeme::eteindre(),
            Some(10) => systeme::verrouiller(), Some(11) => systeme::deconnecter(), Some(13) => crate::session::revenir(h), _ => {}
        },
        Zone::Programme if b.taches.iter().any(|t| t.h == b.active) => match menu_a(h, &["Réduire", "Agrandir", "Moitié gauche", "Moitié droite", "", "Fermer la fenêtre"], p) {
            Some(0) => unsafe { let _ = ShowWindowAsync(f, SW_MINIMIZE); },
            Some(1) => crate::session::ranger(f, 9), Some(2) => crate::session::ranger(f, 7), Some(3) => crate::session::ranger(f, 8),
            Some(5) => unsafe { let _ = PostMessageW(f, WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)); },
            _ => {}
        },
        Zone::Programme | Zone::Aller => {
            let l = [("Dossier personnel", &FOLDERID_Profile), ("Bureau", &FOLDERID_Desktop), ("Documents", &FOLDERID_Documents), ("Téléchargements", &FOLDERID_Downloads), ("Images", &FOLDERID_Pictures)];
            let mut n: Vec<&str> = l.iter().map(|x| x.0).collect();
            n.extend(["", "Ce PC"]);
            match menu_a(h, &n, p) { Some(i) if i < l.len() => if let Some(d) = coque::dossier_connu(l[i].1) { ouvrir_dossier(d.as_os_str()) }, Some(_) => ouvrir_dossier("".as_ref()), None => {} }
        }
        Zone::Fenetres => {
            let mut n = vec!["Afficher le bureau".to_string(), "Toutes les fenêtres (Win + Tab)".into()];
            if !b.taches.is_empty() { n.push(String::new()); }
            n.extend(b.taches.iter().map(|t| format!("{}{}", if t.h == b.active { "✓ " } else { "" }, t.titre.replace('&', "&&"))));
            let ids: Vec<isize> = b.taches.iter().map(|t| t.h).collect();
            let v: Vec<&str> = n.iter().map(|s| s.as_str()).collect();
            match menu_a(h, &v, p) { Some(0) => b.bureau(), Some(1) => apercu::basculer(b.apercu, &b.taches, b.active), Some(i) if i >= 3 => activer(HWND(ids[i - 3] as *mut _)), _ => {} }
        }
        _ => {}
    }
}
fn commun_menu(h: HWND, l: &[&str]) -> Option<usize> { crate::commun::menu(h, l) }

fn clic_droit(h: HWND, b: &mut Barre, z: Option<Zone>) {
    match z {
        Some(Zone::Plateau(i)) => b.plateau.cliquer(i, WM_RBUTTONUP, souris()),
        Some(Zone::Volume) => match commun_menu(h, &["Mélangeur de volume", "Périphériques audio"]) { Some(0) => { ouvrir("sndvol.exe", ""); } Some(1) => { ouvrir("mmsys.cpl", ""); } _ => {} },
        Some(Zone::Horloge) => if commun_menu(h, &["Régler la date et l’heure"]).is_some() { ouvrir("timedate.cpl", ""); },
        Some(Zone::Batterie) => if commun_menu(h, &["Options d’alimentation"]).is_some() { ouvrir("powercfg.cpl", ""); },
        _ => ouvrir_menu(h, b, Zone::Coquille),
    }
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(b) = etat::<Barre>(h) else { return DefWindowProcW(h, m, w, l) };
    let zone = |b: &Barre| { let (x, y) = point(l); b.zones.iter().find(|(r, _)| dans(r, x, y)).map(|z| z.1) };
    let ecr = ecran();
    match m {
        WM_PAINT => { peindre(h, |t| b.dessiner(t, &|v| ech(h, v))); return LRESULT(0); }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_COPYDATA => {
            let c = &*(l.0 as *const COPYDATASTRUCT);
            if c.dwData != 1 || c.lpData.is_null() { return LRESULT(0); }
            let (ok, avis) = b.plateau.recevoir(std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize));
            if let Some(a) = avis { b.avis.notifier(&a.titre, &a.texte, ecr.right, b.haut); }
            redessiner(h);
            return LRESULT(ok as isize);
        }
        WM_TIMER => {
            b.tours += 1;
            let s = GetLocalTime();
            let mut sale = b.plateau.nettoyer() | ((s.wHour, s.wMinute) != b.heure);
            b.heure = (s.wHour, s.wMinute);
            if b.tours % 2 == 0 { sale |= b.mesurer(); }
            if b.tours % 5 == 0 { b.actualiser_taches(); sale = true; }
            b.laisser_passer(h);
            if sale { redessiner(h); }
        }
        WM_MOUSEMOVE => {
            let z = zone(b);
            if !b.suivi {
                let mut s = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                b.suivi = TrackMouseEvent(&mut s).is_ok();
            }
            if z != b.survol {
                b.survol = z;
                match z.and_then(|z| b.info(z)) { Some(t) => b.avis.bulle(&t, point(l).0, ecr.right, b.haut), None => b.avis.cacher_bulle() }
                redessiner(h);
            }
        }
        WM_MOUSELEAVE => { b.suivi = false; b.survol = None; b.avis.cacher_bulle(); redessiner(h); }
        WM_MOUSEWHEEL => {
            let mut p = POINT { x: point(l).0, y: point(l).1 };
            let _ = ScreenToClient(h, &mut p);
            if b.zones.iter().any(|(r, z)| *z == Zone::Volume && dans(r, p.x, p.y)) { systeme::changer_volume(if (w.0 >> 16) as i16 > 0 { 2 } else { -2 }); b.mesurer(); redessiner(h); }
        }
        WM_LBUTTONUP => match zone(b) {
            Some(z @ (Zone::Coquille | Zone::Programme | Zone::Aller | Zone::Fenetres)) => ouvrir_menu(h, b, z),
            Some(Zone::Recherche) => menu::basculer(b.menu),
            Some(Zone::Plateau(i)) => b.plateau.cliquer(i, WM_LBUTTONUP, souris()),
            Some(Zone::Volume) => { systeme::basculer_silence(); b.mesurer(); redessiner(h); }
            Some(Zone::Reseau) => menu_wifi(h),
            Some(Zone::Horloge) => { ouvrir("timedate.cpl", ""); }
            Some(Zone::Batterie) => { ouvrir("powercfg.cpl", ""); }
            None => {}
        },
        WM_RBUTTONUP => { let z = zone(b); clic_droit(h, b, z); }
        WM_HOTKEY => crate::session::raccourci(w.0 as i32, h, b.menu),
        BASCULER_MENU => menu::basculer(b.menu),
        PREMIER_PLAN => {
            // Nos propres menus prennent le premier plan un instant : le programme actif reste celui d'avant.
            let mut pid = 0;
            GetWindowThreadProcessId(HWND(l.0 as *mut _), Some(&mut pid));
            let mut c = [0u16; 32];
            GetClassNameW(HWND(l.0 as *mut _), &mut c);
            if pid == std::process::id() && etroit(&c) != "Progman" { return LRESULT(0); }
            b.active = l.0; b.laisser_passer(h); b.actualiser_taches(); if let Some(t) = b.taches.iter_mut().find(|t| t.h == l.0) { t.appelle = false; } redessiner(h); }
        crate::session::BUREAU => b.bureau(),
        crate::session::APERCU => { b.actualiser_taches(); apercu::basculer(b.apercu, &b.taches, b.active); }
        crate::session::NUMERO => { let _ = PostMessageW(b.dock, m, w, l); }
        WM_DISPLAYCHANGE => placer(h, b),
        WM_ENDSESSION => if w.0 != 0 { std::process::exit(0) },
        WM_CLOSE => return LRESULT(0),
        _ if m == b.crochet => {
            // Les codes du crochet : 1 creee, 2 detruite, 4 activee, 6 redessinee, 12 touche multimedia ; 0x8000 : attire l'attention.
            let f = l.0;
            match w.0 as u32 & 0x7fff {
                12 => { match (l.0 >> 16) & 0xfff { 8 => systeme::basculer_silence(), 9 => systeme::changer_volume(-2), 10 => systeme::changer_volume(2), _ => return LRESULT(0) } b.mesurer(); redessiner(h); return LRESULT(1); }
                4 => { b.laisser_passer(h); if let Some(t) = b.taches.iter_mut().find(|t| t.h == f) { t.appelle = false; } }
                6 => { b.icones.remove(&f); if w.0 & 0x8000 != 0 && b.active != f { if let Some(t) = b.taches.iter_mut().find(|t| t.h == f) { t.appelle = true; } } }
                _ => {}
            }
            b.actualiser_taches();
            redessiner(h);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
fn placer(h: HWND, b: &mut Barre) {
    let e = ecran();
    let k = |v: i32| v * unsafe { GetDpiForSystem() } as i32 / 96;
    b.haut = k(HAUTEUR);
    unsafe {
        let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, e.right, b.haut, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        // Les fenetres agrandies s'arretent entre la barre et le Dock.
        let mut t = RECT { top: b.haut, bottom: e.bottom - k(dock::RESERVE), ..e };
        let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut t as *mut _ as _), SPIF_SENDCHANGE);
    }
    redessiner(h);
}
pub fn creer_barre(menu: HWND) -> HWND {
    unsafe {
        let b = Barre { menu, dock: dock::creer_dock(menu), apercu: apercu::creer_apercu(), noms: HashMap::new(), avis: Avis::creer(), taches: vec![], icones: HashMap::new(), plateau: Plateau::default(), zones: vec![], survol: None, active: GetForegroundWindow().0 as isize,
            crochet: RegisterWindowMessageW(w!("SHELLHOOK")), volume: None, batterie: None, en_ligne: false, heure: (99, 99), tours: 0, reduites: vec![], suivi: false, haut: 0 };
        // Ce nom de classe est celui que les programmes cherchent pour poser leur icone.
        let h = creer(Forme { classe: "Shell_TrayWnd", titre: "", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, style: WS_POPUP | WS_CLIPCHILDREN, cadre: cadre(0, 0, 10, 10), double_clic: false }, procedure, b);
        // Un programme lance en administrateur doit pouvoir nous parler, et l'inverse.
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        let b = etat::<Barre>(h).unwrap();
        b.mesurer(); b.actualiser_taches(); placer(h, b);
        FENETRE.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
        // 3 : changement de premier plan. Sans injection dans les autres programmes.
        SetWinEventHook(3, 3, None, Some(premier_plan), 0, 0, 0);
        let _ = RegisterShellHookWindow(h);
        SetTimer(h, 1, 1000, None);
        // Les programmes deja ouverts renvoient alors leur icone.
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        h
    }
}
