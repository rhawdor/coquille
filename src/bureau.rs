//! Le bureau : fond d'ecran et icones, sous toutes les fenetres.
use crate::{commun::*, coque, dessin::*, systeme};
use std::ffi::OsStr;
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::{GdipCreateFromHDC, GdipDeleteGraphics, GdipDisposeImage, GdipDrawImageRectRectI, GdipGetImageHeight, GdipGetImageWidth, GdipLoadImageFromFile, GdipSetInterpolationMode, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, InterpolationMode, Status, UnitPixel};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CHANGE: u32 = WM_APP + 1;
const CASE: (i32, i32) = (92, 96);

struct Objet { nom: String, ouvrir: PathBuf, icone: isize, special: bool }
struct Bureau { fond: HBITMAP, objets: Vec<Objet>, choix: Option<usize>, dossiers: Vec<PathBuf> }

fn etendue() -> RECT { unsafe { cadre(GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) } }

unsafe extern "system" fn un_ecran(m: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> BOOL { let _ = m; (*(l.0 as *mut Vec<RECT>)).push(*r); TRUE }

/// Image prete a copier, chaque ecran rempli sans deformer. Lue une fois, puis GDI+ est referme.
fn fond(h: HWND) -> HBITMAP {
    unsafe {
        let e = etendue();
        let dc = GetDC(h);
        let m = CreateCompatibleDC(dc);
        let b = CreateCompatibleBitmap(dc, e.right - e.left, e.bottom - e.top);
        let a = SelectObject(m, b);
        Toile { dc: m, l: 0, h: 0 }.plein(cadre(0, 0, e.right - e.left, e.bottom - e.top), COLORREF(GetSysColor(COLOR_DESKTOP)));
        let mut jeton = 0usize;
        let i = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        if let Some(p) = systeme::fond_ecran() {
            if GdiplusStartup(&mut jeton, &i, std::ptr::null_mut()) == Status(0) {
                let c = large(&p);
                let (mut img, mut g) = (std::ptr::null_mut(), std::ptr::null_mut());
                if GdipLoadImageFromFile(ptr(&c), &mut img) == Status(0) {
                    let (mut il, mut ih) = (0u32, 0u32);
                    GdipGetImageWidth(img, &mut il); GdipGetImageHeight(img, &mut ih);
                    GdipCreateFromHDC(m, &mut g);
                    GdipSetInterpolationMode(g, InterpolationMode(7));
                    let mut ecrans: Vec<RECT> = vec![];
                    let _ = EnumDisplayMonitors(None, None, Some(un_ecran), LPARAM(&mut ecrans as *mut _ as isize));
                    for r in ecrans {
                        let (l, ht) = (r.right - r.left, r.bottom - r.top);
                        let k = (l as f64 / il.max(1) as f64).max(ht as f64 / ih.max(1) as f64);
                        let (sl, sh) = ((l as f64 / k) as i32, (ht as f64 / k) as i32);
                        GdipDrawImageRectRectI(g, img, r.left - e.left, r.top - e.top, l, ht, (il as i32 - sl) / 2, (ih as i32 - sh) / 2, sl, sh, UnitPixel, std::ptr::null(), 0, std::ptr::null_mut());
                    }
                    GdipDeleteGraphics(g); GdipDisposeImage(img);
                }
                GdiplusShutdown(jeton);
            }
        }
        SelectObject(m, a);
        let _ = DeleteDC(m); ReleaseDC(h, dc);
        b
    }
}
impl Bureau {
    fn lire(&mut self) {
        for o in self.objets.drain(..) { if o.icone != 0 { unsafe { let _ = DestroyIcon(HICON(o.icone as *mut _)); } } }
        let special = |nom: &str, c: &str| Objet { nom: nom.into(), ouvrir: c.into(), icone: {
            let t = large(c);
            let mut p = std::ptr::null_mut();
            unsafe { if SHParseDisplayName(ptr(&t), None, &mut p, 0, None).is_ok() { let i = coque::icone_pidl(p); windows::Win32::System::Com::CoTaskMemFree(Some(p as _)); i } else { 0 } }
        }, special: true };
        self.objets.push(special("Ce PC", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
        self.objets.push(special("Corbeille", "::{645FF040-5081-101B-9F08-00AA002F954E}"));
        let mut v: Vec<Objet> = vec![];
        for d in &self.dossiers {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                use std::os::windows::fs::MetadataExt;
                // 2 et 4 : cache ou systeme (desktop.ini).
                if e.metadata().is_ok_and(|m| m.file_attributes() & 6 != 0) { continue; }
                let p = e.path();
                let dossier = p.is_dir();
                let nom = match p.extension() { Some(x) if x.eq_ignore_ascii_case("lnk") || x.eq_ignore_ascii_case("url") => p.file_stem(), _ => p.file_name() }.unwrap_or_default().to_string_lossy().into_owned();
                v.push(Objet { nom, icone: coque::icone(&p, dossier, true, false), ouvrir: p, special: false });
            }
        }
        v.sort_by_key(|o| (!o.ouvrir.is_dir(), o.nom.to_lowercase()));
        self.objets.append(&mut v);
        self.choix = None;
    }
}
/// Place de chaque icone, en colonnes depuis la droite, dans l'ecran principal.
fn case(h: HWND, n: usize) -> RECT {
    let (e, v) = (etendue(), |v| ech(h, v));
    let mut t = RECT::default();
    unsafe { let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut t as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    let rangs = ((t.bottom - t.top - v(16)) / v(CASE.1)).max(1);
    cadre(t.right - e.left - v(8) - (n as i32 / rangs + 1) * v(CASE.0), t.top - e.top + v(8) + (n as i32 % rangs) * v(CASE.1), v(CASE.0), v(CASE.1))
}
fn ouvrir_objet(o: &Objet) {
    if o.special && o.nom == "Ce PC" { ouvrir_dossier(OsStr::new("")); }
    // La corbeille est un dossier virtuel : seul l'explorateur d'origine sait l'afficher, dans une simple fenetre.
    else if o.special { ouvrir("explorer.exe", "shell:RecycleBinFolder"); }
    else if o.ouvrir.is_dir() { ouvrir_dossier(o.ouvrir.as_os_str()); }
    else { ouvrir(&o.ouvrir, ""); }
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(b) = etat::<Bureau>(h) else { return DefWindowProcW(h, m, w, l) };
    let sous = |b: &Bureau| { let (x, y) = point(l); (0..b.objets.len()).find(|n| dans(&case(h, *n), x, y)) };
    match m {
        WM_PAINT => peindre(h, |t| {
            let s = CreateCompatibleDC(t.dc);
            let a = SelectObject(s, b.fond);
            let _ = BitBlt(t.dc, 0, 0, t.l, t.h, s, 0, 0, SRCCOPY);
            SelectObject(s, a); let _ = DeleteDC(s);
            let e = |v| ech(h, v);
            for (n, o) in b.objets.iter().enumerate() {
                let r = case(h, n);
                if b.choix == Some(n) { t.arrondi(RECT { left: r.left + e(2), right: r.right - e(2), ..r }, CHOISI, e(8)); }
                t.icone(o.icone, (r.left + r.right - e(40)) / 2, r.top + e(8), e(40));
                let z = RECT { left: r.left + e(4), top: r.top + e(52), right: r.right - e(4), bottom: r.bottom - e(6) };
                let f = DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS | DT_NOPREFIX;
                t.ecrire(&o.nom, RECT { left: z.left + 1, top: z.top + 1, right: z.right + 1, bottom: z.bottom + 1 }, COLORREF(0), e(12), false, f);
                t.ecrire(&o.nom, z, COLORREF(0xffffff), e(12), false, f);
            }
        }),
        WM_ERASEBKGND => return LRESULT(1),
        WM_WINDOWPOSCHANGING => { let p = &mut *(l.0 as *mut WINDOWPOS); p.hwndInsertAfter = HWND_BOTTOM; p.flags &= !SWP_NOZORDER; }
        WM_MOUSEACTIVATE => return LRESULT(MA_ACTIVATE as isize),
        WM_LBUTTONDOWN => { b.choix = sous(b); redessiner(h); }
        WM_LBUTTONDBLCLK => if let Some(n) = sous(b) { ouvrir_objet(&b.objets[n]); },
        WM_RBUTTONUP => {
            b.choix = sous(b); redessiner(h);
            match b.choix {
                Some(n) if b.objets[n].special => if b.objets[n].nom == "Corbeille" {
                    match menu(h, &["Ouvrir", "Vider la corbeille"]) { Some(0) => ouvrir_objet(&b.objets[n]), Some(1) => { let _ = SHEmptyRecycleBinW(h, None, 0); } _ => {} }
                } else if menu(h, &["Ouvrir"]).is_some() { ouvrir_objet(&b.objets[n]); },
                // Le menu natif charge du code tiers : dans un autre processus, il ne peut pas nous faire tomber.
                Some(n) => ouvrir_moi(&[OsStr::new("--menu"), b.objets[n].ouvrir.as_os_str()]),
                None => match menu(h, &["Ouvrir le dossier du bureau", "Nouveau dossier", "Actualiser", "", "Fond d’écran…", "Affichage…"]) {
                    Some(0) => ouvrir_dossier(b.dossiers[0].as_os_str()),
                    Some(1) => { crate::fichiers::nouveau_dossier(&b.dossiers[0]); }
                    Some(2) => { let _ = PostMessageW(h, CHANGE, WPARAM(0), LPARAM(0)); }
                    Some(4) => choisir_fond(h),
                    Some(5) => { ouvrir("desk.cpl", ""); }
                    _ => {}
                },
            }
        }
        WM_KEYDOWN => if let Some(n) = b.choix { if w.0 == 13 { ouvrir_objet(&b.objets[n]); } else if w.0 == 0x2e && !b.objets[n].special { coque::executer_a_cote(coque::Operation::Corbeille(vec![b.objets[n].ouvrir.clone()]), h, CHANGE); } },
        CHANGE => { b.lire(); redessiner(h); }
        WM_DISPLAYCHANGE => { let e = etendue(); let _ = SetWindowPos(h, HWND_BOTTOM, e.left, e.top, e.right - e.left, e.bottom - e.top, SWP_NOACTIVATE); refaire_fond(h, b); }
        WM_SETTINGCHANGE => if w.0 as u32 == SPI_SETDESKWALLPAPER.0 { refaire_fond(h, b); } else { redessiner(h); },
        WM_CLOSE => {}
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
/// Le fond d'ecran principal, attenue, pour d'autres vues. `force` va de 0 a 255.
pub fn peindre_fond(t: &Toile, force: u8) {
    unsafe {
        let Some(b) = FindWindowW(windows::core::w!("Progman"), None).ok().filter(|h| { let mut p = 0; GetWindowThreadProcessId(*h, Some(&mut p)); p == std::process::id() }).and_then(etat::<Bureau>) else { return };
        let (e, s) = (etendue(), CreateCompatibleDC(t.dc));
        let a = SelectObject(s, b.fond);
        let _ = GdiAlphaBlend(t.dc, 0, 0, t.l, t.h, s, -e.left, -e.top, t.l, t.h, BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: force, AlphaFormat: 0 });
        SelectObject(s, a); let _ = DeleteDC(s);
    }
}
fn refaire_fond(h: HWND, b: &mut Bureau) {
    unsafe { let _ = DeleteObject(b.fond); }
    b.fond = fond(h);
    redessiner(h);
}
fn choisir_fond(h: HWND) {
    use windows::Win32::System::Com::*;
    unsafe {
        let r: windows::core::Result<Vec<u16>> = (|| {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
            let f = [Common::COMDLG_FILTERSPEC { pszName: windows::core::w!("Images"), pszSpec: windows::core::w!("*.jpg;*.jpeg;*.png;*.bmp") }];
            d.SetFileTypes(&f)?;
            d.Show(h)?;
            let p = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let s = large(p.to_string().unwrap_or_default());
            CoTaskMemFree(Some(p.0 as _));
            Ok(s)
        })();
        if let Ok(mut c) = r { let _ = SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(c.as_mut_ptr() as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE); }
    }
}
pub fn creer_bureau() -> HWND {
    let dossiers: Vec<PathBuf> = [&FOLDERID_Desktop, &FOLDERID_PublicDesktop].into_iter().filter_map(coque::dossier_connu).collect();
    let h = creer(Forme { classe: "Progman", titre: "Program Manager", ex: WS_EX_TOOLWINDOW, style: WS_POPUP | WS_CLIPCHILDREN, cadre: etendue(), double_clic: true }, procedure, Bureau { fond: HBITMAP::default(), objets: vec![], choix: None, dossiers: dossiers.clone() });
    let b = etat::<Bureau>(h).unwrap();
    if b.dossiers.is_empty() { b.dossiers.push(PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())); }
    b.fond = fond(h);
    b.lire();
    unsafe {
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        // Fonction non documentee : elle designe le bureau officiel de la session.
        use windows::Win32::System::LibraryLoader::*;
        if let Ok(u) = GetModuleHandleW(windows::core::w!("user32.dll")) {
            if let Some(f) = GetProcAddress(u, windows::core::s!("SetShellWindow")) { let f: unsafe extern "system" fn(HWND) -> BOOL = std::mem::transmute(f); let _ = f(h); }
        }
    }
    for d in dossiers { coque::surveiller(d, h, CHANGE, 0, || true); }
    h
}
