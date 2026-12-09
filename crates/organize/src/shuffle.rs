//! Shuffle even and odd pages: the four choices Quite Imposing's Shuffle Even/Odd Pages offers,
//! minus the two that need a second document (split into two files, join two files).
//!
//! The "even" pages are the second, fourth, sixth… of the document — their 1-based numbers are
//! even. For a duplex printer that can only print one side at a time, all the fronts (odd pages)
//! can be printed, then the paper turned over and the backs (even pages) printed; on a sheet-fed
//! press the same order lets the plates be made front first. Turning the even pages upside down
//! corrects a back side that the printer would otherwise put the wrong way up.

use pdfcraft_cos::{Dict, Document, ObjRef, Object};

use crate::{OrganizeError, rebuild, resolved_rotation, walk};

/// What happens to the page order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShuffleMode {
    /// Keep every page where it is; only the even-page options apply.
    #[default]
    Keep,
    /// All the odd pages first, in their order, then all the even pages, in their order.
    OddsFirst,
}

/// The choices of Shuffle Even/Odd Pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShuffleOptions {
    /// Whether the order changes at all.
    pub mode: ShuffleMode,
    /// Reverse the order of the even pages among themselves.
    pub reverse_evens: bool,
    /// Turn every even page upside down (an extra 180° of `/Rotate`).
    pub upside_down: bool,
}

/// What one shuffle did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShuffleReport {
    /// Pages in the document.
    pub pages: usize,
    /// Even pages.
    pub even: usize,
    /// Whether the order changed.
    pub reordered: bool,
}

/// Reorder and/or turn the even pages of `doc`, as `options` describes.
///
/// # Errors
///
/// A document whose page tree lists no pages.
pub fn shuffle_pages(doc: &mut Document, options: &ShuffleOptions) -> Result<ShuffleReport, OrganizeError> {
    let mut all = walk(doc)?;
    let n = all.len();
    if n == 0 {
        return Err(OrganizeError::Invalid("the document's page tree lists no pages: the file is damaged".into()));
    }
    // 0-based positions of the pages whose 1-based number is even.
    let evens: Vec<usize> = (1..n).step_by(2).collect();
    if options.reverse_evens && evens.len() > 1 {
        let pages: Vec<(ObjRef, Dict)> = evens.iter().map(|i| all[*i].clone()).collect();
        for (slot, page) in evens.iter().zip(pages.into_iter().rev()) {
            all[*slot] = page;
        }
    }
    if options.upside_down {
        for &i in &evens {
            let (page, inherited) = all[i].clone();
            // Repeated handling must see earlier edits: read the page as it is now.
            let new = {
                let current = doc.get(page);
                let attrs = current.as_dict().filter(|attrs| attrs.get(b"Rotate").is_some()).unwrap_or(&inherited);
                (resolved_rotation(doc, attrs) + 180).rem_euclid(360)
            };
            doc.update_dict(page, |d| d.set(b"Rotate".to_vec(), Object::Int(new)))?;
        }
    }
    let reordered = options.mode == ShuffleMode::OddsFirst;
    if reordered {
        let mut order = Vec::with_capacity(n);
        order.extend((0..n).step_by(2).map(|i| all[i].clone()));
        order.extend((1..n).step_by(2).map(|i| all[i].clone()));
        all = order;
    }
    if reordered || options.reverse_evens {
        rebuild(doc, &all)?;
    }
    Ok(ShuffleReport { pages: n, even: evens.len(), reordered })
}
