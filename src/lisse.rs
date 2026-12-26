//! Dessin lisse et transparent (GDI+ vers une fenetre « en couches »), pour le Dock.
use crate::commun::{large, ptr};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus as gp;
use windows::Win32::UI::WindowsAndMessaging::*;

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

pub struct Image { image: *mut gp::GpBitmap, _pixels: Vec<u32> }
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
            let mut g = std::ptr::null_mut();
            gp::GdipCreateBitmapFromScan0(t, t, t * 4, PARGB, Some(px.as_ptr() as *const u8), &mut g);
            (!g.is_null()).then_some(Image { image: g, _pixels: px })
        }
    }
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
