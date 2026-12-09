//! Manual imposition: place pages from a document onto one sheet at chosen positions, scales and
//! angles, the way Quite Imposing's Manual Imposition does.
//!
//! The sheet keeps its own contents; each placed page becomes a Form XObject drawn on top with a
//! `cm` matrix, so the artwork stays vector and nothing is rasterised.

use pdfcraft_cos::{Dict, Document, Object, Stream};

use crate::OrganizeError;

/// One page placed on the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The source page, 0-based.
    pub page: usize,
    /// Where the page's lower-left corner goes on the sheet, in points.
    pub at: (f64, f64),
    /// How much the page is scaled before placing, 1.0 being its own size.
    pub scale: f64,
    /// How far the page is turned anticlockwise, in degrees.
    pub rotation: f64,
}

impl Placement {
    /// The page at `at`, at its own size and upright.
    #[must_use]
    pub fn new(page: usize, at: (f64, f64)) -> Self {
        Self { page, at, scale: 1.0, rotation: 0.0 }
    }
}

/// What [`impose_pages`] did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImposeReport {
    /// The sheet page, 0-based.
    pub sheet: usize,
    /// How many pages were placed on it.
    pub placed: usize,
}

/// Place each of `placements` on the sheet page `sheet`, in order.
///
/// # Errors
///
/// A sheet or source page that does not exist; no placements; a scale that is not finite and
/// positive; a position that is not finite.
pub fn impose_pages(doc: &mut Document, sheet: usize, placements: &[Placement]) -> Result<ImposeReport, OrganizeError> {
    if placements.is_empty() {
        return Err(OrganizeError::Invalid("place at least one page".into()));
    }
    let all = crate::walk(doc)?;
    crate::check(&[sheet], all.len())?;
    for placement in placements {
        if placement.page >= all.len() {
            return Err(OrganizeError::NoSuchPage(placement.page));
        }
        if !(placement.scale.is_finite() && placement.scale > 0.0) {
            return Err(OrganizeError::Invalid("the scale must be a positive amount".into()));
        }
        if !(placement.at.0.is_finite() && placement.at.1.is_finite() && placement.rotation.is_finite()) {
            return Err(OrganizeError::Invalid("the position and the rotation must be finite".into()));
        }
    }
    let source = doc.clone();
    let (sheet_form, _) = crate::page_as_form(doc, &source, sheet)?;
    let mut body = format!("q 1 0 0 1 0 0 cm /R{} Do Q\n", sheet_form.num);
    let mut xobjects = Dict::new();
    xobjects.set(format!("R{}", sheet_form.num).into_bytes(), Object::Ref(sheet_form));
    for placement in placements {
        let (form, _) = crate::page_as_form(doc, &source, placement.page)?;
        let (sin, cos) = placement.rotation.to_radians().sin_cos();
        let (a, b, c, d) = (placement.scale * cos, placement.scale * sin, -placement.scale * sin, placement.scale * cos);
        body.push_str(&format!(
            "q {} {} {} {} {} {} cm /R{} Do Q\n",
            crate::resize::num(a),
            crate::resize::num(b),
            crate::resize::num(c),
            crate::resize::num(d),
            crate::resize::num(placement.at.0),
            crate::resize::num(placement.at.1),
            form.num
        ));
        xobjects.set(format!("R{}", form.num).into_bytes(), Object::Ref(form));
    }
    let mut resources = Dict::new();
    resources.set(b"XObject".to_vec(), Object::Dict(xobjects));
    let stream = doc.add(Object::Stream(Stream::flate(Dict::new(), body.as_bytes())));
    let (obj, _) = all[sheet].clone();
    doc.update_dict(obj, |d| {
        d.set(b"Contents".to_vec(), Object::Ref(stream));
        d.set(b"Resources".to_vec(), Object::Dict(resources));
    })?;
    Ok(ImposeReport { sheet, placed: placements.len() })
}
