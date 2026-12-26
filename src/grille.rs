//! Toutes les applis en grandes icones, plein ecran, sur un fond flou. S'ouvre depuis le Dock.
use crate::{commun::*, coque, lisse::*, menu};
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const IMAGE: u32 = WM_APP + 3;
const CASE: (f32, f32) = (158.0, 142.0);
const ICONE: f32 = 72.0;

#[derive(Clone, Copy, PartialEq)]
enum Cible { Appli(usize), Page(usize), Champ }
struct Grille { menu: HWND, saisie: String, vues: Vec<usize>, choix: usize, survol: Option<Cible>, clavier: bool, calque: Option<Calque>, fond: Option<Calque>, images: HashMap<usize, Image>, demandees: bool, souris: (i32, i32), ferme_a: std::time::Instant }
struct Plan { cols: usize, rangs: usize, x: f32, y: f32 }
impl Plan {
    fn neuf(l: f32, h: f32, e: f32) -> Plan {
        let cols = ((l * 0.88 / (CASE.0 * e)) as usize).clamp(1, 7);
        let rangs = (((h - 190.0 * e) / (CASE.1 * e)) as usize).clamp(1, 5);
        Plan { cols, rangs, x: (l - cols as f32 * CASE.0 * e) / 2.0, y: 112.0 * e + ((h - 190.0 * e - rangs as f32 * CASE.1 * e) / 2.0).max(0.0) }
    }
    fn page(&self) -> usize { self.cols * self.rangs }
}
/// Deplacement au clavier : reste dans la liste, et change de page tout seul.
fn bouger(choix: usize, n: usize, d: isize) -> usize { (choix as isize + d).clamp(0, n.saturating_sub(1) as isize) as usize }

