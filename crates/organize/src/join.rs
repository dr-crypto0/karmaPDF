//! Join two pages side by side into one, without changing their size or their margins: the free
//! counterpart of Quite Imposing's Join Two Pages.
//!
//! A spread — one piece of artwork laid out over two facing pages — is often supplied as two
//! pages, and a printing shop sometimes needs it as one. The joined sheet is as wide as the two
//! pages together and as tall as the taller of them; each page keeps its own size and is placed
//! at the top of the sheet, the first page on the left. Nothing is scaled, and links and
//! bookmarks do not survive, as with every re-imposition. Joining repeatedly joins three or more.

use pdfcraft_cos::{Dict, Document, Object, Stream};

use crate::{OrganizeError, check, walk};

/// What one join did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JoinReport {
    /// The page that holds the joined sheet, from 0, after the join.
    pub page: usize,
    /// The sheet's size in points.
    pub sheet: (f64, f64),
    /// The two pages' displayed sizes, in points.
    pub sizes: [(f64, f64); 2],
    /// Pages in the document afterwards.
    pub pages: usize,
}

/// Put `first` and `second` side by side on the page `first` was, then delete the other.
///
/// # Errors
///
/// The same page twice, or a page index that does not exist.
pub fn join_pages(doc: &mut Document, first: usize, second: usize) -> Result<JoinReport, OrganizeError> {
    if first == second {
        return Err(OrganizeError::Invalid("a page cannot be joined to itself".into()));
    }
    let all = walk(doc)?;
    check(&[first, second], all.len())?;
    // The forms come from the document as it was before either page changed.
    let source = doc.clone();
    let (left, (lw, lh)) = crate::page_as_form(doc, &source, first)?;
    let (right, (rw, rh)) = crate::page_as_form(doc, &source, second)?;
    let sheet = (lw + rw, lh.max(rh));
    let body = format!(
        "q 1 0 0 1 0 {} cm /L Do Q\nq 1 0 0 1 {} {} cm /R Do Q",
        crate::resize::num(sheet.1 - lh),
        crate::resize::num(lw),
        crate::resize::num(sheet.1 - rh),
    );
    let stream = doc.add(Object::Stream(Stream::flate(Dict::new(), body.as_bytes())));
    let mut xobjects = Dict::new();
    xobjects.set(b"L".to_vec(), Object::Ref(left));
    xobjects.set(b"R".to_vec(), Object::Ref(right));
    let mut resources = Dict::new();
    resources.set(b"XObject".to_vec(), Object::Dict(xobjects));
    let rect = Object::Array(vec![Object::Real(0.0), Object::Real(0.0), Object::Real(sheet.0), Object::Real(sheet.1)]);
    let target = all[first].0;
    doc.update_dict(target, |d| {
        d.set(b"Contents".to_vec(), Object::Ref(stream));
        d.set(b"MediaBox".to_vec(), rect.clone());
        d.set(b"CropBox".to_vec(), rect.clone());
        d.remove(b"TrimBox");
        d.remove(b"BleedBox");
        d.remove(b"ArtBox");
        d.set(b"Rotate".to_vec(), Object::Int(0));
        d.set(b"Resources".to_vec(), Object::Dict(resources.clone()));
    })?;
    crate::delete_pages(doc, &[second])?;
    Ok(JoinReport { page: first.min(second), sheet, sizes: [(lw, lh), (rw, rh)], pages: all.len() - 1 })
}
