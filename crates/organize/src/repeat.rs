//! Step and repeat: fill a sheet with copies of one page at its own size.
//!
//! Quite Imposing's Step and repeat takes a page and lays copies of it over a sheet of paper
//! ("3 across and 2 down"), for printing a label or a card many times on one sheet. The copies
//! are placed at 100%: nothing is scaled, and the sheet is either the size the dialog names or
//! cropped to the copies and their margin. Like [`resize_pages`](crate::resize_pages), the page
//! becomes a Form XObject drawn many times, so the copies stay vector.

use pdfcraft_cos::{Dict, Document, Object, Stream};

use crate::{OrganizeError, check, walk};

/// What [`repeat_pages`] puts on each sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RepeatOptions {
    /// Sheet width and height in points, when the sheet is not cropped to the copies.
    pub sheet: (f64, f64),
    /// Copies across the sheet.
    pub columns: usize,
    /// Copies down the sheet.
    pub rows: usize,
    /// Space between copies, across and down, in points.
    pub gap: (f64, f64),
    /// Space around the copies, in points.
    pub margin: f64,
    /// Centre the copies on the sheet; otherwise they are placed from the top left corner.
    pub center: bool,
    /// Crop the sheet to the copies and their margin instead of using [`sheet`](Self::sheet).
    pub crop: bool,
    /// Draw cut marks at the corners of the copies.
    pub marks: bool,
}

impl RepeatOptions {
    /// The defaults of the dialog: two columns and rows on an A4 sheet, a 10 pt gap and margin, centred.
    pub fn new(columns: usize, rows: usize) -> Self {
        Self { sheet: (595.276, 841.89), columns, rows, gap: (10.0, 10.0), margin: 10.0, center: true, crop: false, marks: false }
    }
}

/// What one sheet holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RepeatReport {
    /// The source page, from 0.
    pub page: usize,
    /// Copies of it on its sheet.
    pub copies: usize,
    /// The source page's displayed size in points.
    pub from: (f64, f64),
    /// The sheet's size in points.
    pub sheet: (f64, f64),
}

/// Replace each page of `pages` with a sheet of copies of it, as `options` describes.
///
/// # Errors
///
/// No copies; a sheet without a positive, finite size; a page index that does not exist.
pub fn repeat_pages(doc: &mut Document, pages: &[usize], options: &RepeatOptions) -> Result<Vec<RepeatReport>, OrganizeError> {
    if options.columns == 0 || options.rows == 0 {
        return Err(OrganizeError::Invalid("a sheet needs at least one copy".into()));
    }
    let sheet = options.sheet;
    if !options.crop && !(sheet.0.is_finite() && sheet.1.is_finite() && sheet.0 > 0.0 && sheet.1 > 0.0) {
        return Err(OrganizeError::Invalid("the sheet size must be positive".into()));
    }
    if !(options.margin.is_finite() && options.margin >= 0.0 && options.gap.0.is_finite() && options.gap.1.is_finite()) {
        return Err(OrganizeError::Invalid("the margin and the gap must be zero or more".into()));
    }
    let all = walk(doc)?;
    check(pages, all.len())?;
    // As in resize: the forms come from the document as it was before the first sheet replaced a page.
    let source = doc.clone();
    let mut reports = Vec::with_capacity(pages.len());
    for &index in pages {
        let (obj, attrs) = all[index].clone();
        let page = pdfcraft_model::Page { obj, dict: attrs };
        let (w, h) = crate::resize::displayed_size(&source, &page);
        let block = (
            w * options.columns as f64 + options.gap.0 * (options.columns - 1) as f64,
            h * options.rows as f64 + options.gap.1 * (options.rows - 1) as f64,
        );
        let size = if options.crop { (block.0 + 2.0 * options.margin, block.1 + 2.0 * options.margin) } else { sheet };
        let (form, _) = crate::page_as_form(doc, &source, index)?;
        // A block larger than the sheet starts at its top left corner rather than off it.
        let spare = ((size.0 - block.0) / 2.0).max(0.0);
        let spare_y = ((size.1 - block.1) / 2.0).max(0.0);
        let (mx, my) = if options.center { (spare, spare_y) } else { (options.margin.min(spare), options.margin.min(spare_y)) };
        let mut body = String::new();
        for row in 0..options.rows {
            for column in 0..options.columns {
                let x = mx + column as f64 * (w + options.gap.0);
                let y = size.1 - my - (row + 1) as f64 * h - row as f64 * options.gap.1;
                body.push_str(&format!("q 1 0 0 1 {} {} cm /R{} Do Q\n", crate::resize::num(x), crate::resize::num(y), form.num));
            }
        }
        if options.marks {
            body.push_str(&cut_marks(size, block, (mx, my), w, h, options));
        }
        let stream = doc.add(Object::Stream(Stream::flate(Dict::new(), body.as_bytes())));
        let box_ = Object::Array(vec![Object::Real(0.0), Object::Real(0.0), Object::Real(size.0), Object::Real(size.1)]);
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
        reports.push(RepeatReport { page: index, copies: options.columns * options.rows, from: (w, h), sheet: size });
    }
    Ok(reports)
}

/// Thin ticks at the corners of the copies, drawn into the gap and the margin.
fn cut_marks(size: (f64, f64), block: (f64, f64), origin: (f64, f64), w: f64, h: f64, options: &RepeatOptions) -> String {
    /// How far a mark reaches past a copy's corner.
    const LENGTH: f64 = 4.0;
    let mut out = String::from("q 0.25 w 0 G\n");
    for row in 0..options.rows {
        for column in 0..options.columns {
            let x = origin.0 + column as f64 * (w + options.gap.0);
            let y = size.1 - origin.1 - (row + 1) as f64 * h - row as f64 * options.gap.1;
            for (cx, cy) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                // A horizontal and a vertical tick, each only where the sheet has room for it.
                if cx - LENGTH >= 0.0 {
                    out.push_str(&format!(
                        "m {} {} l {} {} S\n",
                        crate::resize::num(cx - LENGTH),
                        crate::resize::num(cy),
                        crate::resize::num(cx),
                        crate::resize::num(cy)
                    ));
                }
                if cy - LENGTH >= 0.0 {
                    out.push_str(&format!(
                        "m {} {} l {} {} S\n",
                        crate::resize::num(cx),
                        crate::resize::num(cy - LENGTH),
                        crate::resize::num(cx),
                        crate::resize::num(cy)
                    ));
                }
            }
        }
    }
    out.push_str("Q\n");
    let _ = block;
    out
}
