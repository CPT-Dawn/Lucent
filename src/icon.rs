//! Loads a Notification's [`Image`] into a Cairo surface at the Theme's icon
//! size: PNG through Cairo, SVG through `resvg`, names through the
//! freedesktop icon theme (`linicon`).
//!
//! An image is loaded once, when its Popup opens or its image changes, and the
//! surface lives only as long as that Popup. On a scaled monitor it holds
//! more pixels than the icon size, with a Cairo device scale saying so:
//! drawn at the icon size, it then fills every device pixel. Anything that cannot be loaded
//! is logged at debug level and the Popup is shown without an icon.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use cairo::{Context, Filter, Format, ImageSurface, SurfacePattern};
use resvg::{tiny_skia, usvg};

use crate::image::{Image, Pixels};
use crate::{debug, xdg};

/// Image files larger than this are not read at all.
const MAX_FILE_BYTES: u64 = 16 << 20;

/// PNGs with a longer side than this are not decoded: a small file can
/// declare a huge image, and decoding allocates all of it at once.
const MAX_PNG_SIDE: u32 = 4096;

/// The largest icon size honoured, in pixels; a bigger one is cut to it.
pub const MAX_SIZE: u32 = 1024;

/// The fallback theme every icon theme inherits from.
const HICOLOR: &str = "hicolor";

/// Loads images at one icon size from one icon theme.
#[derive(Debug, Clone)]
pub struct Icons {
    size: u32,
    /// Device pixels per icon pixel.
    scale: f64,
    theme: String,
    /// `$XDG_DATA_HOME/icons`, where the user's own icon themes live;
    /// `linicon` searches only `~/.icons` and `$XDG_DATA_DIRS` itself.
    search_paths: Vec<String>,
}

impl Icons {
    /// Loads at `size` pixels from `theme`; an empty `theme` means the GTK
    /// icon theme, else `hicolor`.
    pub fn new(size: u32, theme: &str) -> Self {
        let theme = if theme.is_empty() {
            // Read once per process: every Popup asks.
            static SYSTEM: OnceLock<String> = OnceLock::new();
            SYSTEM
                .get_or_init(|| gtk_icon_theme().unwrap_or_else(|| HICOLOR.to_owned()))
                .clone()
        } else {
            theme.to_owned()
        };
        let search_paths = xdg::data_home()
            .map(|data| data.join("icons").to_string_lossy().into_owned())
            .into_iter()
            .collect();
        Self {
            size: size.clamp(1, MAX_SIZE),
            scale: 1.0,
            theme,
            search_paths,
        }
    }

    /// Loads for a monitor at `scale` (1.0 unless set), in device pixels per
    /// surface pixel.
    pub fn with_scale(mut self, scale: f64) -> Self {
        if scale.is_finite() && (0.1..=10.0).contains(&scale) {
            self.scale = scale;
        }
        self
    }

    /// The longest side, in device pixels.
    fn device_size(&self) -> u32 {
        (f64::from(self.size) * self.scale).round().max(1.0) as u32
    }

    /// Whether the icon theme, or its fallbacks, has an icon called `name`.
    pub fn has(&self, name: &str) -> bool {
        self.lookup(name).is_some()
    }

    /// The image scaled so its longest side is the icon size, or `None` if
    /// it cannot be found or read.
    pub fn load(&self, image: &Image) -> Option<ImageSurface> {
        let loaded = match image {
            Image::Pixels(pixels) => self.load_pixels(pixels),
            Image::File(path) => self.load_file(path),
            Image::Icon(name) => self
                .lookup(name)
                .ok_or_else(|| format!("no icon named {name:?} in {:?}", self.theme))
                .and_then(|path| self.load_file(&path)),
        };
        loaded
            .inspect_err(|e| debug!("showing the popup without an icon: {e}"))
            .ok()
    }

