//! Trim and shift: crop space from a page edge, add space beyond it, put every page on one size,
//! and move the contents — the free counterpart of Quite Imposing's Trim And Shift.
//!
//! Unlike setting a page box, which only changes what a viewer shows, this redraws the page: the
//! contents become a Form XObject placed on a sheet of the new size, so a trim cannot uncover what
//! the old crop hid (Quite Imposing's "improved" mode) and a shift moves the artwork, not just the
//! origin. Annotations and form fields are not moved with the page, as in that mode.

use pdfcraft_cos::{Dict, Document, Object, Stream};

use crate::{OrganizeError, check, walk};

/// Which edge a trim or an addition touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimEdge {
    Left,
    Right,
    Top,
    Bottom,
}

/// What happens to each page's size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Trim {
    /// Keep the page's size.
    #[default]
    None,
    /// Crop `amount` off one edge.
    FromEdge(TrimEdge, f64),
    /// Extend one edge by `amount`; the new area is empty.
    Around(TrimEdge, f64),
    /// Put the page, centred, on a sheet of this size, cutting off what does not fit.
    SameSize(f64, f64),
}

/// The choices of one trim-and-shift run.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrimShiftOptions {
    /// What happens to the page's size.
    pub trim: Trim,
    /// How far the contents move, in points: right and up are positive.
    pub shift: (f64, f64),
}

impl TrimShiftOptions {
    /// Shift the contents and leave the size alone, as binding allowances usually need.
    pub fn shifted(dx: f64, dy: f64) -> Self {
        Self { trim: Trim::None, shift: (dx, dy) }
    }
}

/// What one page became.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrimShiftReport {
    /// The page, from 0.
    pub page: usize,
    /// The page's displayed size before, in points.
    pub from: (f64, f64),
    /// The sheet's size after, in points.
    pub sheet: (f64, f64),
}

/// Apply `options` to each of `pages`.
///
/// # Errors
///
/// A page index that does not exist; a trim or addition that is not a finite positive amount; a
/// page that would be left without a positive, finite size.
pub fn trim_shift_pages(doc: &mut Document, pages: &[usize], options: &TrimShiftOptions) -> Result<Vec<TrimShiftReport>, OrganizeError> {
    match options.trim {
        Trim::FromEdge(_, amount) | Trim::Around(_, amount) => {
            if !(amount.is_finite() && amount > 0.0) {
                return Err(OrganizeError::Invalid("the trim or the added space must be a positive amount".into()));
            }
        }
        Trim::SameSize(w, h) => {
            if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
                return Err(OrganizeError::Invalid("the page size must be positive".into()));
            }
        }
        Trim::None => {}
    }
    if !(options.shift.0.is_finite() && options.shift.1.is_finite()) {
        return Err(OrganizeError::Invalid("the shift must be a finite amount".into()));
    }
    let all = walk(doc)?;
    check(pages, all.len())?;
    let source = doc.clone();
    let mut reports = Vec::with_capacity(pages.len());
    for &index in pages {
        let (obj, attrs) = all[index].clone();
        let page = pdfcraft_model::Page { obj, dict: attrs };
        let (w, h) = crate::resize::displayed_size(&source, &page);
        let (x0, y0, x1, y1) = box_of(w, h, options.trim)?;
        let sheet = (x1 - x0, y1 - y0);
        let (form, _) = crate::page_as_form(doc, &source, index)?;
        let x = options.shift.0 - x0;
        let y = options.shift.1 - y0;
        let body = format!("q 1 0 0 1 {} {} cm /R{} Do Q", crate::resize::num(x), crate::resize::num(y), form.num);
        let stream = doc.add(Object::Stream(Stream::flate(Dict::new(), body.as_bytes())));
        let rect = Object::Array(vec![Object::Real(0.0), Object::Real(0.0), Object::Real(sheet.0), Object::Real(sheet.1)]);
        doc.update_dict(obj, |d| {
            d.set(b"Contents".to_vec(), Object::Ref(stream));
            d.set(b"MediaBox".to_vec(), rect.clone());
            d.set(b"CropBox".to_vec(), rect.clone());
            d.remove(b"TrimBox");
            d.remove(b"BleedBox");
            d.remove(b"ArtBox");
            d.set(b"Rotate".to_vec(), Object::Int(0));
            d.set(b"Resources".to_vec(), Object::Dict(crate::form_resources(form)));
        })?;
        reports.push(TrimShiftReport { page: index, from: (w, h), sheet });
    }
    Ok(reports)
}

/// The page box the contents are drawn into, `[x0, y0, x1, y1]`, in the page's own coordinates.
fn box_of(w: f64, h: f64, trim: Trim) -> Result<(f64, f64, f64, f64), OrganizeError> {
    let (mut x0, mut y0, mut x1, mut y1) = (0.0, 0.0, w, h);
    match trim {
        Trim::None => {}
        Trim::FromEdge(edge, amount) => match edge {
            TrimEdge::Left => x0 += amount,
            TrimEdge::Right => x1 -= amount,
            TrimEdge::Top => y1 -= amount,
            TrimEdge::Bottom => y0 += amount,
        },
        Trim::Around(edge, amount) => match edge {
            TrimEdge::Left => x0 -= amount,
            TrimEdge::Right => x1 += amount,
            TrimEdge::Top => y1 += amount,
            TrimEdge::Bottom => y0 -= amount,
        },
        Trim::SameSize(sw, sh) => {
            x0 = (w - sw) / 2.0;
            y0 = (h - sh) / 2.0;
            x1 = x0 + sw;
            y1 = y0 + sh;
        }
    }
    if !(x1 - x0 > 0.0 && y1 - y0 > 0.0 && (x1 - x0).is_finite() && (y1 - y0).is_finite()) {
        return Err(OrganizeError::Invalid("the trim leaves the page without a size".into()));
    }
    Ok((x0, y0, x1, y1))
}
