//! Toutes les fenetres d'un coup d'oeil (Win+Tab). Les miniatures sont celles de Windows (DWM) : vivantes, sans copie d'image.
use crate::{barre::{self, Tache}, bureau, commun::*, dessin::*};
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TITRE: i32 = 30;
const DUREE: f32 = 0.16;

struct Vue { h: isize, titre: String, icone: isize, miniature: isize, depart: RECT, place: RECT, reduite: bool }
struct Apercu { vues: Vec<Vue>, choix: usize, debut: Instant, souris: POINT }

/// Range des fenetres de toutes formes, a la meme echelle, la plus grande possible.
fn ranger(tailles: &[(i32, i32)], zone: RECT, ecart: i32, titre: i32) -> Vec<RECT> {
    let n = tailles.len();
    if n == 0 { return vec![]; }
    let (zl, zh) = ((zone.right - zone.left) as f32, (zone.bottom - zone.top) as f32);
    let mut mieux: (f32, usize) = (0.0, 1);
    let coupe = |rangs: usize| (0..rangs).map(move |r| (r * n / rangs, (r + 1) * n / rangs));
    let haut = |a: usize, b: usize| tailles[a..b].iter().map(|t| t.1.max(1)).max().unwrap_or(1) as f32;
    for rangs in 1..=n {
        let large = coupe(rangs).map(|(a, b)| (zl - ((b - a - 1) as i32 * ecart) as f32) / tailles[a..b].iter().map(|t| t.0.max(1) as f32).sum::<f32>()).fold(1.0f32, f32::min);
        let total: f32 = coupe(rangs).map(|(a, b)| haut(a, b)).sum();
        let k = large.min((zh - (rangs as i32 * titre + (rangs as i32 - 1) * ecart) as f32) / total);
        if k > mieux.0 { mieux = (k, rangs); }
    }
    let (k, rangs) = mieux;
    let total: f32 = coupe(rangs).map(|(a, b)| haut(a, b) * k).sum::<f32>() + (rangs as i32 * titre + (rangs as i32 - 1) * ecart) as f32;
    let mut y = zone.top as f32 + (zh - total) / 2.0;
    let mut v = vec![];
    for (a, b) in coupe(rangs) {
        let l: f32 = tailles[a..b].iter().map(|t| t.0.max(1) as f32 * k).sum::<f32>() + ((b - a - 1) as i32 * ecart) as f32;
        let (mut x, h) = (zone.left as f32 + (zl - l) / 2.0, haut(a, b) * k);
        for t in &tailles[a..b] {
            let (tl, th) = (t.0.max(1) as f32 * k, t.1.max(1) as f32 * k);
            v.push(cadre(x as i32, (y + (h - th) / 2.0) as i32, tl as i32, th as i32));
            x += tl + ecart as f32;
        }
        y += h + (titre + ecart) as f32;
    }
    v
}

