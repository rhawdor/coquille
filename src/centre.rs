//! Le centre de controle : reseau, son, luminosite, apparence. S'ouvre depuis le Dock ou par Win+A.
use crate::{avis, barre, commun::*, dock, lisse::*, systeme, wifi};
use windows::Win32::Foundation::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const LARGEUR: f32 = 336.0;
const MARGE: f32 = 12.0;
const MARCHES: [&str; 6] = ["Verrouiller", "Mettre en veille", "Redémarrer", "Éteindre", "Fermer la session", "Revenir à l’interface Windows"];
type Rect = (f32, f32, f32, f32);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page { Accueil, Reseaux, Sorties, Marche }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cible { Reseau, Sombre, Silence, Reglages, Son, Muet, Sorties, Lumiere, Marche, Retour, Ligne(usize), Pied }

struct Centre {
    page: Page, calque: Option<Calque>, zones: Vec<(Rect, Cible)>, survol: Option<Cible>, prise: Option<Cible>,
    son: Option<(u32, bool)>, lumiere: Option<u32>, sorties: Vec<systeme::Sortie>, reseaux: Vec<wifi::Reseau>, en_ligne: bool, sombre: bool, batterie: Option<(u8, bool)>,
}
fn echelle() -> f32 { unsafe { GetDpiForSystem() as f32 / 96.0 } }
fn dedans(r: &Rect, x: f32, y: f32) -> bool { x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3 }
/// Position de la souris sur une glissiere, en pourcentage.
fn part(r: &Rect, x: f32) -> u32 { let d = r.3 / 2.0; (((x - r.0 - d) / (r.2 - 2.0 * d)).clamp(0.0, 1.0) * 100.0).round() as u32 }

