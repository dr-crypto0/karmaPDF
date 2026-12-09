//! Adjust page sizes: scale, pad or crop pages to a target page size, with the "anamorphic"
//! (independent width/height), "proportional" (one scale, white space to fill) and "no scale"
//! (crop or add space only) modes of Quite Imposing's Adjust Page sizes.
//!
//! The page keeps its artwork as vectors: the existing page is turned into a Form XObject whose
//! matrix maps the crop box onto (0, 0)–(w, h) upright, and the new page content draws that form
//! with one `cm` operator. Annotations are not transformed (Quite Imposing loses links and
//! bookmarks in most of its functions too); document outlines that point at pages stay valid
//! because the page objects themselves are kept.

use pdfcraft_cos::{Dict, Document, Object, Stream};

use crate::{OrganizeError, check, walk};

/// How a page is fitted into the target size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeMode {
    /// Scale width and height independently, filling the target.
    Anamorphic,
    /// Scale both by one factor, adding white space where the shapes differ.
    Proportional,
    /// Do not scale: add white space or crop the page.
    NoScale,
}

/// Rotate a page by 90° when that brings its shape closer to the target's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeRotation {
    /// Never rotate.
    Never,
    /// Rotate clockwise when it fits better.
    Clockwise,
    /// Rotate counter-clockwise when it fits better.
    CounterClockwise,
}

/// What [`resize_pages`] does to each page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResizeOptions {
    /// Target width in points.
    pub width: f64,
    /// Target height in points.
    pub height: f64,
    /// How to fit the artwork.
    pub mode: ResizeMode,
    /// Whether a 90° rotation may be used.
    pub rotation: ResizeRotation,
    /// Allow scaling up (pages may end up over the target).
    pub enlarge: bool,
    /// Allow scaling down (pages may end up under the target).
    pub shrink: bool,
    /// Only check the sizes: change nothing and report the pages that are not the target size.
    pub verify: bool,
    /// Scale every page to this percentage of its own size, instead of to a target size
    /// (Quite Imposing's "Fixed percentage scale"); the width and height are then ignored.
    pub percent: Option<f64>,
}

impl ResizeOptions {
    /// The defaults of the dialog: anamorphic, no rotation, scaling allowed both ways.
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            width,
            height,
            mode: ResizeMode::Anamorphic,
            rotation: ResizeRotation::Never,
            enlarge: true,
            shrink: true,
            verify: false,
            percent: None,
        }
    }
}

/// What happened to one page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResizeReport {
    /// 0-based page index.
    pub page: usize,
    /// The page's displayed size before.
    pub from: (f64, f64),
    /// The page's size after (the target, unless scaling was limited).
    pub to: (f64, f64),
    /// Whether the page was turned to fit.
    pub rotated: bool,
    /// The scale applied to width and height.
    pub scale: (f64, f64),
    /// Whether a `no scale` mode cropped or padded the page.
    pub cropped: bool,
}

/// The page's displayed size (points, after `/UserUnit` and `/Rotate`).
pub(crate) fn displayed_size(doc: &Document, page: &pdfcraft_model::Page) -> (f64, f64) {
    page.display_size(doc)
}

/// The matrix drawing a `w` × `h` upright form into a target of `W` × `H`, rotated by `rotation`
/// first when it is 90 or −90. Returns the six `cm` operands and the extent drawn.
fn placement(w: f64, h: f64, sx: f64, sy: f64, target: (f64, f64), rotation: i64) -> ([f64; 6], (f64, f64)) {
    let (tw, th) = target;
    let (bw, bh) = if rotation == 90 || rotation == -90 { (h * sx, w * sy) } else { (w * sx, h * sy) };
    let (tx, ty) = ((tw - bw) / 2.0, (th - bh) / 2.0);
    match rotation {
        90 => ([0.0, -sy, sx, 0.0, tx, ty + sy * w], (bw, bh)),
        -90 => ([0.0, sy, -sx, 0.0, tx + sx * h, ty], (bw, bh)),
        _ => ([sx, 0.0, 0.0, sy, tx, ty], (bw, bh)),
    }
}

/// How much the shape of `(w, h)` differs from `(tw, th)`, in log-ratio terms (0 matches).
fn shape_distance(w: f64, h: f64, target: (f64, f64)) -> f64 {
    ((w / h) / (target.0 / target.1)).ln().abs()
}

/// The target size one page goes to: a fixed size, or the page's own size at the percentage.
fn target_size(w: f64, h: f64, options: &ResizeOptions) -> (f64, f64) {
    match options.percent {
        Some(percent) => (w * percent / 100.0, h * percent / 100.0),
        None => (options.width, options.height),
    }
}