impl Apercu {
    fn avance(&self) -> f32 { let x = (self.debut.elapsed().as_secs_f32() / DUREE).min(1.0); 1.0 - (1.0 - x).powi(3) }
    /// Glisse les miniatures de la vraie place des fenetres vers la grille.
    fn poser(&self) {
        let k = self.avance();
        let m = |a: i32, b: i32| a + ((b - a) as f32 * k) as i32;
        for v in self.vues.iter().filter(|v| v.miniature != 0) {
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY, opacity: 255, fVisible: TRUE,
                rcDestination: RECT { left: m(v.depart.left, v.place.left), top: m(v.depart.top, v.place.top), right: m(v.depart.right, v.place.right), bottom: m(v.depart.bottom, v.place.bottom) }, ..Default::default()
            };
            unsafe { let _ = DwmUpdateThumbnailProperties(v.miniature, &p); }
        }
    }
    fn dessiner(&self, h: HWND, t: &Toile) {
        let e = |v| ech(h, v);
        t.plein(cadre(0, 0, t.l, t.h), FOND);
        bureau::peindre_fond(t, 90);
        if self.vues.is_empty() { t.texte("Aucune fenêtre ouverte", cadre(0, 0, t.l, t.h), TEXTE, e(20), false, CENTRE); }
        // Les titres attendent la fin du mouvement, sinon ils flottent loin de leur fenetre.
        let pose = self.avance() >= 1.0;
        for (i, v) in self.vues.iter().enumerate() {
            let p = v.place;
            if i == self.choix && pose { t.arrondi(RECT { left: p.left - e(5), top: p.top - e(5), right: p.right + e(5), bottom: p.bottom + e(5) }, CHOISI, e(12)); }
            if v.miniature == 0 { t.arrondi(p, PANNEAU, e(10)); let c = e(48); t.icone(v.icone, (p.left + p.right - c) / 2, (p.top + p.bottom - c) / 2, c); }
            if pose {
                let titre = if v.reduite { format!("{} (réduite)", v.titre) } else { v.titre.clone() };
                let l = t.mesure(&titre, e(13), false).min((p.right - p.left).max(e(120)));
                t.texte(&titre, cadre((p.left + p.right - l) / 2, p.bottom + e(6), l + 2, e(TITRE - 8)), TEXTE, e(13), false, CENTRE);
            }
        }
    }
    fn vider(&mut self) { for v in self.vues.drain(..) { if v.miniature != 0 { unsafe { let _ = DwmUnregisterThumbnail(v.miniature); } } } }
}
fn fermer(h: HWND, a: &mut Apercu) {
    unsafe { let _ = KillTimer(h, 1); let _ = ShowWindow(h, SW_HIDE); }
    a.vider();
}
fn choisir(h: HWND, a: &mut Apercu, n: usize) {
    let Some(f) = a.vues.get(n).map(|v| HWND(v.h as *mut _)) else { return };
    // Activer avant de fermer : nous avons encore le droit de donner le premier plan.
    barre::activer(f);
    fermer(h, a);
}
fn remplir(h: HWND, a: &mut Apercu, taches: &[Tache], active: isize) {
    a.vider();
    let (ecr, e) = (barre::ecran(), |v| ech(h, v));
    for t in taches {
        let f = HWND(t.h as *mut _);
        unsafe {
            let reduite = IsIconic(f).as_bool();
            let mut r = RECT::default();
            let _ = GetWindowRect(f, &mut r);
            // Une fenetre reduite n'a plus d'image : on montre son icone.
            let miniature = if reduite { 0 } else { DwmRegisterThumbnail(h, f).unwrap_or(0) };
            if reduite || r.right <= r.left { r = cadre(ecr.right / 2, ecr.bottom - 1, e(320), e(200)); }
            a.vues.push(Vue { h: t.h, titre: t.titre.clone(), icone: t.icone, miniature, depart: r, place: r, reduite });
        }
    }
    let tailles: Vec<(i32, i32)> = a.vues.iter().map(|v| (v.depart.right - v.depart.left, v.depart.bottom - v.depart.top)).collect();
    let marge = e(48);
    for (v, p) in a.vues.iter_mut().zip(ranger(&tailles, RECT { left: marge, top: marge, right: ecr.right - marge, bottom: ecr.bottom - marge }, e(28), e(TITRE))) { v.place = p; }
    a.choix = taches.iter().position(|t| t.h == active).unwrap_or(0);
    a.debut = Instant::now();
    a.souris = souris();
}
pub fn basculer(h: HWND, taches: &[Tache], active: isize) {
    let Some(a) = etat::<Apercu>(h) else { return };
    unsafe {
        if IsWindowVisible(h).as_bool() { return fermer(h, a); }
        remplir(h, a, taches, active);
        a.poser();
        let e = barre::ecran();
        let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, e.right, e.bottom, SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(h);
        SetTimer(h, 1, 10, None);
    }
    redessiner(h);
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(a) = etat::<Apercu>(h) else { return DefWindowProcW(h, m, w, l) };
    let sous = |a: &Apercu| { let (x, y) = point(l); a.vues.iter().position(|v| dans(&RECT { bottom: v.place.bottom + ech(h, TITRE), ..v.place }, x, y)) };
    match m {
        WM_PAINT => peindre(h, |t| a.dessiner(h, t)),
        WM_ERASEBKGND => return LRESULT(1),
        WM_TIMER => { a.poser(); if a.avance() >= 1.0 { let _ = KillTimer(h, 1); redessiner(h); } }
        // Windows envoie un mouvement a l'ouverture meme si la souris n'a pas bouge : il volerait le choix du clavier.
        WM_MOUSEMOVE if souris() == a.souris => {}
        WM_MOUSEMOVE => if let Some(n) = sous(a) { if n != a.choix { a.choix = n; redessiner(h); } },
        WM_LBUTTONUP => match sous(a) { Some(n) => choisir(h, a, n), None => fermer(h, a) },
        WM_KEYDOWN => {
            let n = a.vues.len().max(1);
            match VIRTUAL_KEY(w.0 as u16) {
                VK_ESCAPE => fermer(h, a),
                VK_RETURN => { let c = a.choix; choisir(h, a, c); }
                VK_RIGHT | VK_DOWN => { a.choix = (a.choix + 1) % n; redessiner(h); }
                VK_LEFT | VK_UP => { a.choix = (a.choix + n - 1) % n; redessiner(h); }
                _ => {}
            }
        }
        WM_ACTIVATE if w.0 & 0xffff == 0 => if IsWindowVisible(h).as_bool() { fermer(h, a); },
        WM_CLOSE => fermer(h, a),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
pub fn creer_apercu() -> HWND {
    creer(Forme { classe: "CoquilleApercu", titre: "", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW, style: WS_POPUP, cadre: cadre(0, 0, 10, 10), double_clic: false }, procedure, Apercu { vues: vec![], choix: 0, debut: Instant::now(), souris: POINT::default() })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grille() {
        let zone = RECT { left: 48, top: 48, right: 1872, bottom: 1032 };
        let formes = [(1920, 1000), (800, 600), (300, 900), (1200, 200), (640, 480)];
        for n in 0..=30usize {
            let t: Vec<_> = (0..n).map(|i| formes[i % 5]).collect();
            let r = ranger(&t, zone, 28, 30);
            assert_eq!(r.len(), n);
            for (i, a) in r.iter().enumerate() {
                assert!(a.left >= 47 && a.top >= 47 && a.right <= 1873 && a.bottom + 30 <= 1033 && a.right > a.left && a.bottom > a.top, "{n} fenetres : {a:?}");
                for b in &r[i + 1..] { assert!(a.right <= b.left || b.right <= a.left || a.bottom + 30 <= b.top || b.bottom + 30 <= a.top, "chevauchement"); }
            }
        }
    }
}