impl Centre {
    fn lire(&mut self) {
        self.son = systeme::volume(); self.lumiere = systeme::luminosite(); self.en_ligne = systeme::en_ligne();
        self.sombre = systeme::sombre(); self.batterie = systeme::batterie();
    }
    fn hauteur(&self) -> f32 {
        match self.page {
            Page::Accueil => 12.0 + 2.0 * 72.0 + 92.0 + if self.lumiere.is_some() { 92.0 } else { 0.0 } + 44.0,
            Page::Reseaux => 56.0 + self.reseaux.len().clamp(1, 9) as f32 * 40.0 + 48.0,
            Page::Marche => 56.0 + MARCHES.len() as f32 * 40.0 + 6.0,
            Page::Sorties => 56.0 + self.sorties.len().max(1) as f32 * 40.0 + 48.0,
        }
    }
    fn dessiner(&mut self, h: HWND) {
        let e = echelle();
        let (l, ht) = ((LARGEUR * e) as i32, (self.hauteur() * e) as i32);
        if self.calque.as_ref().map(|c| (c.l, c.h)) != Some((l, ht)) { self.calque = Calque::neuf(l, ht); }
        let Some(c) = self.calque.take() else { return };
        c.vider();
        let fond = (0.5, 0.5, l as f32 - 1.0, ht as f32 - 1.0);
        c.carre(fond, 18.0 * e, 0xF5323236, 0xF528282C);
        c.bord(fond, 18.0 * e, 0x30FFFFFF, 1.0);
        self.zones.clear();
        match self.page { Page::Accueil => self.accueil(&c, e), _ => self.liste(&c, e) }
        c.montrer(h, (dock::ancre() - l).clamp(8, (barre::ecran().right - l - 8).max(8)), barre::ecran().bottom - (dock::RESERVE as f32 * e) as i32 - ht - 4);
        self.calque = Some(c);
    }
    fn carte(&self, c: &Calque, r: Rect, q: Option<Cible>, e: f32) {
        let f = if q.is_some() && self.survol == q { 0x30FFFFFF } else { 0x1CFFFFFF };
        c.carre(r, 14.0 * e, f, f);
    }
    fn tuile(&mut self, c: &Calque, r: Rect, q: Cible, e: f32, (symbole, titre, detail): (&str, &str, &str), active: bool) {
        self.carte(c, r, Some(q), e);
        let (d, y) = (34.0 * e, r.1 + r.3 / 2.0);
        let f = if active { 0xFF2F7DF6 } else { 0x38FFFFFF };
        c.rond(r.0 + 10.0 * e + d / 2.0, y, d, f);
        c.symbole(symbole, (r.0 + 10.0 * e, y - d / 2.0, d, d), 16.0 * e, BLANC);
        let (x, w) = (r.0 + 52.0 * e, r.2 - 58.0 * e);
        c.ecrire(titre, (x, y - 18.0 * e, w, 18.0 * e), 13.0 * e, true, BLANC, Sens::Gauche);
        c.ecrire(detail, (x, y, w, 17.0 * e), 11.5 * e, false, GRIS, Sens::Gauche);
        self.zones.push((r, q));
    }
    fn accueil(&mut self, c: &Calque, e: f32) {
        let (m, l) = (MARGE * e, (LARGEUR - 3.0 * MARGE) / 2.0 * e);
        let x2 = m * 2.0 + l;
        let h = 60.0 * e;
        let reseau = self.reseaux.iter().find(|r| r.connecte).map(|r| r.nom.clone());
        let detail = reseau.clone().unwrap_or_else(|| if self.en_ligne { "Connecté" } else { "Hors ligne" }.into());
        let sans_fil = !self.reseaux.is_empty();
        self.tuile(c, (m, m, l, h), Cible::Reseau, e, (if sans_fil { WIFI } else { CABLE }, if sans_fil { "Wi-Fi" } else { "Réseau" }, &detail), self.en_ligne);
        self.tuile(c, (x2, m, l, h), Cible::Sombre, e, (LUNE, "Mode sombre", if self.sombre { "Activé" } else { "Désactivé" }), self.sombre);
        let s = avis::silence();
        self.tuile(c, (m, m + 72.0 * e, l, h), Cible::Silence, e, (CLOCHE, "Silence", if s { "Avis masqués" } else { "Avis affichés" }), s);
        self.tuile(c, (x2, m + 72.0 * e, l, h), Cible::Reglages, e, (ENGRENAGE, "Réglages", "Tout régler"), false);
        let mut y = m + 144.0 * e;
        let w = LARGEUR * e - 2.0 * m;
        self.carte(c, (m, y, w, 80.0 * e), None, e);
        c.ecrire("Son", (m + 14.0 * e, y + 8.0 * e, 60.0 * e, 20.0 * e), 13.0 * e, true, BLANC, Sens::Gauche);
        let sortie = self.sorties.iter().find(|s| s.active).map(|s| s.nom.clone());
        match self.son {
            Some((v, muet)) => {
                let r = (m + 74.0 * e, y + 8.0 * e, w - 88.0 * e, 20.0 * e);
                c.ecrire(&format!("{}  ›", sortie.as_deref().unwrap_or("Sortie")), r, 11.5 * e, false, if self.survol == Some(Cible::Sorties) { BLANC } else { GRIS }, Sens::Droite);
                self.zones.push((r, Cible::Sorties));
                let g = (m + 14.0 * e, y + 38.0 * e, w - 28.0 * e, 28.0 * e);
                self.zones.push(((g.0, g.1, 28.0 * e, g.3), Cible::Muet));
                self.zones.push((g, Cible::Son));
                c.glissiere(g, if muet { 0 } else { v }, if muet || v == 0 { MUET } else { SON }, e);
            }
            None => c.ecrire("Aucune sortie audio sur ce PC", (m + 14.0 * e, y + 38.0 * e, w - 28.0 * e, 28.0 * e), 12.5 * e, false, GRIS, Sens::Gauche),
        }
        y += 92.0 * e;
        if let Some(v) = self.lumiere {
            self.carte(c, (m, y, w, 80.0 * e), None, e);
            c.ecrire("Luminosité", (m + 14.0 * e, y + 8.0 * e, w - 28.0 * e, 20.0 * e), 13.0 * e, true, BLANC, Sens::Gauche);
            let g = (m + 14.0 * e, y + 38.0 * e, w - 28.0 * e, 28.0 * e);
            self.zones.push((g, Cible::Lumiere));
            c.glissiere(g, v, SOLEIL, e);
            y += 92.0 * e;
        }
        let bat = self.batterie.map_or(String::new(), |(p, s)| format!("Batterie {p} %{}", if s { ", sur secteur" } else { "" }));
        c.ecrire(&bat, (m + 4.0 * e, y, w / 2.0, 32.0 * e), 12.0 * e, false, GRIS, Sens::Gauche);
        let r = (m + w - 100.0 * e, y, 100.0 * e, 28.0 * e);
        self.carte(c, r, Some(Cible::Marche), e);
        c.symbole(MARCHE, (r.0 + 4.0 * e, r.1, 26.0 * e, r.3), 12.0 * e, BLANC);
        c.ecrire("Éteindre…", (r.0 + 28.0 * e, r.1, r.2 - 30.0 * e, r.3), 12.0 * e, false, BLANC, Sens::Gauche);
        self.zones.push((r, Cible::Marche));
    }
    fn liste(&mut self, c: &Calque, e: f32) {
        let (m, w) = (MARGE * e, (LARGEUR - 2.0 * MARGE) * e);
        let (titre, pied, vide) = if self.page == Page::Marche { ("Session", "", "") } else if self.page == Page::Reseaux { ("Wi-Fi", "Réglages réseau…", "Aucun réseau Wi-Fi à portée") } else { ("Sortie audio", "Réglages du son…", "Aucune sortie audio") };
        let r = (m, 10.0 * e, 34.0 * e, 34.0 * e);
        if self.survol == Some(Cible::Retour) { c.carre(r, 17.0 * e, 0x30FFFFFF, 0x30FFFFFF); }
        c.ecrire("‹", r, 20.0 * e, false, BLANC, Sens::Centre);
        self.zones.push((r, Cible::Retour));
        c.ecrire(titre, (m + 42.0 * e, 10.0 * e, w - 50.0 * e, 34.0 * e), 14.0 * e, true, BLANC, Sens::Gauche);
        let lignes: Vec<(String, String, bool)> = if self.page == Page::Reseaux {
            self.reseaux.iter().take(9).map(|r| (r.nom.clone(), format!("{} %{}", r.force, if r.protege { "" } else { ", ouvert" }), r.connecte)).collect()
        } else if self.page == Page::Marche { MARCHES.iter().map(|m| (m.to_string(), String::new(), false)).collect() } else { self.sorties.iter().map(|s| (s.nom.clone(), String::new(), s.active)).collect() };
        let mut y = 52.0 * e;
        if lignes.is_empty() { c.ecrire(vide, (m, y, w, 40.0 * e), 12.5 * e, false, GRIS, Sens::Centre); y += 40.0 * e; }
        for (i, (nom, detail, choisi)) in lignes.iter().enumerate() {
            let r = (m, y, w, 36.0 * e);
            if self.survol == Some(Cible::Ligne(i)) { c.carre(r, 10.0 * e, 0x26FFFFFF, 0x26FFFFFF); }
            if *choisi { c.symbole(COCHE, (r.0 + 6.0 * e, r.1, 24.0 * e, r.3), 13.0 * e, 0xFF5CA8FF); }
            c.ecrire(nom, (r.0 + 34.0 * e, r.1, w - 120.0 * e, r.3), 13.0 * e, *choisi, BLANC, Sens::Gauche);
            c.ecrire(detail, (r.0 + w - 90.0 * e, r.1, 80.0 * e, r.3), 11.5 * e, false, GRIS, Sens::Droite);
            self.zones.push((r, Cible::Ligne(i)));
            y += 40.0 * e;
        }
        if pied.is_empty() { return; }
        let r = (m, y + 4.0 * e, w, 32.0 * e);
        self.carte(c, r, Some(Cible::Pied), e);
        c.ecrire(pied, r, 12.5 * e, false, BLANC, Sens::Centre);
        self.zones.push((r, Cible::Pied));
    }
    fn regler(&mut self, x: f32) {
        let Some(q) = self.prise else { return };
        let Some((r, _)) = self.zones.iter().find(|z| z.1 == q) else { return };
        let v = part(r, x);
        match q { Cible::Son => { systeme::regler_volume(v); self.son = Some((v, false)); } Cible::Lumiere => { systeme::regler_luminosite(v); self.lumiere = Some(v); } _ => {} }
    }
    fn cliquer(&mut self, h: HWND, q: Cible) {
        match q {
            // Sans carte Wi-Fi, il n'y a rien a choisir : on va droit aux reglages.
            Cible::Reseau => if self.reseaux.is_empty() { cacher(h); ouvrir_reglages("reseau"); } else { self.page = Page::Reseaux; },
            Cible::Sombre => { systeme::regler_sombre(!self.sombre); self.sombre = !self.sombre; }
            Cible::Silence => avis::regler_silence(!avis::silence()),
            Cible::Reglages => { cacher(h); ouvrir_reglages("affichage"); }
            Cible::Muet => { systeme::basculer_silence(); self.son = systeme::volume(); }
            Cible::Sorties => self.page = Page::Sorties,
            Cible::Marche => self.page = Page::Marche,
            Cible::Ligne(i) if self.page == Page::Marche => { cacher(h); match i { 0 => systeme::verrouiller(), 1 => systeme::veille(), 2 => systeme::redemarrer(), 3 => systeme::eteindre(), 4 => systeme::deconnecter(), _ => crate::session::revenir(h) } }
            Cible::Retour => self.page = Page::Accueil,
            Cible::Pied => { let p = if self.page == Page::Reseaux { "reseau" } else { "son" }; cacher(h); ouvrir_reglages(p); }
            Cible::Ligne(i) if self.page == Page::Sorties => { if let Some(s) = self.sorties.get(i) { systeme::choisir_sortie(&s.id); } self.sorties = systeme::sorties(); self.son = systeme::volume(); }
            Cible::Ligne(i) => if i < self.reseaux.len() { let r = self.reseaux.remove(i); cacher(h); wifi::connecter(&r, h); },
            Cible::Son | Cible::Lumiere => {}
        }
    }
}
pub fn ouvrir_reglages(page: &str) { ouvrir_moi(&["--reglages".as_ref(), page.as_ref()]); }
fn cacher(h: HWND) { unsafe { let _ = KillTimer(h, 1); let _ = ShowWindow(h, SW_HIDE); } }
pub fn basculer(h: HWND) {
    let Some(c) = etat::<Centre>(h) else { return };
    unsafe {
        if IsWindowVisible(h).as_bool() { return cacher(h); }
        c.page = Page::Accueil; c.survol = None; c.prise = None;
        c.lire(); c.sorties = systeme::sorties(); c.reseaux = wifi::reseaux();
        c.dessiner(h);
        let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(h);
        // Le volume peut changer ailleurs (clavier, casque) pendant que le panneau est ouvert.
        SetTimer(h, 1, 700, None);
    }
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(c) = etat::<Centre>(h) else { return DefWindowProcW(h, m, w, l) };
    let (x, y) = (point(l).0 as f32, point(l).1 as f32);
    let sous = |c: &Centre| c.zones.iter().find(|(r, _)| dedans(r, x, y)).map(|z| z.1);
    match m {
        WM_MOUSEMOVE => {
            if c.prise.is_some() { c.regler(x); } else { let s = sous(c); if s == c.survol { return LRESULT(0); } c.survol = s; }
        }
        WM_LBUTTONDOWN => {
            match sous(c) { Some(q @ (Cible::Son | Cible::Lumiere)) => { c.prise = Some(q); SetCapture(h); c.regler(x); } q => c.survol = q }
        }
        WM_LBUTTONUP => {
            if c.prise.take().is_some() { let _ = ReleaseCapture(); } else if let Some(q) = sous(c) { c.cliquer(h, q); }
            if !IsWindowVisible(h).as_bool() { return LRESULT(0); }
        }
        WM_CAPTURECHANGED => c.prise = None,
        WM_MOUSEWHEEL => { systeme::changer_volume(if (w.0 >> 16) as i16 > 0 { 2 } else { -2 }); c.son = systeme::volume(); }
        WM_KEYDOWN => match VIRTUAL_KEY(w.0 as u16) { VK_ESCAPE if c.page != Page::Accueil => c.page = Page::Accueil, VK_ESCAPE => { cacher(h); return LRESULT(0); } _ => return LRESULT(0) },
        WM_TIMER => { if c.prise.is_some() { return LRESULT(0); } let avant = (c.son, c.lumiere, c.en_ligne, c.sombre, c.batterie); c.lire(); if avant == (c.son, c.lumiere, c.en_ligne, c.sombre, c.batterie) { return LRESULT(0); } }
        WM_ACTIVATE if w.0 & 0xffff == 0 => { cacher(h); return LRESULT(0); }
        WM_CLOSE => { cacher(h); return LRESULT(0); }
        _ => return DefWindowProcW(h, m, w, l),
    }
    c.dessiner(h);
    LRESULT(0)
}
pub fn creer_centre() -> HWND {
    creer(Forme { classe: "CoquilleCentre", titre: "Centre de contrôle", ex: WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, style: WS_POPUP, cadre: RECT { right: 10, bottom: 10, ..Default::default() }, double_clic: false }, procedure,
        Centre { page: Page::Accueil, calque: None, zones: vec![], survol: None, prise: None, son: None, lumiere: None, sorties: vec![], reseaux: vec![], en_ligne: false, sombre: false, batterie: None })
}
#[cfg(test)]
mod tests {
    #[test]
    fn glissiere() {
        let r = (10.0, 0.0, 228.0, 28.0);
        assert_eq!([0.0, 24.0, 124.0, 224.0, 900.0].map(|x| super::part(&r, x)), [0, 0, 50, 100, 100]);
    }
}