    /// The icon file for `name`: the best match at the icon size, else the
    /// closest any size, else one in `/usr/share/pixmaps`.
    fn lookup(&self, name: &str) -> Option<PathBuf> {
        let search = || {
            let icons = linicon::lookup_icon(name)
                .from_theme(&self.theme)
                .with_scale(1);
            match icons.with_search_paths(&self.search_paths) {
                Ok(icons) => icons,
                // Only fails with path expansion, which is not enabled.
                Err(_) => linicon::lookup_icon(name).from_theme(&self.theme),
            }
        };
        let usable = |icon: &linicon::IconPath| icon.icon_type != linicon::IconType::XMP;
        let size = u16::try_from(self.device_size()).unwrap_or(u16::MAX);
        if let Some(icon) = search().with_size(size).filter_map(Result::ok).find(usable) {
            return Some(icon.path);
        }
        // Prefer a vector, then the smallest bitmap at least as big as the
        // icon, then the biggest one there is.
        let rank = |icon: &linicon::IconPath| {
            let svg = icon.icon_type == linicon::IconType::SVG;
            let big_enough = icon.max_size >= size;
            let closeness = if big_enough {
                u16::MAX - icon.max_size
            } else {
                icon.max_size
            };
            (svg, big_enough, closeness)
        };
        let any_size = search()
            .filter_map(Result::ok)
            .filter(usable)
            .max_by_key(rank)
            .map(|icon| icon.path);
        any_size.or_else(|| {
            ["png", "svg"]
                .iter()
                .map(|ext| Path::new("/usr/share/pixmaps").join(format!("{name}.{ext}")))
                .find(|path| path.is_file())
        })
    }

    fn load_pixels(&self, pixels: &Pixels) -> Result<ImageSurface, String> {
        let (w, h) = (pixels.width() as i32, pixels.height() as i32);
        let mut surface = ImageSurface::create(Format::ARgb32, w, h).map_err(|e| e.to_string())?;
        let stride = surface.stride() as usize;
        {
            let mut data = surface.data().map_err(|e| e.to_string())?;
            let row = w as usize * 4;
            for (y, src) in pixels.data().chunks_exact(row).enumerate() {
                data[y * stride..y * stride + row].copy_from_slice(src);
            }
        }
        self.fit(&surface)
    }

    fn load_file(&self, path: &Path) -> Result<ImageSurface, String> {
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let meta = std::fs::metadata(path).map_err(|e| fail(&e))?;
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            return Err(fail(&"not a regular file of a sensible size"));
        }
        let bytes = std::fs::read(path).map_err(|e| fail(&e))?;
        if bytes.starts_with(b"\x89PNG") {
            if !png_size_ok(&bytes) {
                return Err(fail(&format!("larger than {MAX_PNG_SIDE} px a side")));
            }
            let png =
                ImageSurface::create_from_png(&mut Cursor::new(bytes)).map_err(|e| fail(&e))?;
            self.fit(&png)
        } else if is_svg(path, &bytes) {
            self.load_svg(&bytes).map_err(|e| fail(&e))
        } else {
            Err(fail(&"only PNG and SVG images are supported"))
        }
    }

    fn load_svg(&self, bytes: &[u8]) -> Result<ImageSurface, String> {
        // usvg's default resolver reads every `<image href>` path it is given,
        // with no size or file-type check: `/dev/zero` or a FIFO would hang
        // the daemon. Referenced files are never loaded; inline data still is.
        let resolvers = usvg::Resolvers {
            image_href: usvg::ImageHrefResolver {
                resolve_string: Box::new(|_, _, _| None),
                ..Default::default()
            },
            ..Default::default()
        };
        let tree = usvg::Tree::from_data(bytes, &usvg::Options::default(), &resolvers)
            .map_err(|e| e.to_string())?;
        let svg = tree.size();
        let (w, h) = self.device(self.fitted(svg.width() as f64, svg.height() as f64));
        let mut pixmap = tiny_skia::Pixmap::new(w as u32, h as u32).ok_or("empty SVG")?;
        let transform =
            tiny_skia::Transform::from_scale(w as f32 / svg.width(), h as f32 / svg.height());
        resvg::render(&tree, transform, &mut pixmap.as_mut());

        // tiny-skia gives premultiplied RGBA bytes; Cairo wants premultiplied
        // native-endian ARGB words.
        let mut surface = ImageSurface::create(Format::ARgb32, w, h).map_err(|e| e.to_string())?;
        let stride = surface.stride() as usize;
        {
            let mut data = surface.data().map_err(|e| e.to_string())?;
            for (i, p) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (i % w as usize, i / w as usize);
                let argb = u32::from(p[3]) << 24
                    | u32::from(p[0]) << 16
                    | u32::from(p[1]) << 8
                    | u32::from(p[2]);
                data[y * stride + x * 4..][..4].copy_from_slice(&argb.to_ne_bytes());
            }
        }
        let logical = self.fitted(svg.width() as f64, svg.height() as f64);
        set_scale(&surface, logical);
        Ok(surface)
    }

    /// `logical`, an icon-pixel size from [`Self::fitted`], in device pixels.
    fn device(&self, (w, h): (i32, i32)) -> (i32, i32) {
        let side = |v: i32| ((f64::from(v) * self.scale).round() as i32).max(1);
        (side(w), side(h))
    }

    /// The size an image of `w`x`h` is drawn at: its longest side is the
    /// icon size, and neither side is below one pixel.
    fn fitted(&self, w: f64, h: f64) -> (i32, i32) {
        let size = self.size as f64;
        let scale = size / w.max(h).max(f64::MIN_POSITIVE);
        let side = |v: f64| ((v * scale).round() as i32).clamp(1, self.size as i32);
        (side(w), side(h))
    }

    /// `src` scaled once to the icon size, smoothly in both directions.
    fn fit(&self, src: &ImageSurface) -> Result<ImageSurface, String> {
        let (sw, sh) = (src.width() as f64, src.height() as f64);
        let logical = self.fitted(sw, sh);
        let (w, h) = self.device(logical);
        let out = ImageSurface::create(Format::ARgb32, w, h).map_err(|e| e.to_string())?;
        let cr = Context::new(&out).map_err(|e| e.to_string())?;
        cr.scale(w as f64 / sw, h as f64 / sh);
        let pattern = SurfacePattern::create(src);
        pattern.set_filter(Filter::Good);
        cr.set_source(&pattern).map_err(|e| e.to_string())?;
        cr.paint().map_err(|e| e.to_string())?;
        drop(cr);
        set_scale(&out, logical);
        Ok(out)
    }
}

