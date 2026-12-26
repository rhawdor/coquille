//! Dessin lisse et transparent (GDI+ vers une fenetre « en couches »), pour le Dock.
use crate::commun::{large, ptr};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus as gp;
use windows::Win32::UI::WindowsAndMessaging::*;

pub type Rect = (f32, f32, f32, f32);
#[derive(Clone, Copy)]
pub enum Sens { Gauche, Centre, Droite }
pub const BLANC: u32 = 0xFFF2F2F7;
pub const GRIS: u32 = 0xFFA8A8B2;
/// Police de symboles livree avec Windows 10 et 11.
pub const SYMBOLES: &str = "Segoe MDL2 Assets";
pub const WIFI: &str = "\u{E701}"; pub const CABLE: &str = "\u{E839}"; pub const LUNE: &str = "\u{E708}"; pub const CLOCHE: &str = "\u{EA8F}"; pub const ENGRENAGE: &str = "\u{E713}";
pub const SON: &str = "\u{E767}"; pub const MUET: &str = "\u{E74F}"; pub const SOLEIL: &str = "\u{E706}"; pub const COCHE: &str = "\u{E73E}"; pub const ECRAN: &str = "\u{E7F4}"; pub const INFO: &str = "\u{E946}";
pub const HAUT: &str = "\u{E70E}"; pub const MARCHE: &str = "\u{E7E8}"; pub const PILE: &str = "\u{E945}"; pub const APPLIS: &str = "\u{ECAA}"; pub const ONDES: [&str; 4] = ["\u{E992}", "\u{E993}", "\u{E994}", "\u{E995}"];
pub const DOSSIER: &str = "\u{E8B7}"; pub const LOUPE: &str = "\u{E721}"; pub const MAISON: &str = "\u{E80F}"; pub const ORDI: &str = "\u{E977}"; pub const RECU: &str = "\u{E896}"; pub const PAPIER: &str = "\u{E8A5}"; pub const PHOTO: &str = "\u{E8B9}";
pub const MUSIQUE: &str = "\u{E8D6}"; pub const FILM: &str = "\u{E714}"; pub const DISQUE: &str = "\u{EDA2}"; pub const POUBELLE: &str = "\u{E74D}"; pub const LISTE: &str = "\u{EA37}"; pub const TUILES: &str = "\u{E8A9}";

/// Pixels premultiplies, 8 bits par couleur : le format qu'attend UpdateLayeredWindow.
const PARGB: i32 = 0xE200B;

pub fn demarrer() {
    let i = gp::GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
    let mut j = 0usize;
    unsafe { gp::GdiplusStartup(&mut j, &i, std::ptr::null_mut()); }
}
unsafe fn tampon(l: i32, h: i32) -> Option<(HDC, HBITMAP, *mut u32)> {
    let mut i = BITMAPINFO::default();
    i.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: l, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let dc = CreateCompatibleDC(None);
    let mut p = std::ptr::null_mut();
    match CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut p, None, 0) { Ok(b) => { SelectObject(dc, b); Some((dc, b, p as *mut u32)) } Err(_) => { let _ = DeleteDC(dc); None } }
}

