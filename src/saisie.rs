//! Une petite boite qui demande une ligne de texte.
use crate::{commun::*, dessin::*};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Boite { titre: String, champ: HWND }

unsafe extern "system" fn procedure(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            if let Some(b) = etat::<Boite>(h) {
                let e = |v| ech(h, v);
                peindre(h, |t| { t.plein(cadre(0, 0, t.l, t.h), PANNEAU); t.texte(&b.titre, cadre(e(16), e(10), t.l - e(32), e(24)), TEXTE, e(15), true, GAUCHE); t.texte("Entrée pour valider, Échap pour annuler", cadre(e(16), e(76), t.l - e(32), e(20)), DISCRET, e(12), false, GAUCHE); });
                return LRESULT(0);
            }
        }
        WM_SETFOCUS => if let Some(b) = etat::<Boite>(h) { let _ = SetFocus(b.champ); },
        _ => {}
    }
    DefWindowProcW(h, m, wp, l)
}
pub fn demander(titre: &str, secret: bool) -> Option<String> {
    unsafe {
        let (lx, ly) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let h = creer(Forme { classe: "CoquilleSaisie", titre: "Coquille", ex: WS_EX_TOPMOST | WS_EX_TOOLWINDOW, style: WS_POPUP, cadre: cadre(0, 0, 400, 110), double_clic: false }, procedure, Boite { titre: titre.into(), champ: HWND::default() });
        let e = |v| ech(h, v);
        let _ = SetWindowPos(h, None, (lx - e(400)) / 2, (ly - e(110)) / 2, e(400), e(110), SWP_NOZORDER);
        let s = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32 | if secret { ES_PASSWORD as u32 } else { 0 });
        let champ = CreateWindowExW(WS_EX_CLIENTEDGE, w!("EDIT"), None, s, e(16), e(40), e(368), e(28), h, None, None, None).ok()?;
        let f: HFONT = police(e(14), false);
        SendMessageW(champ, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(1));
        etat::<Boite>(h)?.champ = champ;
        habiller(h);
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(champ);
        let mut m = MSG::default();
        let mut r = None;
        while IsWindow(h).as_bool() && GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_KEYDOWN && m.hwnd == champ {
                if m.wParam.0 == VK_ESCAPE.0 as usize { break; }
                if m.wParam.0 == VK_RETURN.0 as usize {
                    let mut t = [0u16; 512];
                    GetWindowTextW(champ, &mut t);
                    r = Some(etroit(&t));
                    break;
                }
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let _ = DestroyWindow(h);
        r
    }
}
