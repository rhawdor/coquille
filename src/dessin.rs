//! Dessin GDI en double tampon : ni navigateur, ni carte graphique a reveiller.
use crate::commun::{large, ptr};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const fn rvb(c: u32) -> COLORREF {
    COLORREF((c >> 16) & 0xff | c & 0xff00 | (c & 0xff) << 16)
}
pub const FOND: COLORREF = rvb(0x1c1c1e);
pub const PANNEAU: COLORREF = rvb(0x28282b);
pub const SURVOL: COLORREF = rvb(0x3a3a3e);
pub const CHOISI: COLORREF = rvb(0x1f5fbf);
pub const ACCENT: COLORREF = rvb(0x5cc8c0);
pub const TEXTE: COLORREF = rvb(0xf2f2f7);
pub const DISCRET: COLORREF = rvb(0xa1a1aa);
pub const ALERTE: COLORREF = rvb(0xe0a050);

pub const GAUCHE: DRAW_TEXT_FORMAT = DT_LEFT;
pub const CENTRE: DRAW_TEXT_FORMAT = DT_CENTER;
pub const DROITE: DRAW_TEXT_FORMAT = DT_RIGHT;

thread_local! { static POLICES: RefCell<HashMap<(i32, bool), isize>> = RefCell::new(HashMap::new()); }

pub fn police(taille: i32, gras: bool) -> HFONT {
    let h = POLICES.with(|p| *p.borrow_mut().entry((taille, gras)).or_insert_with(|| unsafe {
        let n = large("Segoe UI");
        CreateFontW(-taille, 0, 0, 0, if gras { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET.0 as u32, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0, ptr(&n)).0 as isize
    }));
    HFONT(h as *mut _)
}
pub fn cadre(x: i32, y: i32, l: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + l, bottom: y + h }
}

pub struct Toile {
    pub dc: HDC,
    pub l: i32,
    pub h: i32,
}
impl Toile {
    pub fn plein(&self, r: RECT, c: COLORREF) {
        unsafe { let b = CreateSolidBrush(c); FillRect(self.dc, &r, b); let _ = DeleteObject(b); }
    }
    pub fn arrondi(&self, r: RECT, c: COLORREF, rayon: i32) {
        unsafe {
            let b = CreateSolidBrush(c);
            let (av, ap) = (SelectObject(self.dc, b), SelectObject(self.dc, GetStockObject(NULL_PEN)));
            let _ = RoundRect(self.dc, r.left, r.top, r.right + 1, r.bottom + 1, rayon, rayon);
            SelectObject(self.dc, av); SelectObject(self.dc, ap);
            let _ = DeleteObject(b);
        }
    }
    /// Une ligne de texte, coupee par des points de suspension.
    pub fn texte(&self, s: &str, r: RECT, c: COLORREF, taille: i32, gras: bool, sens: DRAW_TEXT_FORMAT) {
        self.ecrire(s, r, c, taille, gras, sens | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
    }
    pub fn ecrire(&self, s: &str, mut r: RECT, c: COLORREF, taille: i32, gras: bool, f: DRAW_TEXT_FORMAT) {
        let mut t: Vec<u16> = s.encode_utf16().collect();
        if t.is_empty() { return; }
        unsafe {
            let a = SelectObject(self.dc, police(taille, gras));
            SetBkMode(self.dc, TRANSPARENT); SetTextColor(self.dc, c);
            DrawTextW(self.dc, &mut t, &mut r, f);
            SelectObject(self.dc, a);
        }
    }
    pub fn mesure(&self, s: &str, taille: i32, gras: bool) -> i32 {
        let t: Vec<u16> = s.encode_utf16().collect();
        let mut z = SIZE::default();
        unsafe {
            let a = SelectObject(self.dc, police(taille, gras));
            let _ = GetTextExtentPoint32W(self.dc, &t, &mut z);
            SelectObject(self.dc, a);
        }
        z.cx
    }
    /// Une petite loupe, dans un carre de cote `t`.
    pub fn loupe(&self, x: i32, y: i32, t: i32, c: COLORREF) {
        unsafe {
            let p = CreatePen(PS_SOLID, (t / 8).max(1), c);
            let (ap, ab) = (SelectObject(self.dc, p), SelectObject(self.dc, GetStockObject(NULL_BRUSH)));
            let d = t * 3 / 4;
            let _ = Ellipse(self.dc, x, y, x + d, y + d);
            let _ = MoveToEx(self.dc, x + d * 6 / 7, y + d * 6 / 7, None);
            let _ = LineTo(self.dc, x + t, y + t);
            SelectObject(self.dc, ap); SelectObject(self.dc, ab);
            let _ = DeleteObject(p);
        }
    }
    pub fn icone(&self, i: isize, x: i32, y: i32, t: i32) {
        if i != 0 { unsafe { let _ = DrawIconEx(self.dc, x, y, HICON(i as *mut _), t, t, 0, None, DI_NORMAL); } }
    }
}

/// Peint une fenetre entiere sans scintillement (a appeler sur WM_PAINT).
pub fn peindre(h: HWND, f: impl FnOnce(&Toile)) {
    unsafe {
        let mut p = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut p);
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        let m = CreateCompatibleDC(dc);
        let b = CreateCompatibleBitmap(dc, r.right.max(1), r.bottom.max(1));
        let a = SelectObject(m, b);
        f(&Toile { dc: m, l: r.right, h: r.bottom });
        let _ = BitBlt(dc, 0, 0, r.right, r.bottom, m, 0, 0, SRCCOPY);
        SelectObject(m, a);
        let _ = DeleteObject(b); let _ = DeleteDC(m);
        let _ = EndPaint(h, &p);
    }
}
pub fn redessiner(h: HWND) {
    unsafe { let _ = InvalidateRect(h, None, false); }
}
/// Coins ronds et barre de titre sombre ; sans effet sur les Windows trop anciens.
pub fn habiller(h: HWND) {
    unsafe {
        let (rond, sombre) = (2i32, 1i32);
        let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(33), &rond as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(20), &sombre as *const _ as _, 4);
    }
}