/// Fit one page's size, without touching the document.
fn plan(w: f64, h: f64, target: (f64, f64), options: &ResizeOptions) -> (f64, f64, (f64, f64), bool) {
    let mut w = w;
    let mut h = h;
    let mut rotated = false;
    if options.rotation != ResizeRotation::Never && shape_distance(h, w, target) + 1e-9 < shape_distance(w, h, target) {
        std::mem::swap(&mut w, &mut h);
        rotated = true;
    }
    let (mut sx, mut sy) = match options.mode {
        ResizeMode::Anamorphic => (target.0 / w, target.1 / h),
        ResizeMode::Proportional => {
            let s = (target.0 / w).min(target.1 / h);
            (s, s)
        }
        ResizeMode::NoScale => (1.0, 1.0),
    };
    if !options.enlarge {
        sx = sx.min(1.0);
        sy = sy.min(1.0);
    }
    if !options.shrink {
        sx = sx.max(1.0);
        sy = sy.max(1.0);
    }
    (sx, sy, (w, h), rotated)
}

/// Resize `pages` to `options.width` × `options.height`.
///
/// Each page's `/MediaBox` and `/CropBox` become the target, `/Rotate` becomes 0 and the artwork
/// is placed with one transformation matrix, so everything stays vector. With
/// [`ResizeOptions::verify`] nothing changes: the pages whose size is not the target are reported
/// as an error.
///
/// # Errors
///
/// A target without a positive, finite size; a page index that does not exist; and, in verify
/// mode, any page that is not the target size. The operation is not transactional: an error can
/// leave `doc` partly modified (callers keep a working clone, as for other edits).
pub fn resize_pages(doc: &mut Document, pages: &[usize], options: &ResizeOptions) -> Result<Vec<ResizeReport>, OrganizeError> {
    if let Some(percent) = options.percent {
        if !(percent.is_finite() && percent > 0.0) {
            return Err(OrganizeError::Invalid("the percentage must be positive".into()));
        }
    } else if !(options.width.is_finite() && options.height.is_finite() && options.width > 0.0 && options.height > 0.0) {
        return Err(OrganizeError::Invalid("the target page size must be positive".into()));
    }
    let all = walk(doc)?;
    check(pages, all.len())?;
    // Forms are made from the document as it was: the page being resized must not be read after
    // its content was replaced.
    let source = doc.clone();
    let mut reports = Vec::with_capacity(pages.len());
    let mut wrong = Vec::new();
    for &index in pages {
        let (obj, attrs) = all[index].clone();
        let page = pdfcraft_model::Page { obj, dict: attrs };
        let (w, h) = displayed_size(&source, &page);
        let target = target_size(w, h, options);
        let (sx, sy, (bw, bh), rotated) = plan(w, h, target, options);
        let extent = if rotated { (bh * sx, bw * sy) } else { (bw * sx, bh * sy) };
        let report = ResizeReport {
            page: index,
            from: (w, h),
            to: extent,
            rotated,
            scale: (sx, sy),
            cropped: options.mode == ResizeMode::NoScale && extent != target,
        };
        reports.push(report);
        if options.verify {
            let same = (w - target.0).abs() < 0.01 && (h - target.1).abs() < 0.01;
            if !same {
                wrong.push(index + 1);
            }
            continue;
        }
        let (form, (fw, fh)) = crate::page_as_form(doc, &source, index)?;
        let rotation = if rotated {
            match options.rotation {
                ResizeRotation::CounterClockwise => -90,
                _ => 90,
            }
        } else {
            0
        };
        let (m, drawn) = placement(fw, fh, sx, sy, target, rotation);
        let mut body =
            format!("q {} {} {} {} {} {} cm /R{} Do Q", num(m[0]), num(m[1]), num(m[2]), num(m[3]), num(m[4]), num(m[5]), form.num).into_bytes();
        if drawn.0 <= 0.0 || drawn.1 <= 0.0 {
            body = b"q Q".to_vec();
        }
        let stream = doc.add(Object::Stream(Stream::flate(Dict::new(), &body)));
        let box_ = Object::Array(vec![Object::Real(0.0), Object::Real(0.0), Object::Real(target.0), Object::Real(target.1)]);
        doc.update_dict(obj, |d| {
            d.set(b"Contents".to_vec(), Object::Ref(stream));
            d.set(b"MediaBox".to_vec(), box_.clone());
            d.set(b"CropBox".to_vec(), box_.clone());
            d.remove(b"TrimBox");
            d.remove(b"BleedBox");
            d.remove(b"ArtBox");
            d.set(b"Rotate".to_vec(), Object::Int(0));
            d.set(b"Resources".to_vec(), Object::Dict(crate::form_resources(form)));
        })?;
    }
    if options.verify && !wrong.is_empty() {
        return Err(OrganizeError::Invalid(format!("pages {} are not the target size", join_numbers(&wrong))));
    }
    Ok(reports)
}

/// A number written without an exponent and without trailing zeros, so the `cm` operand is a plain
/// real like the ones producers write.
pub(crate) fn num(v: f64) -> String {
    let mut s = format!("{v:.4}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into()
    }
    s
}

/// `1, 3, 4` from `[1, 3, 4]`.
fn join_numbers(pages: &[usize]) -> String {
    pages.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
}