/// Gives `surface` the device scale that makes it `logical` icon pixels
/// in size, whatever it holds in device pixels.
fn set_scale(surface: &ImageSurface, (w, h): (i32, i32)) {
    surface.set_device_scale(
        f64::from(surface.width()) / f64::from(w.max(1)),
        f64::from(surface.height()) / f64::from(h.max(1)),
    );
}

/// An icon's size in surface pixels: its pixels divided by its device
/// scale, which [`Icons`] sets on every surface it loads.
pub fn extent(icon: &ImageSurface) -> (f64, f64) {
    let (sx, sy) = icon.device_scale();
    (
        f64::from(icon.width()) / sx.max(f64::MIN_POSITIVE),
        f64::from(icon.height()) / sy.max(f64::MIN_POSITIVE),
    )
}

/// Whether the PNG in `bytes` declares, in its `IHDR` chunk, a size
/// [`MAX_PNG_SIDE`] allows. A header too short to say is left to Cairo,
/// which rejects it.
fn png_size_ok(bytes: &[u8]) -> bool {
    let side = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    // Signature (8), chunk length (4), "IHDR" (4), then width and height.
    match (side(16), side(20)) {
        (Some(w), Some(h)) => w <= MAX_PNG_SIDE && h <= MAX_PNG_SIDE,
        _ => true,
    }
}

fn is_svg(path: &Path, bytes: &[u8]) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ext.eq_ignore_ascii_case("svg") || bytes.trim_ascii_start().starts_with(b"<")
}

/// `gtk-icon-theme-name` from `$XDG_CONFIG_HOME/gtk-3.0/settings.ini`.
fn gtk_icon_theme() -> Option<String> {
    let config = xdg::config_home()?;
    let text = std::fs::read_to_string(config.join("gtk-3.0/settings.ini")).ok()?;
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "gtk-icon-theme-name")
            .then(|| value.trim().trim_matches('"').to_owned())
            .filter(|v| !v.is_empty())
    })
}