pub struct Image { image: *mut gp::GpBitmap, _pixels: Vec<u32>, l: i32, h: i32 }
impl Drop for Image { fn drop(&mut self) { unsafe { gp::GdipDisposeImage(self.image as _); } } }
impl Image {
    /// L'icone est peinte sur noir puis sur blanc : l'ecart donne la transparence, meme pour les vieilles icones a masque.
    pub fn depuis_icone(i: isize, t: i32) -> Option<Image> {
        if i == 0 { return None; }
        unsafe {
            let (dc, b, p) = tampon(t, t)?;
            let n = (t * t) as usize;
            let peindre = |c: u32| { for k in 0..n { *p.add(k) = c; } let _ = DrawIconEx(dc, 0, 0, HICON(i as *mut _), t, t, 0, None, DI_NORMAL); let _ = GdiFlush(); (0..n).map(|k| *p.add(k)).collect::<Vec<u32>>() };
            let (noir, blanc) = (peindre(0), peindre(0xffffff));
            let _ = DeleteDC(dc); let _ = DeleteObject(b);
            let px: Vec<u32> = noir.iter().zip(&blanc).map(|(n, b)| melange(*n, *b)).collect();
            Image::depuis_pixels(px, t, t)
        }
    }
    pub fn depuis_pixels(px: Vec<u32>, l: i32, h: i32) -> Option<Image> {
        if l <= 0 || h <= 0 || px.len() < (l * h) as usize { return None; }
        let mut g = std::ptr::null_mut();
        unsafe { gp::GdipCreateBitmapFromScan0(l, h, l * 4, PARGB, Some(px.as_ptr() as *const u8), &mut g); }
        (!g.is_null()).then_some(Image { image: g, _pixels: px, l, h })
    }
}
/// L'ecran en miniature floue : agrandie, elle fait un fond depoli sans rien demander a la carte graphique.
pub fn ecran_flou(l: i32, h: i32) -> Option<Image> {
    let (a, b) = ((l / 20).max(2), (h / 20).max(2));
    unsafe {
        let (dc, bmp, p) = tampon(a, b)?;
        let e = GetDC(None);
        SetStretchBltMode(dc, HALFTONE);
        let _ = StretchBlt(dc, 0, 0, a, b, e, 0, 0, l, h, SRCCOPY);
        let _ = GdiFlush();
        ReleaseDC(None, e);
        let mut px: Vec<u32> = (0..(a * b) as usize).map(|k| *p.add(k)).collect();
        let _ = DeleteDC(dc); let _ = DeleteObject(bmp);
        for _ in 0..3 { px = flouter(&px, a, b); }
        Image::depuis_pixels(px, a, b)
    }
}
/// Moyenne de chaque point avec ses voisins (5 sur 5) ; le resultat est opaque.
fn flouter(px: &[u32], l: i32, h: i32) -> Vec<u32> {
    (0..h).flat_map(|y| (0..l).map(move |x| (x, y))).map(|(x, y)| {
        let mut s = [0u32; 3];
        for dy in -2..=2 { for dx in -2..=2 { let c = px[((y + dy).clamp(0, h - 1) * l + (x + dx).clamp(0, l - 1)) as usize]; for k in 0..3 { s[k] += c >> (8 * k) & 255; } } }
        0xFF00_0000 | (s[2] / 25) << 16 | (s[1] / 25) << 8 | s[0] / 25
    }).collect()
}
thread_local! { static POLICES: std::cell::RefCell<std::collections::HashMap<(&'static str, u32), *mut gp::GpFont>> = std::cell::RefCell::new(Default::default()); }
/// Les polices se gardent : les recreer a chaque ligne couterait plus que le texte lui-meme.
fn police(nom: &'static str, taille: f32) -> *mut gp::GpFont {
    POLICES.with(|p| *p.borrow_mut().entry((nom, taille.to_bits())).or_insert_with(|| unsafe {
        let n = large(nom);
        let (mut f, mut p) = (std::ptr::null_mut(), std::ptr::null_mut());
        if gp::GdipCreateFontFamilyFromName(ptr(&n), std::ptr::null_mut(), &mut f) != gp::Status(0) { gp::GdipGetGenericFontFamilySansSerif(&mut f); }
        gp::GdipCreateFont(f, taille, 0, gp::UnitPixel, &mut p);
        gp::GdipDeleteFontFamily(f);
        p
    }))
}
fn melange(noir: u32, blanc: u32) -> u32 {
    let a = 255 - ((blanc >> 8 & 255) as i32 - (noir >> 8 & 255) as i32).clamp(0, 255) as u32;
    let c = |d: u32| (noir >> d & 255).min(a) << d;
    a << 24 | c(16) | c(8) | c(0)
}

pub struct Calque { dc: HDC, bmp: HBITMAP, px: *mut u32, g: *mut gp::GpGraphics, support: *mut gp::GpBitmap, pub l: i32, pub h: i32 }
impl Drop for Calque {
    fn drop(&mut self) { unsafe { gp::GdipDeleteGraphics(self.g); gp::GdipDisposeImage(self.support as _); let _ = DeleteDC(self.dc); let _ = DeleteObject(self.bmp); } }
}
impl Calque {
    pub fn neuf(l: i32, h: i32) -> Option<Calque> {
        unsafe {
            let (dc, bmp, px) = tampon(l, h)?;
            let (mut support, mut g) = (std::ptr::null_mut(), std::ptr::null_mut());
            gp::GdipCreateBitmapFromScan0(l, h, l * 4, PARGB, Some(px as *const u8), &mut support);
            gp::GdipGetImageGraphicsContext(support as _, &mut g);
            gp::GdipSetSmoothingMode(g, gp::SmoothingMode(4));
            gp::GdipSetInterpolationMode(g, gp::InterpolationMode(7));
            gp::GdipSetPixelOffsetMode(g, gp::PixelOffsetMode(2));
            gp::GdipSetTextRenderingHint(g, gp::TextRenderingHint(4));
            Some(Calque { dc, bmp, px, g, support, l, h })
        }
    }
    pub fn vider(&self) { unsafe { std::ptr::write_bytes(self.px, 0, (self.l * self.h) as usize); } }
    unsafe fn contour(x: f32, y: f32, l: f32, h: f32, r: f32) -> *mut gp::GpPath {
        let mut p = std::ptr::null_mut();
        gp::GdipCreatePath(gp::FillMode(0), &mut p);
        let d = (r * 2.0).min(l).min(h);
        for (ax, ay, a) in [(x, y, 180.0), (x + l - d, y, 270.0), (x + l - d, y + h - d, 0.0), (x, y + h - d, 90.0)] { gp::GdipAddPathArc(p, ax, ay, d, d, a, 90.0); }
        gp::GdipClosePathFigure(p);
        p
    }
    /// Rectangle arrondi, en degrade vertical. Couleurs 0xAARRGGBB.
    pub fn carre(&self, (x, y, l, h): (f32, f32, f32, f32), r: f32, haut: u32, bas: u32) {
        unsafe {
            let p = Self::contour(x, y, l, h, r);
            let mut b = std::ptr::null_mut();
            let (a, z) = (gp::PointF { X: x, Y: y - 1.0 }, gp::PointF { X: x, Y: y + h + 1.0 });
            gp::GdipCreateLineBrush(&a, &z, haut, bas, gp::WrapMode(3), &mut b);
            gp::GdipFillPath(self.g, b as _, p);
            gp::GdipDeleteBrush(b as _); gp::GdipDeletePath(p);
        }
    }
    pub fn bord(&self, (x, y, l, h): (f32, f32, f32, f32), r: f32, c: u32, e: f32) {
        unsafe {
            let p = Self::contour(x, y, l, h, r);
            let mut s = std::ptr::null_mut();
            gp::GdipCreatePen1(c, e, gp::UnitPixel, &mut s);
            gp::GdipDrawPath(self.g, s, p);
            gp::GdipDeletePen(s); gp::GdipDeletePath(p);
        }
    }
    pub fn rond(&self, x: f32, y: f32, d: f32, c: u32) {
        unsafe { let mut b = std::ptr::null_mut(); gp::GdipCreateSolidFill(c, &mut b); gp::GdipFillEllipse(self.g, b as _, x - d / 2.0, y - d / 2.0, d, d); gp::GdipDeleteBrush(b as _); }
    }
    pub fn image(&self, i: &Image, x: f32, y: f32, t: f32) { unsafe { gp::GdipDrawImageRect(self.g, i.image as _, x, y, t, t); } }
    pub fn image_etiree(&self, i: &Image, r: Rect) { unsafe { gp::GdipDrawImageRect(self.g, i.image as _, r.0, r.1, r.2, r.3); } }
    /// L'image entiere, centree dans `r` sans la deformer.
    pub fn image_dans(&self, i: &Image, r: Rect) {
        let k = (r.2 / i.l as f32).min(r.3 / i.h as f32);
        let (l, h) = (i.l as f32 * k, i.h as f32 * k);
        self.image_etiree(i, (r.0 + (r.2 - l) / 2.0, r.1 + (r.3 - h) / 2.0, l, h));
    }
    /// Reprend tous les pixels d'un calque de meme taille.
    pub fn recopier(&self, o: &Calque) {
        if (self.l, self.h) != (o.l, o.h) { return; }
        unsafe { gp::GdipFlush(self.g, gp::FlushIntention(1)); gp::GdipFlush(o.g, gp::FlushIntention(1)); std::ptr::copy_nonoverlapping(o.px, self.px, (self.l * self.h) as usize); }
    }
    /// Texte centre sur `x`, dans une pastille. Reste dans le calque.
    pub fn etiquette(&self, s: &str, x: f32, y: f32, taille: f32) {
        unsafe {
            let (t, n) = (large(s), large("Segoe UI"));
            let (mut f, mut p, mut b) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if gp::GdipCreateFontFamilyFromName(ptr(&n), std::ptr::null_mut(), &mut f) != gp::Status(0) { gp::GdipGetGenericFontFamilySansSerif(&mut f); }
            gp::GdipCreateFont(f, taille, 0, gp::UnitPixel, &mut p);
            let libre = gp::RectF { X: 0.0, Y: 0.0, Width: self.l as f32, Height: taille * 2.0 };
            let mut m = gp::RectF::default();
            gp::GdipMeasureString(self.g, ptr(&t), -1, p, &libre, std::ptr::null(), &mut m, std::ptr::null_mut(), std::ptr::null_mut());
            let (l, h) = (m.Width + taille, m.Height + taille * 0.5);
            let g = (x - l / 2.0).clamp(0.0, (self.l as f32 - l).max(0.0));
            self.carre((g, y - h, l, h), taille * 0.5, 0xF0323236, 0xF0323236);
            gp::GdipCreateSolidFill(0xFFF2F2F7, &mut b);
            let r = gp::RectF { X: g + taille * 0.5, Y: y - h + taille * 0.25, Width: m.Width + 2.0, Height: m.Height };
            gp::GdipDrawString(self.g, ptr(&t), -1, p, &r, std::ptr::null(), b as _);
            gp::GdipDeleteBrush(b as _); gp::GdipDeleteFont(p); gp::GdipDeleteFontFamily(f);
        }
    }
    pub fn copier(&self, dc: HDC) { unsafe { gp::GdipFlush(self.g, gp::FlushIntention(1)); let _ = BitBlt(dc, 0, 0, self.l, self.h, self.dc, 0, 0, SRCCOPY); } }
    pub fn ecrire(&self, s: &str, r: Rect, taille: f32, gras: bool, c: u32, sens: Sens) { self.poser_texte(s, r, taille, if gras { "Segoe UI Semibold" } else { "Segoe UI" }, c, sens, true); }
    /// Texte centre sur plusieurs lignes, en haut du cadre.
    pub fn paragraphe(&self, s: &str, r: Rect, taille: f32, c: u32) { self.poser_texte(s, r, taille, "Segoe UI", c, Sens::Centre, false); }
    pub fn symbole(&self, s: &str, r: Rect, taille: f32, c: u32) { self.poser_texte(s, r, taille, SYMBOLES, c, Sens::Centre, true); }
    fn poser_texte(&self, s: &str, r: Rect, taille: f32, nom: &'static str, c: u32, sens: Sens, une: bool) {
        if s.is_empty() { return; }
        unsafe {
            let (t, p) = (large(s), police(nom, taille));
            let (mut b, mut m) = (std::ptr::null_mut(), std::ptr::null_mut());
            // 0x1000 : une seule ligne.
            gp::GdipCreateStringFormat(if une { 0x1000 } else { 0 }, 0, &mut m);
            gp::GdipSetStringFormatAlign(m, gp::StringAlignment(match sens { Sens::Gauche => 0, Sens::Centre => 1, Sens::Droite => 2 }));
            gp::GdipSetStringFormatLineAlign(m, gp::StringAlignment(une as i32));
            gp::GdipSetStringFormatTrimming(m, gp::StringTrimming(3));
            gp::GdipCreateSolidFill(c, &mut b);
            let r = gp::RectF { X: r.0, Y: r.1, Width: r.2, Height: r.3 };
            gp::GdipDrawString(self.g, ptr(&t), -1, p, &r, m, b as _);
            gp::GdipDeleteBrush(b as _); gp::GdipDeleteStringFormat(m);
        }
    }
    /// Largeur et hauteur d'un paragraphe contraint a `l`.
    pub fn mesurer(&self, s: &str, l: f32, taille: f32) -> (f32, f32) {
        let (t, p) = (large(s), police("Segoe UI", taille));
        let mut m = gp::RectF::default();
        unsafe { gp::GdipMeasureString(self.g, ptr(&t), -1, p, &gp::RectF { X: 0.0, Y: 0.0, Width: l, Height: 1000.0 }, std::ptr::null(), &mut m, std::ptr::null_mut(), std::ptr::null_mut()); }
        (m.Width.min(l), m.Height)
    }
    /// Une glissiere pleine, avec son symbole dans la partie gauche.
    pub fn glissiere(&self, r: Rect, v: u32, symbole: &str, e: f32) {
        let d = r.3;
        self.carre(r, d / 2.0, 0x38FFFFFF, 0x38FFFFFF);
        let l = d + (r.2 - d) * v.min(100) as f32 / 100.0;
        self.carre((r.0, r.1, l, d), d / 2.0, 0xFFF4F4F8, 0xFFE6E6EC);
        self.bord((r.0 + l - d + 0.5, r.1 + 0.5, d - 1.0, d - 1.0), d / 2.0, 0x30000000, 1.0);
        self.symbole(symbole, (r.0, r.1, d, d), 14.0 * e, 0xFF4A4A50);
    }
    pub fn montrer(&self, h: HWND, x: i32, y: i32) {
        unsafe {
            gp::GdipFlush(self.g, gp::FlushIntention(1));
            let f = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
            let _ = UpdateLayeredWindow(h, None, Some(&POINT { x, y }), Some(&SIZE { cx: self.l, cy: self.h }), self.dc, Some(&POINT::default()), COLORREF(0), Some(&f), ULW_ALPHA);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::melange;
    #[test]
    fn transparence() {
        assert_eq!(melange(0, 0xffffff), 0, "vide");
        assert_eq!(melange(0x102030, 0x102030), 0xff102030, "opaque");
        assert_eq!(melange(0x400000, 0xbf7f7f) >> 24, 128, "a moitie");
    }
}