impl Grille {
    fn index(&self) -> &'static [menu::Entree] { menu::index(self.menu) }
    fn chercher(&mut self) {
        let q = menu::simplifier(self.saisie.trim());
        let mut v: Vec<(u32, usize)> = self.index().iter().enumerate().filter_map(|(i, a)| Some((if q.is_empty() { 0 } else { menu::note(&a.cle, &q)? }, i))).collect();
        v.sort();
        self.vues = v.into_iter().map(|x| x.1).collect();
        self.choix = 0;
        self.clavier = !q.is_empty();
    }
    fn plan(&self, h: HWND) -> Plan { let (l, ht) = self.calque.as_ref().map_or((1.0, 1.0), |c| (c.l as f32, c.h as f32)); Plan::neuf(l, ht, ech(h, 100) as f32 / 100.0) }
    fn zones(&self, h: HWND) -> Vec<(Rect, Cible)> {
        let e = ech(h, 100) as f32 / 100.0;
        let (p, l, ht) = (self.plan(h), self.calque.as_ref().map_or(1.0, |c| c.l as f32), self.calque.as_ref().map_or(1.0, |c| c.h as f32));
        let page = self.choix / p.page();
        let mut z = vec![((l / 2.0 - 150.0 * e, 46.0 * e, 300.0 * e, 36.0 * e), Cible::Champ)];
        for (k, n) in (page * p.page()..self.vues.len().min((page + 1) * p.page())).enumerate() {
            z.push(((p.x + (k % p.cols) as f32 * CASE.0 * e, p.y + (k / p.cols) as f32 * CASE.1 * e, CASE.0 * e, CASE.1 * e), Cible::Appli(n)));
        }
        let pages = self.vues.len().div_ceil(p.page());
        if pages > 1 { for i in 0..pages { z.push(((l / 2.0 + (i as f32 - pages as f32 / 2.0) * 22.0 * e, ht - 56.0 * e, 22.0 * e, 22.0 * e), Cible::Page(i))); } }
        z
    }
    fn dessiner(&mut self, h: HWND) {
        let e = ech(h, 100) as f32 / 100.0;
        let zones = self.zones(h);
        let page = self.choix / self.plan(h).page();
        let index = self.index();
        let (Some(c), Some(f)) = (&self.calque, &self.fond) else { return };
        c.recopier(f);
        for (r, q) in zones {
            match q {
                Cible::Champ => {
                    c.carre(r, 10.0 * e, 0x2EFFFFFF, 0x2EFFFFFF); c.bord(r, 10.0 * e, 0x30FFFFFF, 1.0);
                    c.symbole(LOUPE, (r.0 + 6.0 * e, r.1, 30.0 * e, r.3), 13.0 * e, 0xFFD8D8E0);
                    let (s, t) = if self.saisie.is_empty() { ("Rechercher".to_string(), 0xFFC8C8D2) } else { (format!("{}|", self.saisie), BLANC) };
                    c.ecrire(&s, (r.0 + 38.0 * e, r.1, r.2 - 46.0 * e, r.3), 14.0 * e, false, t, Sens::Gauche);
                }
                Cible::Appli(n) => {
                    let i = self.vues[n];
                    if self.survol == Some(q) || (self.clavier && self.choix == n) { c.carre((r.0 + 8.0 * e, r.1 + 4.0 * e, r.2 - 16.0 * e, r.3 - 8.0 * e), 16.0 * e, 0x2AFFFFFF, 0x2AFFFFFF); }
                    let b = (r.0 + (r.2 - ICONE * e) / 2.0, r.1 + 16.0 * e, ICONE * e, ICONE * e);
                    if let Some(m) = self.images.get(&i) { c.image_dans(m, b); } else {
                        // Pas d'image : une tuile a l'initiale, plutot qu'une vieille icone agrandie et floue.
                        c.carre(b, 16.0 * e, 0xFF8A90A2, 0xFF5A6072);
                        if let Some(s) = index[i].symbole() { c.symbole(s, b, 38.0 * e, BLANC); } else { c.ecrire(&index[i].nom.chars().next().unwrap_or('?').to_uppercase().to_string(), b, 34.0 * e, true, BLANC, Sens::Centre); }
                    }
                    c.ecrire(&index[i].nom, (r.0 + 6.0 * e, r.1 + 94.0 * e, r.2 - 12.0 * e, 24.0 * e), 13.0 * e, false, BLANC, Sens::Centre);
                }
                Cible::Page(i) => c.rond(r.0 + r.2 / 2.0, r.1 + r.3 / 2.0, 8.0 * e, if i == page { 0xFFFFFFFF } else { 0x60FFFFFF }),
            }
        }
        if self.vues.is_empty() { c.ecrire("Aucune application ne correspond", (0.0, c.h as f32 / 2.0 - 20.0, c.l as f32, 40.0), 16.0 * e, false, GRIS, Sens::Centre); }
    }
    fn sous(&self, h: HWND, x: f32, y: f32) -> Option<Cible> { self.zones(h).into_iter().find(|(r, _)| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3).map(|z| z.1) }
    fn page(&mut self, h: HWND, d: isize) {
        let p = self.plan(h).page();
        let n = self.vues.len().div_ceil(p).max(1);
        self.choix = bouger(self.choix / p, n, d) * p;
    }
}
fn cacher(h: HWND, g: &mut Grille) {
    g.ferme_a = std::time::Instant::now();
    // Deux images plein ecran ne restent pas en memoire pour rien.
    g.calque = None; g.fond = None;
    unsafe { let _ = ShowWindow(h, SW_HIDE); }
}
pub fn basculer(h: HWND) {
    let Some(g) = etat::<Grille>(h) else { return };
    unsafe {
        if IsWindowVisible(h).as_bool() { return cacher(h, g); }
        // Le clic dans le Dock vient de fermer la grille : ne pas la rouvrir aussitot.
        if g.ferme_a.elapsed().as_millis() < 200 { return; }
        let (l, ht) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let (Some(c), Some(f)) = (Calque::neuf(l, ht), Calque::neuf(l, ht)) else { return };
        let m = l as f32 / 20.0;
        if let Some(i) = ecran_flou(l, ht) { f.image_etiree(&i, (-m, -m, l as f32 + 2.0 * m, ht as f32 + 2.0 * m)); }
        f.carre((-20.0, -20.0, l as f32 + 40.0, ht as f32 + 40.0), 1.0, 0x8C14141C, 0xA814141C);
        g.calque = Some(c); g.fond = Some(f);
        g.saisie.clear(); g.survol = None; g.chercher(); g.dessiner(h);
        let p = souris(); g.souris = (p.x, p.y);
        let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, l, ht, SWP_SHOWWINDOW);
        menu::premier_plan(h);
        crate::dessin::redessiner(h);
        g.demander(h);
    }
}
impl Grille {
    /// Les grandes icones se lisent une fois, a cote, et arrivent au fur et a mesure.
    fn demander(&mut self, h: HWND) {
        let v: Vec<_> = self.index().iter().enumerate().filter_map(|(i, a)| Some((i, a.adresse()?))).collect();
        if self.demandees || v.is_empty() { return; }
        self.demandees = true;
        let (t, h) = (ech(h, ICONE as i32), h.0 as isize);
        std::thread::spawn(move || unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            for (i, a) in v {
                let Some(p) = coque::vignette(&a, t, true) else { continue };
                let p = Box::into_raw(Box::new(p));
                if PostMessageW(HWND(h as *mut _), IMAGE, WPARAM(i), LPARAM(p as isize)).is_err() { drop(Box::from_raw(p)); }
            }
            windows::Win32::System::Com::CoUninitialize();
        });
    }
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(g) = etat::<Grille>(h) else { return DefWindowProcW(h, m, w, l) };
    let (x, y) = (point(l).0 as f32, point(l).1 as f32);
    match m {
        WM_PAINT => { let mut p = PAINTSTRUCT::default(); let dc = BeginPaint(h, &mut p); if let Some(c) = &g.calque { c.copier(dc); } let _ = EndPaint(h, &p); return LRESULT(0); }
        WM_ERASEBKGND => return LRESULT(1),
        IMAGE => {
            let (p, lg, ht) = *Box::from_raw(l.0 as *mut coque::Pixels);
            if let Some(i) = Image::depuis_pixels(p, lg, ht) { g.images.insert(w.0, i); }
            // Un seul dessin pour toutes les icones deja arrivees.
            let mut a = MSG::default();
            if g.calque.is_none() || PeekMessageW(&mut a, h, IMAGE, IMAGE, PM_NOREMOVE).as_bool() { return LRESULT(0); }
        }
        WM_ACTIVATE if w.0 & 0xffff == 0 => { cacher(h, g); return LRESULT(0); }
        WM_CLOSE => { cacher(h, g); return LRESULT(0); }
        WM_CHAR => {
            match char::from_u32(w.0 as u32) { Some('\u{8}') => { g.saisie.pop(); } Some(c) if !c.is_control() && g.saisie.len() < 100 => g.saisie.push(c), _ => return LRESULT(0) }
            g.survol = None; g.chercher();
        }
        WM_KEYDOWN => {
            let (n, c) = (g.vues.len(), g.plan(h).cols as isize);
            match VIRTUAL_KEY(w.0 as u16) {
                VK_ESCAPE if g.saisie.is_empty() => { cacher(h, g); return LRESULT(0); }
                VK_ESCAPE => { g.saisie.clear(); g.chercher(); }
                VK_RETURN => { if let Some(i) = g.vues.get(g.choix).copied() { let m = g.menu; cacher(h, g); menu::demarrer(m, i); } return LRESULT(0); }
                VK_NEXT => g.page(h, 1), VK_PRIOR => g.page(h, -1),
                k @ (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) => {
                    let d = match k { VK_LEFT => -1, VK_RIGHT => 1, VK_UP => -c, _ => c };
                    if g.clavier { g.choix = bouger(g.choix, n, d); }
                    g.clavier = true; g.survol = None;
                }
                _ => return DefWindowProcW(h, m, w, l),
            }
        }
        WM_MOUSEWHEEL => { g.page(h, if (w.0 >> 16) as i16 > 0 { -1 } else { 1 }); g.clavier = false; g.survol = None; }
        WM_MOUSEMOVE => {
            // Windows envoie un mouvement a l'ouverture, meme quand la souris n'a pas bouge.
            if g.souris == point(l) { return LRESULT(0); }
            g.souris = point(l);
            let q = g.sous(h, x, y);
            if q == g.survol { return LRESULT(0); }
            g.survol = q; g.clavier = false;
        }
        WM_LBUTTONUP => match g.sous(h, x, y) {
            Some(Cible::Appli(n)) => { let (m, i) = (g.menu, g.vues[n]); cacher(h, g); menu::demarrer(m, i); return LRESULT(0); }
            Some(Cible::Page(p)) => { g.choix = p * g.plan(h).page(); g.clavier = false; }
            Some(Cible::Champ) => {}
            None => { cacher(h, g); return LRESULT(0); }
        },
        _ => return DefWindowProcW(h, m, w, l),
    }
    g.dessiner(h);
    crate::dessin::redessiner(h);
    LRESULT(0)
}
/// L'index des applis vient d'arriver ou de changer.
pub fn actualiser(h: HWND) {
    let Some(g) = etat::<Grille>(h) else { return };
    g.images.clear(); g.demandees = false; g.chercher();
    if g.calque.is_some() { g.dessiner(h); crate::dessin::redessiner(h); g.demander(h); }
}
pub fn creer_grille(menu: HWND) -> HWND {
    creer(Forme { classe: "CoquilleGrille", titre: "Applications", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW, style: WS_POPUP, cadre: RECT { right: 10, bottom: 10, ..Default::default() }, double_clic: false }, procedure,
        Grille { menu, saisie: String::new(), vues: vec![], choix: 0, survol: None, clavier: false, calque: None, fond: None, images: HashMap::new(), demandees: false, souris: (0, 0), ferme_a: std::time::Instant::now() - std::time::Duration::from_secs(1) })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_et_clavier() {
        let p = Plan::neuf(1920.0, 1080.0, 1.0);
        assert_eq!((p.cols, p.rangs), (7, 5));
        for (l, h, e) in [(1280.0, 800.0, 1.0), (1024.0, 768.0, 1.0), (1366.0, 768.0, 1.5), (300.0, 200.0, 2.0)] { let p = Plan::neuf(l, h, e); assert!(p.page() >= 1 && (l < 400.0 || p.y + p.rangs as f32 * CASE.1 * e <= h - 56.0 * e), "{l} {h}"); }
        assert_eq!([bouger(0, 5, -1), bouger(4, 5, 7), bouger(0, 0, 1), bouger(2, 5, 1)], [0, 4, 0, 3]);
    }
}
