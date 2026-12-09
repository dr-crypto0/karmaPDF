//! Tile: split a page too big for the press into sheets that fit it, with an overlap so the
//! pieces can be lined up (Quite Imposing's Tile).
//!
//! Each piece is a page of the sheet's size that draws the original artwork shifted by the piece's
//! place in the grid, so the pieces are vector and the page box, not a clip path, decides what
//! shows. Pieces come in reading order: the top row first, left to right.

use pdfcraft_cos::{Dict, Document, Object, Stream};

use crate::{OrganizeError, check, walk};

/// How a page is cut up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TileOptions {
    /// The size of one piece, in points.
    pub sheet: (f64, f64),
    /// How much neighbouring pieces share, so the artwork can be joined without a seam.
    pub overlap: f64,
}

impl TileOptions {
    /// Pieces of 210 × 297 mm with no overlap.
    pub fn new() -> Self {
        Self { sheet: (595.276, 841.89), overlap: 0.0 }
    }
}

/// What one page became.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileReport {
    /// The page that was tiled, from 0.
    pub page: usize,
    /// The page's displayed size before, in points.
    pub from: (f64, f64),
    /// How many pieces across and down.
    pub tiles: (usize, usize),
}

/// Tile each of `pages` into sheets of `options.sheet`, replacing it with its pieces.
///
/// # Errors
///
/// A page index that does not exist; a sheet that is not positive and finite; an overlap that is
/// negative or not smaller than the sheet, which would leave pieces sharing nothing new.
pub fn tile_pages(doc: &mut Document, pages: &[usize], options: &TileOptions) -> Result<Vec<TileReport>, OrganizeError> {
    let (sw, sh) = options.sheet;
    if !(sw.is_finite() && sh.is_finite() && sw > 0.0 && sh > 0.0) {
        return Err(OrganizeError::Invalid("the sheet size must be positive".into()));
    }
    if !options.overlap.is_finite() || options.overlap < 0.0 || options.overlap >= sw.min(sh) {
        return Err(OrganizeError::Invalid("the overlap must be zero or more and smaller than the sheet".into()));
    }
    let all = walk(doc)?;
    check(pages, all.len())?;
    let source = doc.clone();
    let over = options.overlap;
    let step = (sw - over, sh - over);
    let mut reports = Vec::with_capacity(pages.len());
    // Descending, so a page's pieces never shift the index of a page yet to be tiled.
    let mut order = pages.to_vec();
    order.sort_unstable_by(|a, b| b.cmp(a));
    for &index in &order {
        let (_, attrs) = all[index].clone();
        let page = pdfcraft_model::Page { obj: all[index].0, dict: attrs };
        let (w, h) = crate::resize::displayed_size(&source, &page);
        let cols = pieces(w, sw, over);
        let rows = pieces(h, sh, over);
        let (form, _) = crate::page_as_form(doc, &source, index)?;
        // The pieces are inserted at the page's place, last first, so they come out in reading order.
        for n in (0..cols * rows).rev() {
            let (c, r) = (n % cols, n / cols);
            let x = -(c as f64 * step.0);
            let y = -(rows.saturating_sub(1 + r) as f64 * step.1);
            let body = format!("q 1 0 0 1 {} {} cm /R{} Do Q", crate::resize::num(x), crate::resize::num(y), form.num);
            let stream = doc.add(Object::Stream(Stream::flate(Dict::new(), body.as_bytes())));
            let piece = crate::insert_blank_page(doc, index, sw, sh)?;
            let resources = Object::Dict(crate::form_resources(form));
            doc.update_dict(piece, |d| {
                d.set(b"Contents".to_vec(), Object::Ref(stream));
                d.set(b"Resources".to_vec(), resources);
            })?;
        }
        // The page itself is now after its pieces.
        crate::delete_pages(doc, &[index + cols * rows])?;
        reports.push(TileReport { page: index, from: (w, h), tiles: (cols, rows) });
    }
    reports.sort_unstable_by_key(|r| r.page);
    Ok(reports)
}

/// How many pieces of `size` a length of `length` takes, `overlap` of each shared with the next.
fn pieces(length: f64, size: f64, overlap: f64) -> usize {
    if length <= size {
        return 1;
    }
    let step = size - overlap;
    ((length - overlap) / step).ceil().max(1.0) as usize
}
