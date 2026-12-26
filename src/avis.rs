//! Bulles d'information et notifications, en bas a droite.
use crate::{commun::*, dessin::*};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK};
use windows::Win32::UI::WindowsAndMessaging::*;

struct Carte { titre: String, texte: String }

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => if let Some(c) = etat::<Carte>(h) {
            let e = |v| ech(h, v);
            peindre(h, |t| {
                t.plein(cadre(0, 0, t.l, t.h), SURVOL);
                if c.titre.is_empty() { t.texte(&c.texte, cadre(e(8), 0, t.l - e(12), t.h), TEXTE, e(12), false, GAUCHE); return; }
                t.plein(cadre(0, 0, e(4), t.h), ACCENT);
                t.texte(&c.titre, cadre(e(16), e(10), t.l - e(28), e(20)), TEXTE, e(14), true, GAUCHE);
                t.ecrire(&c.texte, cadre(e(16), e(34), t.l - e(28), t.h - e(42)), DISCRET, e(13), false, DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX);
            });
            return LRESULT(0);
        },
        WM_TIMER | WM_LBUTTONUP => { let _ = KillTimer(h, 1); let _ = ShowWindow(h, SW_HIDE); }
        _ => {}
    }
    DefWindowProcW(h, m, w, l)
}
fn fenetre(classe: &str) -> HWND {
    creer(Forme { classe, titre: "", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, style: WS_POPUP, cadre: cadre(0, 0, 10, 10), double_clic: false }, procedure, Carte { titre: String::new(), texte: String::new() })
}
#[derive(Clone, Copy)]
pub struct Avis { note: HWND, bulle: HWND }
impl Avis {
    pub fn creer() -> Avis {
        let a = Avis { note: fenetre("CoquilleNote"), bulle: fenetre("CoquilleBulle") };
        habiller(a.note);
        a
    }
    /// `bas` : haut de la barre, au-dessus de laquelle tout s'affiche.
    pub fn notifier(&self, titre: &str, texte: &str, droite: i32, bas: i32) {
        let e = |v| ech(self.note, v);
        let titre = if titre.is_empty() { "Notification" } else { titre };
        self.montrer(self.note, titre, texte, cadre(droite - e(352), bas - e(112), e(340), e(100)), 6000);
    }
    pub fn bulle(&self, texte: &str, x: i32, droite: i32, bas: i32) {
        let e = |v| ech(self.bulle, v);
        let texte = texte.replace(['\r', '\n'], "  ");
        let l = (texte.chars().count() as i32 * e(7) + e(20)).min(e(420));
        self.montrer(self.bulle, "", &texte, cadre((x - l / 2).clamp(0, (droite - l).max(0)), bas - e(30), l, e(24)), 4000);
    }
    pub fn cacher_bulle(&self) { unsafe { let _ = ShowWindow(self.bulle, SW_HIDE); } }
    fn montrer(&self, h: HWND, titre: &str, texte: &str, r: RECT, ms: u32) {
        let Some(c) = etat::<Carte>(h) else { return };
        c.titre = titre.into(); c.texte = texte.into();
        unsafe {
            let _ = SetWindowPos(h, HWND_TOPMOST, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(h, 1, ms, None);
        }
        redessiner(h);
    }
}
