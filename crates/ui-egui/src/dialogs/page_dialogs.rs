//! The page dialogs: Split, Extract, Rotate, Number pages and Replace, each a [`HostedParamDialog`] the dialog host
//! owns. The rows are the dialog's values; the footer button answers them and the pass applies the answer.

use std::sync::Arc;

use craft::pages::ui::{PageRangeChoices, PageRangeOptions};
use craft::pages::{PageRange, PageScope, Subset};
use craft::theme::variant::Tone;
use craft::ui::contract::{Bind, Entry, Show as _, ShowContainer as _};
use craft::ui::dialog::{DialogResult, dialog_id};
use craft::ui::display::Text;
use craft::ui::layout_components::Stack;
use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, HostedParamDialog, NumberUnit, Param, ParamDialog, ParamKind, ParamResult};
use craft::ui::pickers::Select;
use craft::ui::runtime::env::Label;
use craft::ui::runtime::memory::SaveKey;
use pdfcraft_engine::{Edit, LabelStyle, PageOrientation, PageParity};
use pdfcraft_organize::{ResizeMode, ResizeOptions, ResizeRotation};

use crate::dialogs::pageboxes::{unit_id, unit_kind};
use crate::i18n::fmt;
use crate::units::Unit;
use crate::workflows::files::{ExtractOptions, PickTarget, SplitPlan, pages_to_extract, strip_pdf};
use crate::{PdfCraftApp, dialogs};

const SPLIT: &str = "page.split";
const EXTRACT: &str = "page.extract";
const ROTATE: &str = "page.rotate_dialog";
const NUMBER: &str = "page.number";
const REPLACE: &str = "page.replace";
const RESIZE: &str = "page.resize_dialog";
const REPEAT: &str = "page.repeat_dialog";
const SHUFFLE: &str = "page.shuffle_dialog";
const JOIN: &str = "page.join_dialog";
const TRIM: &str = "page.trim_dialog";
const TILE: &str = "page.tile_dialog";

/// `(id, label)` options of a radio or choice row.
fn options(items: &[(&str, &str)]) -> Vec<(String, Label)> {
    items.iter().map(|(id, label)| (id.to_string(), Label::from(label.to_string()))).collect()
}

/// What Split reads of the active document.
#[derive(Clone)]
struct SplitFacts {
    count: usize,
    /// The selected pages other than the first: a part cannot start before page 1.
    cuts: Vec<usize>,
    /// The first page of each top-level bookmark.
    marks: Vec<usize>,
}

impl SplitFacts {
    /// What Split does with the dialog's values.
    fn plan(&self, fields: &DialogFields) -> SplitPlan {
        match fields.text("mode") {
            Some("size") => SplitPlan::Size((fields.number("size").unwrap_or(2.0).max(0.0) * 1_048_576.0) as usize),
            Some("bookmarks") => SplitPlan::Bookmarks,
            Some("selection") => SplitPlan::By(pdfcraft_engine::SplitBy::Before(self.cuts.clone())),
            _ => SplitPlan::By(pdfcraft_engine::SplitBy::PageCount(fields.int("pages").map_or(1, |n| n.max(1) as usize))),
        }
    }

    /// How many files `plan` writes; `None` when it depends on the sizes of the parts.
    fn files(&self, plan: &SplitPlan) -> Option<usize> {
        match plan {
            SplitPlan::By(by) => Some(pdfcraft_engine::split_ranges(self.count, by).len()),
            SplitPlan::Bookmarks => Some(pdfcraft_engine::split_ranges(self.count, &pdfcraft_engine::SplitBy::Before(self.marks.clone())).len()),
            SplitPlan::Size(_) => None,
        }
    }

    fn dialog<'b>(&self, fields: &'b mut DialogFields) -> ParamDialog<'b> {
        // A remembered mode may name a choice this document does not offer.
        let mode = fields.text("mode").map(str::to_string);
        if (mode.as_deref() == Some("selection") && self.cuts.is_empty()) || (mode.as_deref() == Some("bookmarks") && self.marks.is_empty()) {
            fields.set("mode", "pages");
        }
        let plan = self.plan(fields);
        let files = self.files(&plan);
        let count = self.count.to_string();
        let note = match files {
            Some(1) => fmt(tl!("Creates 1 file from {n} pages."), &[("n", &count)]),
            Some(f) => fmt(tl!("Creates {f} files from {n} pages."), &[("f", &f.to_string()), ("n", &count)]),
            None => fmt(tl!("Each file holds as many of the {n} pages as fit."), &[("n", &count)]),
        };
        let bookmarks = fmt(tl!("Top-level bookmarks ({n})"), &[("n", &self.marks.len().to_string())]);
        let mut unavailable = Vec::new();
        if self.marks.is_empty() {
            unavailable.push("bookmarks");
        }
        if self.cuts.is_empty() {
            unavailable.push("selection");
        }
        let params = vec![
            Param::new(
                "mode",
                tl!("Split by"),
                ParamKind::radio(
                    options(&[
                        ("pages", tl!("Number of pages")),
                        ("size", tl!("File size")),
                        ("bookmarks", bookmarks.as_str()),
                        ("selection", tl!("Before each selected page (select pages in Organize)")),
                    ]),
                    Some("pages".into()),
                ),
            )
            .disabled_options(unavailable)
            // Production stacks the ways with no caption, each one's setting under it.
            .stacked_options(),
            Param::new("pages", tl!("Pages per file"), ParamKind::int(Some(1), Some(self.count.max(1) as i64), 1))
                .enabled_when("mode", "pages")
                .under_option("pages"),
            Param::new("size", tl!("At most (MB)"), ParamKind::number(Some(0.05), Some(2000.0), 2.0, 0.1, 2))
                .enabled_when("mode", "size")
                .under_option("size"),
        ];
        ParamDialog::new(SPLIT, tl!("Split document"), params)
            .ok_label(tl!("Split").into())
            .ok_enabled(files.is_none_or(|f| f > 1))
            .footer_note(note)
            .remember(SaveKey::new("pdfcraft.page_split"))
            .values(Bind::bound(fields))
    }
}

/// What Extract reads of the active document.
#[derive(Clone)]
struct ExtractFacts {
    selected: Vec<usize>,
    count: usize,
}

impl ExtractFacts {
    fn dialog<'b>(&self, fields: &'b mut DialogFields) -> ParamDialog<'b> {
        let typed = fields.text("pages").unwrap_or_default().to_string();
        // The hint is the selection as a range, which an empty field takes.
        let hint = match crate::combine_ui::range_of(&self.selected, self.count) {
            all if all.is_empty() && self.count > 1 => format!("1-{}", self.count),
            all if all.is_empty() => "1".to_string(),
            some => some,
        };
        let chosen = pages_to_extract(&typed, self.selected.clone(), self.count);
        let message = match &chosen {
            Ok(pages) if pages.len() == 1 => tl!("1 page selected.").to_string(),
            Ok(pages) => fmt(tl!("{n} pages selected."), &[("n", &pages.len().to_string())]),
            Err(e) => e.clone(),
        };
        let bad = chosen.is_err();
        let params = vec![
            Param::new("pages", tl!("Pages"), ParamKind::text("")).hint(hint),
            Param::custom("pages-message", "", move |ui, _, _| {
                let text = Text::new(message.clone());
                if bad { text.tone(Tone::Bad).show(ui) } else { text.show(ui) }
            })
            .full_width(),
            Param::new("name", tl!("File name"), ParamKind::text("")),
            Param::new("delete", tl!("Delete pages after extracting"), ParamKind::bool(false)),
            Param::new("separate", tl!("Extract pages as separate files"), ParamKind::bool(false)),
        ];
        let dialog = ParamDialog::new(EXTRACT, tl!("Extract pages"), params).ok_label(tl!("Extract").into()).values(Bind::bound(fields));
        dialog.ok_enabled(chosen.is_ok())
    }
}

/// The rotation a Direction choice names.
fn degrees_of(fields: &DialogFields) -> i64 {
    match fields.text("direction") {
        Some("270") => 270,
        Some("180") => 180,
        _ => 90,
    }
}

fn orientation_of(fields: &DialogFields) -> PageOrientation {
    match fields.text("orientation") {
        Some("landscape") => PageOrientation::Landscape,
        Some("portrait") => PageOrientation::Portrait,
        _ => PageOrientation::Both,
    }
}

fn parity_of(subset: Subset) -> PageParity {
    match subset {
        Subset::All => PageParity::Both,
        Subset::Even => PageParity::Even,
        Subset::Odd => PageParity::Odd,
    }
}

fn rotate_dialog<'b>(fields: &'b mut DialogFields, count: usize, current: usize) -> ParamDialog<'b> {
    let valid = PageRangeOptions::value(fields, "pages").is_some();
    let params = vec![
        Param::new(
            "direction",
            tl!("Direction:"),
            ParamKind::choice(
                options(&[("90", tl!("Clockwise 90 degrees")), ("270", tl!("Counterclockwise 90 degrees")), ("180", tl!("180 degrees"))]),
                Some("90".into()),
            ),
        ),
        PageRangeOptions::param("pages", tl!("Pages:"), count, current, PageRangeChoices::SelectedFromTo),
        // Production's Rotate row: the subset list, then the orientation list, under one caption.
        Param::custom("orientation", tl!("Rotate:"), |ui, fields, _| {
            let shown = Stack::new().show(ui, |ui, _| {
                PageRangeOptions::subset_select(ui, fields, "pages");
                let entries = [
                    Entry::new("both".to_string(), tl!("Landscape and Portrait Pages")),
                    Entry::new("landscape".to_string(), tl!("Landscape Pages")),
                    Entry::new("portrait".to_string(), tl!("Portrait Pages")),
                ];
                let now = fields.text("orientation").unwrap_or("both").to_string();
                let picked = Select::new(tl!("Rotate:"), Bind::given(now), &entries).show(ui);
                if let Some(chosen) = picked.value().cloned() {
                    fields.set("orientation".to_string(), FieldValue::Text(chosen));
                }
            });
            shown.output
        })
        .opens_with(FieldValue::Text("both".into())),
    ];
    // Production's captions stand in one column, the Pages and Rotate groups beside theirs.
    ParamDialog::new(ROTATE, tl!("Rotate Pages"), params)
        .caption_column(true)
        .ok_enabled(valid)
        .remember(SaveKey::new("pdfcraft.page_rotate"))
        .values(Bind::bound(fields))
}

/// The named target sizes of the Adjust Page Sizes dialog, in points: id, width, height.
const RESIZE_PRESETS: [(&str, f64, f64); 8] = [
    ("a4", 595.276, 841.89),
    ("a3", 841.89, 1190.551),
    ("a5", 419.528, 595.276),
    ("letter", 612.0, 792.0),
    ("legal", 612.0, 1008.0),
    ("tabloid", 792.0, 1224.0),
    // 44.83 × 33 cm and 48.7 × 33 cm, the custom sizes production asks for most.
    ("press44", 1270.791, 935.433),
    ("press49", 1380.472, 935.433),
];

/// The target size the dialog's rows ask for, in points: a named size, or the width and height rows when Custom.
fn resize_target(fields: &DialogFields) -> (f64, f64) {
    let chosen = fields.text("size").unwrap_or("custom");
    if let Some((_, w, h)) = RESIZE_PRESETS.iter().find(|(id, ..)| *id == chosen) {
        return (*w, *h);
    }
    (fields.number("width").unwrap_or(595.276), fields.number("height").unwrap_or(841.89))
}

/// The resize mode a Mode choice names.
fn resize_mode_of(fields: &DialogFields) -> ResizeMode {
    match fields.text("mode") {
        Some("proportional") => ResizeMode::Proportional,
        Some("none") => ResizeMode::NoScale,
        _ => ResizeMode::Anamorphic,
    }
}

/// The rotation a Rotation choice names.
fn resize_rotation_of(fields: &DialogFields) -> ResizeRotation {
    match fields.text("rotation") {
        Some("clockwise") => ResizeRotation::Clockwise,
        Some("counterclockwise") => ResizeRotation::CounterClockwise,
        _ => ResizeRotation::Never,
    }
}

fn resize_dialog<'b>(fields: &'b mut DialogFields, count: usize, current: usize) -> ParamDialog<'b> {
    let valid = PageRangeOptions::value(fields, "pages").is_some();
    let units: Vec<NumberUnit> = Unit::ALL.iter().map(|u| NumberUnit::new(unit_id(*u), unit_kind(*u), u.label(), 1.0 / u.per_point())).collect();
    let unit_choices = Unit::ALL.iter().map(|u| (unit_id(*u).to_string(), Label::from(u.label().to_string()))).collect();
    let sizes = options(&[
        ("percent", tl!("A fixed percentage")),
        ("custom", tl!("Custom size")),
        ("a4", tl!("A4 (21 × 29.7 cm)")),
        ("a3", tl!("A3 (29.7 × 42 cm)")),
        ("a5", tl!("A5 (14.8 × 21 cm)")),
        ("letter", tl!("Letter (8.5 × 11 in)")),
        ("legal", tl!("Legal (8.5 × 14 in)")),
        ("tabloid", tl!("Tabloid (11 × 17 in)")),
        ("press44", tl!("44.83 × 33 cm")),
        ("press49", tl!("48.7 × 33 cm")),
    ]);
    let params = vec![
        Param::new("size", tl!("Page size:"), ParamKind::choice(sizes, Some("custom".into()))),
        Param::new("unit", tl!("Units:"), ParamKind::choice(unit_choices, Some(unit_id(Unit::Millimetres).to_string()))),
        Param::number_in_units("width", tl!("Width:"), 595.276, 0.5, 2, "unit", units.clone())
            .bounds(Some(1.0), Some(20_000.0))
            .enabled_when_in("size", ["custom"]),
        Param::number_in_units("height", tl!("Height:"), 841.89, 0.5, 2, "unit", units)
            .bounds(Some(1.0), Some(20_000.0))
            .enabled_when_in("size", ["custom"]),
        Param::new("percentage", tl!("Scale:"), ParamKind::int(Some(1), Some(1000), 100)).enabled_when_in("size", ["percent"]),
        Param::new(
            "mode",
            tl!("Resize:"),
            ParamKind::radio(
                options(&[
                    ("anamorphic", tl!("Stretch the page over the new size, width and height apart")),
                    ("proportional", tl!("Keep the page's proportions")),
                    ("none", tl!("Do not scale the page")),
                ]),
                Some("anamorphic".into()),
            ),
        ),
        Param::new(
            "rotation",
            tl!("Rotation:"),
            ParamKind::choice(
                options(&[
                    ("never", tl!("Never")),
                    ("clockwise", tl!("Clockwise 90 degrees")),
                    ("counterclockwise", tl!("Counterclockwise 90 degrees")),
                ]),
                Some("never".into()),
            ),
        ),
        Param::new("enlarge", tl!("Enlarge pages that are smaller"), ParamKind::bool(true)),
        Param::new("shrink", tl!("Shrink pages that are larger"), ParamKind::bool(true)),
        Param::new("verify", tl!("Verify the resulting size"), ParamKind::bool(false)),
        PageRangeOptions::param("pages", tl!("Pages:"), count, current, PageRangeChoices::SelectedFromTo),
    ];
    ParamDialog::new(RESIZE, tl!("Adjust Page Sizes"), params)
        .caption_column(true)
        .ok_enabled(valid)
        .remember(SaveKey::new("pdfcraft.page_resize"))
        .values(Bind::bound(fields))
}

/// The sheet size the Step and repeat dialog asks for, in points: a named size, or the width and height rows.
fn repeat_sheet(fields: &DialogFields) -> (f64, f64) {
    let chosen = fields.text("sheet").unwrap_or("custom");
    if let Some((_, w, h)) = RESIZE_PRESETS.iter().find(|(id, ..)| *id == chosen) {
        return (*w, *h);
    }
    (fields.number("sheet_width").unwrap_or(595.276), fields.number("sheet_height").unwrap_or(841.89))
}

fn repeat_dialog<'b>(fields: &'b mut DialogFields, count: usize, current: usize) -> ParamDialog<'b> {
    let valid = PageRangeOptions::value(fields, "pages").is_some();
    let units: Vec<NumberUnit> = Unit::ALL.iter().map(|u| NumberUnit::new(unit_id(*u), unit_kind(*u), u.label(), 1.0 / u.per_point())).collect();
    let unit_choices = Unit::ALL.iter().map(|u| (unit_id(*u).to_string(), Label::from(u.label().to_string()))).collect();
    let sheets = options(&[
        ("custom", tl!("Custom sheet")),
        ("a4", tl!("A4 (21 × 29.7 cm)")),
        ("a3", tl!("A3 (29.7 × 42 cm)")),
        ("a5", tl!("A5 (14.8 × 21 cm)")),
        ("letter", tl!("Letter (8.5 × 11 in)")),
        ("legal", tl!("Legal (8.5 × 14 in)")),
        ("tabloid", tl!("Tabloid (11 × 17 in)")),
        ("press44", tl!("44.83 × 33 cm")),
        ("press49", tl!("48.7 × 33 cm")),
    ]);
    let params = vec![
        Param::new("sheet", tl!("Sheet:"), ParamKind::choice(sheets, Some("custom".into()))),
        Param::new("unit", tl!("Units:"), ParamKind::choice(unit_choices, Some(unit_id(Unit::Millimetres).to_string()))),
        Param::number_in_units("sheet_width", tl!("Width:"), 595.276, 0.5, 2, "unit", units.clone())
            .bounds(Some(1.0), Some(20_000.0))
            .enabled_when_in("sheet", ["custom"]),
        Param::number_in_units("sheet_height", tl!("Height:"), 841.89, 0.5, 2, "unit", units.clone())
            .bounds(Some(1.0), Some(20_000.0))
            .enabled_when_in("sheet", ["custom"]),
        Param::new("columns", tl!("Copies across:"), ParamKind::int(Some(1), Some(50), 2)),
        Param::new("rows", tl!("Copies down:"), ParamKind::int(Some(1), Some(50), 2)),
        Param::number_in_units("gap_x", tl!("Space across:"), 10.0, 0.5, 2, "unit", units.clone()).bounds(Some(0.0), Some(1_000.0)),
        Param::number_in_units("gap_y", tl!("Space down:"), 10.0, 0.5, 2, "unit", units.clone()).bounds(Some(0.0), Some(1_000.0)),
        Param::number_in_units("margin", tl!("Margin:"), 10.0, 0.5, 2, "unit", units).bounds(Some(0.0), Some(1_000.0)),
        Param::new("center", tl!("Centre the copies on the sheet"), ParamKind::bool(true)),
        Param::new("crop", tl!("Crop the sheet to the copies"), ParamKind::bool(false)),
        Param::new("marks", tl!("Draw cut marks"), ParamKind::bool(false)),
        PageRangeOptions::param("pages", tl!("Pages:"), count, current, PageRangeChoices::SelectedFromTo),
    ];
    ParamDialog::new(REPEAT, tl!("Step and Repeat"), params)
        .caption_column(true)
        .ok_enabled(valid)
        .remember(SaveKey::new("pdfcraft.page_repeat"))
        .values(Bind::bound(fields))
}

fn shuffle_dialog<'b>(fields: &'b mut DialogFields) -> ParamDialog<'b> {
    let modes = options(&[("keep", tl!("Keep the page order")), ("odds_first", tl!("Odd pages first, then even pages"))]);
    let params = vec![
        Param::new("mode", tl!("Order:"), ParamKind::radio(modes, Some("keep".into()))),
        Param::new("reverse_evens", tl!("Reverse the even pages among themselves"), ParamKind::bool(false)),
        Param::new("upside_down", tl!("Turn the even pages upside down"), ParamKind::bool(false)),
    ];
    ParamDialog::new(SHUFFLE, tl!("Shuffle Even/Odd Pages"), params)
        .caption_column(true)
        .remember(SaveKey::new("pdfcraft.page_shuffle"))
        .values(Bind::bound(fields))
}

fn join_dialog<'b>(fields: &'b mut DialogFields, count: usize, current: usize) -> ParamDialog<'b> {
    let max = i64::try_from(count.max(2)).unwrap_or(i64::MAX);
    let first = i64::try_from(current + 1).unwrap_or(1).min(max);
    let second = (first + 1).min(max);
    let distinct = match (fields.int("first"), fields.int("second")) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };
    let params = vec![
        Param::new("first", tl!("Left page:"), ParamKind::int(Some(1), Some(max), first)),
        Param::new("second", tl!("Right page:"), ParamKind::int(Some(1), Some(max), second)),
    ];
    ParamDialog::new(JOIN, tl!("Join Two Pages"), params)
        .caption_column(true)
        .ok_enabled(distinct)
        .remember(SaveKey::new("pdfcraft.page_join"))
        .values(Bind::bound(fields))
}

/// The size change and shift the Trim and Shift dialog's rows ask for.
fn trim_options(fields: &DialogFields) -> pdfcraft_organize::TrimShiftOptions {
    let edge = match fields.text("edge") {
        Some("right") => pdfcraft_organize::TrimEdge::Right,
        Some("top") => pdfcraft_organize::TrimEdge::Top,
        Some("bottom") => pdfcraft_organize::TrimEdge::Bottom,
        _ => pdfcraft_organize::TrimEdge::Left,
    };
    let amount = fields.number("amount").unwrap_or(0.0);
    let trim = match fields.text("change") {
        Some("trim") => pdfcraft_organize::Trim::FromEdge(edge, amount),
        Some("add") => pdfcraft_organize::Trim::Around(edge, amount),
        Some("same") => pdfcraft_organize::Trim::SameSize(fields.number("width").unwrap_or(595.276), fields.number("height").unwrap_or(841.89)),
        _ => pdfcraft_organize::Trim::None,
    };
    pdfcraft_organize::TrimShiftOptions { trim, shift: (fields.number("shift_x").unwrap_or(0.0), fields.number("shift_y").unwrap_or(0.0)) }
}

fn trim_dialog<'b>(fields: &'b mut DialogFields, count: usize, current: usize) -> ParamDialog<'b> {
    let units: Vec<NumberUnit> = Unit::ALL.iter().map(|u| NumberUnit::new(unit_id(*u), unit_kind(*u), u.label(), 1.0 / u.per_point())).collect();
    let unit_choices = Unit::ALL.iter().map(|u| (unit_id(*u).to_string(), Label::from(u.label().to_string()))).collect();
    let changes = options(&[
        ("none", tl!("Keep the page size")),
        ("trim", tl!("Trim one edge")),
        ("add", tl!("Add space at one edge")),
        ("same", tl!("Make every page the same size")),
    ]);
    let edges = options(&[("left", tl!("Left")), ("right", tl!("Right")), ("top", tl!("Top")), ("bottom", tl!("Bottom"))]);
    let shifting = fields.number("shift_x").unwrap_or(0.0) != 0.0 || fields.number("shift_y").unwrap_or(0.0) != 0.0;
    let valid = PageRangeOptions::value(fields, "pages").is_some() && (fields.text("change").unwrap_or("none") != "none" || shifting);
    let params = vec![
        Param::new("change", tl!("Size:"), ParamKind::radio(changes, Some("none".into()))),
        Param::new("edge", tl!("Edge:"), ParamKind::choice(edges, Some("left".into()))).enabled_when_in("change", ["trim", "add"]),
        Param::number_in_units("amount", tl!("Amount:"), 10.0, 0.5, 2, "unit", units.clone())
            .bounds(Some(0.0), Some(20_000.0))
            .enabled_when_in("change", ["trim", "add"]),
        Param::new("unit", tl!("Units:"), ParamKind::choice(unit_choices, Some(unit_id(Unit::Millimetres).to_string()))),
        Param::number_in_units("width", tl!("Width:"), 595.276, 0.5, 2, "unit", units.clone())
            .bounds(Some(1.0), Some(20_000.0))
            .enabled_when_in("change", ["same"]),
        Param::number_in_units("height", tl!("Height:"), 841.89, 0.5, 2, "unit", units.clone())
            .bounds(Some(1.0), Some(20_000.0))
            .enabled_when_in("change", ["same"]),
        Param::number_in_units("shift_x", tl!("Shift right:"), 0.0, 0.5, 2, "unit", units.clone()).bounds(Some(-20_000.0), Some(20_000.0)),
        Param::number_in_units("shift_y", tl!("Shift up:"), 0.0, 0.5, 2, "unit", units).bounds(Some(-20_000.0), Some(20_000.0)),
        PageRangeOptions::param("pages", tl!("Pages:"), count, current, PageRangeChoices::SelectedFromTo),
    ];
    ParamDialog::new(TRIM, tl!("Trim and Shift"), params)
        .caption_column(true)
        .ok_enabled(valid)
        .remember(SaveKey::new("pdfcraft.page_trim"))
        .values(Bind::bound(fields))
}
/// The label styles Number pages offers.
/// The sheet size the Tile dialog asks for, in points: a named size, or the width and height rows.
fn tile_sheet(fields: &DialogFields) -> (f64, f64) {
    let chosen = fields.text("sheet").unwrap_or("custom");
    if let Some((_, w, h)) = RESIZE_PRESETS.iter().find(|(id, ..)| *id == chosen) {
        return (*w, *h);
    }
    (fields.number("sheet_width").unwrap_or(595.276), fields.number("sheet_height").unwrap_or(841.89))
}

fn tile_options(fields: &DialogFields) -> pdfcraft_organize::TileOptions {
    pdfcraft_organize::TileOptions { sheet: tile_sheet(fields), overlap: fields.number("overlap").unwrap_or(0.0) }
}

fn tile_dialog<'b>(fields: &'b mut DialogFields, count: usize, current: usize) -> ParamDialog<'b> {
    let valid = PageRangeOptions::value(fields, "pages").is_some();
    let units: Vec<NumberUnit> = Unit::ALL.iter().map(|u| NumberUnit::new(unit_id(*u), unit_kind(*u), u.label(), 1.0 / u.per_point())).collect();
    let unit_choices = Unit::ALL.iter().map(|u| (unit_id(*u).to_string(), Label::from(u.label().to_string()))).collect();
    let sheets = options(&[
        ("custom", tl!("Custom sheet")),
        ("a4", tl!("A4 (21 × 29.7 cm)")),
        ("a3", tl!("A3 (29.7 × 42 cm)")),
        ("a5", tl!("A5 (14.8 × 21 cm)")),
        ("letter", tl!("Letter (8.5 × 11 in)")),
        ("legal", tl!("Legal (8.5 × 14 in)")),
        ("tabloid", tl!("Tabloid (11 × 17 in)")),
        ("press44", tl!("44.83 × 33 cm")),
        ("press49", tl!("48.7 × 33 cm")),
    ]);
    let params = vec![
        Param::new("sheet", tl!("Sheet:"), ParamKind::choice(sheets, Some("a4".into()))),
        Param::new("unit", tl!("Units:"), ParamKind::choice(unit_choices, Some(unit_id(Unit::Millimetres).to_string()))),
        Param::number_in_units("sheet_width", tl!("Width:"), 595.276, 0.5, 2, "unit", units.clone())
            .bounds(Some(1.0), Some(20_000.0))
            .enabled_when_in("sheet", ["custom"]),
        Param::number_in_units("sheet_height", tl!("Height:"), 841.89, 0.5, 2, "unit", units.clone())
            .bounds(Some(1.0), Some(20_000.0))
            .enabled_when_in("sheet", ["custom"]),
        Param::number_in_units("overlap", tl!("Overlap between sheets:"), 0.0, 0.5, 2, "unit", units).bounds(Some(0.0), Some(1_000.0)),
        PageRangeOptions::param("pages", tl!("Pages:"), count, current, PageRangeChoices::SelectedFromTo),
    ];
    ParamDialog::new(TILE, tl!("Tile Pages"), params)
        .caption_column(true)
        .ok_enabled(valid)
        .remember(SaveKey::new("pdfcraft.page_tile"))
        .values(Bind::bound(fields))
}

const STYLES: [(&str, LabelStyle, &str); 6] = [
    ("decimal", LabelStyle::Decimal, "1, 2, 3"),
    ("lower_roman", LabelStyle::LowerRoman, "i, ii, iii"),
    ("upper_roman", LabelStyle::UpperRoman, "I, II, III"),
    ("lower_alpha", LabelStyle::LowerAlpha, "a, b, c"),
    ("upper_alpha", LabelStyle::UpperAlpha, "A, B, C"),
    ("none", LabelStyle::None, "None (prefix only)"),
];

fn style_of(fields: &DialogFields) -> LabelStyle {
    let id = fields.text("style").unwrap_or("decimal");
    STYLES.iter().find(|(s, ..)| *s == id).map_or(LabelStyle::Decimal, |(_, style, _)| *style)
}

/// The 1-based `from` and `to` of a Number pages or Replace dialog, as the rows hold them.
fn span(fields: &DialogFields) -> (usize, usize) {
    let page = |key| fields.int(key).map_or(1, |n| n.max(1) as usize);
    (page("from"), page("to"))
}

fn number_dialog<'b>(fields: &'b mut DialogFields, count: usize) -> ParamDialog<'b> {
    let (from, to) = span(fields);
    let (style, prefix) = (style_of(fields), fields.text("prefix").unwrap_or_default().to_string());
    let start = fields.int("start").map_or(1, |n| n.max(1) as u32);
    let label = |k: u32| format!("{prefix}{}", style.format(k));
    // `to` can be below `from` while it is being typed.
    let preview = if to <= from {
        label(start)
    } else {
        let last = start.saturating_add(u32::try_from(to - from).unwrap_or(u32::MAX));
        format!("{}, {} … {}", label(start), label(start.saturating_add(1)), label(last))
    };
    let last = count.max(1) as i64;
    let params = vec![
        Param::new("from", tl!("Pages"), ParamKind::int(Some(1), Some(last), 1)),
        Param::new("to", fmt(tl!("to (of {n})"), &[("n", &count.to_string())]), ParamKind::int(Some(1), Some(last), last)),
        Param::new(
            "style",
            tl!("Style"),
            ParamKind::choice(STYLES.iter().map(|(id, _, label)| (id.to_string(), Label::from(label.to_string()))).collect(), Some("decimal".into())),
        ),
        Param::new("prefix", tl!("Prefix"), ParamKind::text("")),
        Param::new("start", tl!("Start"), ParamKind::int(Some(1), Some(99_999), 1)),
    ];
    ParamDialog::new(NUMBER, tl!("Number pages"), params)
        .ok_enabled(from <= to)
        .footer_note(fmt(tl!("Labels: {preview}. Later pages keep their labels."), &[("preview", &preview)]))
        .remember(SaveKey::new("pdfcraft.page_number"))
        .values(Bind::bound(fields))
}

/// The file and document a Replace dialog was opened for; the dialog's rows hold only the page numbers.
pub(crate) struct ReplaceSource {
    name: String,
    bytes: Arc<Vec<u8>>,
    src_pages: usize,
    count: usize,
    /// The selection when the dialog opened (0-based): an untouched range replaces these pages, so a gap between
    /// selected pages is left alone.
    pages: Vec<usize>,
    /// The range rows' opening values; rows that differ from them are an edit.
    opening: (usize, usize),
    /// The document whose pages are replaced, as it was when the dialog opened.
    target: Option<PickTarget>,
}

impl ReplaceSource {
    /// The pages to replace (0-based).
    fn pages(&self, fields: &DialogFields) -> Vec<usize> {
        let (from, to) = span(fields);
        if (from, to) == self.opening { self.pages.clone() } else { (from.saturating_sub(1)..to).collect() }
    }

    fn dialog<'b>(&self, fields: &'b mut DialogFields) -> ParamDialog<'b> {
        let n = self.pages(fields).len().max(1);
        let max_start = (self.src_pages.saturating_sub(n) + 1).max(1);
        let src_from = fields.int("src_from").map_or(1, |s| s.max(1) as usize).min(max_start);
        fields.set("src_from", src_from as i64);
        let (from, to) = span(fields);
        let fits = n <= self.src_pages && from <= to;
        let count = self.count.max(1) as i64;
        let params = vec![
            Param::new("from", tl!("Original: replace pages"), ParamKind::int(Some(1), Some(count), 1)),
            Param::new("to", tl!("to"), ParamKind::int(Some(1), Some(count), count)),
            Param::new(
                "src_from",
                fmt(tl!("Replacement: pages of {name}"), &[("name", &self.name)]),
                ParamKind::int(Some(1), Some(max_start as i64), 1),
            ),
            Param::read_only_text(
                "totals",
                "",
                fmt(
                    tl!("Original: {n} pages. Replacement: pages {a} to {b} of {m}."),
                    &[
                        ("n", &count.to_string()),
                        ("a", &src_from.to_string()),
                        ("b", &(src_from + n.saturating_sub(1)).to_string()),
                        ("m", &self.src_pages.to_string()),
                    ],
                ),
            )
            .full_width(),
        ];
        let note = if fits {
            tl!("Only the page content changes: links, comments, form fields and bookmarks on the original pages stay.")
        } else {
            tl!("The replacement file doesn't have that many pages.")
        };
        ParamDialog::new(REPLACE, tl!("Replace Pages"), params).ok_enabled(fits).footer_note(note).values(Bind::bound(fields))
    }
}

impl PdfCraftApp {
    /// Opens the dialog `key`; `seeds` are this open's facts, which win over the values the dialog remembers.
    fn open_page_dialog(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        seeds: Vec<(&'static str, FieldValue)>,
        build: impl for<'b> Fn(&'b mut DialogFields) -> ParamDialog<'b> + Send + 'static,
    ) {
        let mut dialog = HostedParamDialog::new(ctx, key, DialogFields::new(), build);
        for (field, value) in seeds {
            dialog.set_field(field, value);
        }
        dialogs::host::open(self, dialog);
    }

    fn split_facts(&self) -> Option<SplitFacts> {
        let (i, id) = self.active_ids()?;
        let count = self.session.get(id)?.info.pages.len();
        let cuts = self.views[i].selected.items.iter().copied().filter(|p| *p > 0).collect();
        let marks = self.session.bookmark_splits(id).into_iter().map(|m| m.0).collect();
        Some(SplitFacts { count, cuts, marks })
    }

    /// Show Split; `before_selected` opens it on the cuts before the selected pages when there are any.
    pub fn open_split(&mut self, ctx: &egui::Context, before_selected: bool) {
        let Some(facts) = self.split_facts() else { return };
        let mut seeds = Vec::new();
        if before_selected && !facts.cuts.is_empty() {
            seeds.push(("mode", FieldValue::from("selection")));
        }
        self.open_page_dialog(ctx, SPLIT, seeds, move |fields| facts.dialog(fields));
    }

    /// Show Extract pages, its file name the document's (#737) and no page ranges typed, so it takes the selected
    /// pages until some are (#3593).
    pub fn open_extract(&mut self, ctx: &egui::Context) {
        let Some((i, id)) = self.active_ids() else { return };
        let name = self.session.get(id).map(|d| strip_pdf(&d.name).to_string()).unwrap_or_default();
        let facts = ExtractFacts { selected: self.views[i].target_pages(), count: self.views[i].page_count() };
        self.open_page_dialog(ctx, EXTRACT, vec![("name", FieldValue::from(name))], move |fields| facts.dialog(fields));
    }

    /// Show Rotate Pages, on the selected pages when there are any, else on all.
    pub fn open_rotate(&mut self, ctx: &egui::Context) {
        let Some((i, id)) = self.active_ids() else { return };
        let count = self.session.get(id).map_or(1, |d| d.info.pages.len());
        let current = self.views[i].current();
        let scope = if self.views[i].selected.items.is_empty() { PageScope::All } else { PageScope::Selection };
        let range = PageRangeOptions::field_value(&PageRange { scope, ..PageRange::default() });
        self.open_page_dialog(ctx, ROTATE, vec![("pages", range)], move |fields| rotate_dialog(fields, count, current));
    }

    /// Show Adjust Page Sizes, on the selected pages when there are any, else on all.
    pub fn open_resize(&mut self, ctx: &egui::Context) {
        let Some((i, id)) = self.active_ids() else { return };
        let count = self.session.get(id).map_or(1, |d| d.info.pages.len());
        let current = self.views[i].current();
        let scope = if self.views[i].selected.items.is_empty() { PageScope::All } else { PageScope::Selection };
        let range = PageRangeOptions::field_value(&PageRange { scope, ..PageRange::default() });
        let unit = FieldValue::from(unit_id(self.units).to_string());
        self.open_page_dialog(ctx, RESIZE, vec![("pages", range), ("unit", unit)], move |fields| resize_dialog(fields, count, current));
    }

    /// Show Step and Repeat, on the selected pages when there are any, else on all.
    pub fn open_repeat(&mut self, ctx: &egui::Context) {
        let Some((i, id)) = self.active_ids() else { return };
        let count = self.session.get(id).map_or(1, |d| d.info.pages.len());
        let current = self.views[i].current();
        let scope = if self.views[i].selected.items.is_empty() { PageScope::All } else { PageScope::Selection };
        let range = PageRangeOptions::field_value(&PageRange { scope, ..PageRange::default() });
        let unit = FieldValue::from(unit_id(self.units).to_string());
        self.open_page_dialog(ctx, REPEAT, vec![("pages", range), ("unit", unit)], move |fields| repeat_dialog(fields, count, current));
    }

    /// Show Tile, on the selected pages when there are any, else on all.
    pub fn open_tile(&mut self, ctx: &egui::Context) {
        let Some((i, id)) = self.active_ids() else { return };
        let count = self.session.get(id).map_or(1, |d| d.info.pages.len());
        let current = self.views[i].current();
        let scope = if self.views[i].selected.items.is_empty() { PageScope::All } else { PageScope::Selection };
        let range = PageRangeOptions::field_value(&PageRange { scope, ..PageRange::default() });
        let unit = FieldValue::from(unit_id(self.units).to_string());
        self.open_page_dialog(ctx, TILE, vec![("pages", range), ("unit", unit)], move |fields| tile_dialog(fields, count, current));
    }

    /// Show Shuffle Even/Odd Pages for the active document.
    pub fn open_shuffle(&mut self, ctx: &egui::Context) {
        self.open_page_dialog(ctx, SHUFFLE, Vec::new(), shuffle_dialog);
    }

    /// Show Join Two Pages for the current page and the next.
    pub fn open_join(&mut self, ctx: &egui::Context) {
        let Some((i, id)) = self.active_ids() else { return };
        let count = self.session.get(id).map_or(1, |d| d.info.pages.len());
        let current = self.views[i].current();
        self.open_page_dialog(ctx, JOIN, Vec::new(), move |fields| join_dialog(fields, count, current));
    }

    /// Show Trim and Shift, on the selected pages when there are any, else on all.
    pub fn open_trim(&mut self, ctx: &egui::Context) {
        let Some((i, id)) = self.active_ids() else { return };
        let count = self.session.get(id).map_or(1, |d| d.info.pages.len());
        let current = self.views[i].current();
        let scope = if self.views[i].selected.items.is_empty() { PageScope::All } else { PageScope::Selection };
        let range = PageRangeOptions::field_value(&PageRange { scope, ..PageRange::default() });
        let unit = FieldValue::from(unit_id(self.units).to_string());
        self.open_page_dialog(ctx, TRIM, vec![("pages", range), ("unit", unit)], move |fields| trim_dialog(fields, count, current));
    }
    /// Show Number pages over the selected pages (or the current one).
    pub fn open_number_pages(&mut self, ctx: &egui::Context) {
        let Some((i, id)) = self.active_ids() else { return };
        let count = self.session.get(id).map_or(1, |d| d.info.pages.len());
        let v = &self.views[i];
        let pages: Vec<usize> = if v.selected.items.is_empty() { vec![v.current()] } else { v.selected.items.clone() };
        let (lo, hi) = (pages.iter().min().copied().unwrap_or(0), pages.iter().max().copied().unwrap_or(0));
        let seeds = vec![("from", FieldValue::from((lo + 1) as i64)), ("to", FieldValue::from((hi + 1) as i64))];
        self.open_page_dialog(ctx, NUMBER, seeds, move |fields| number_dialog(fields, count));
    }

    /// Open the Replace Pages dialog for `bytes`, replacing the selection (or the current page).
    pub fn start_replace(&mut self, ctx: &egui::Context, name: String, bytes: Vec<u8>) {
        let Some((i, id)) = self.active_ids() else { return };
        let bytes = Arc::new(bytes);
        let src_pages = match self.session.replace_source(id, &name, &bytes) {
            Ok(n) => n,
            Err(e) => {
                self.notify_fmt("Couldn't use {name}: {e}", &[("name", &name), ("e", &e.to_string())]);
                return;
            }
        };
        let count = self.session.get(id).map_or(1, |d| d.info.pages.len());
        let pages = self.views[i].target_pages();
        let opening = (pages.first().map_or(1, |p| p + 1), pages.last().map_or(1, |p| p + 1));
        let target = self.pick_target(Some(id));
        let source = Arc::new(ReplaceSource { name, bytes, src_pages, count, pages, opening, target });
        let seeds =
            vec![("from", FieldValue::from(opening.0 as i64)), ("to", FieldValue::from(opening.1 as i64)), ("src_from", FieldValue::from(1i64))];
        self.replace_source = Some(source.clone());
        self.open_page_dialog(ctx, REPLACE, seeds, move |fields| source.dialog(fields));
    }

    /// The answer of the dialog `key` once it finished with OK; Cancel and a dialog still open give `None`.
    fn answered(&mut self, ctx: &egui::Context, key: &str) -> Option<ParamResult> {
        match self.dialogs.take_by_id::<HostedParamDialog>(dialog_id(key))? {
            DialogResult::Ok(result) => {
                result.remember(ctx);
                Some(result)
            }
            _ => None,
        }
    }

    /// Applies the page dialogs that finished this pass; called by the dialog host's pass.
    pub(crate) fn page_dialogs_pass(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.answered(ctx, SPLIT)
            && let Some(facts) = self.split_facts()
        {
            let plan = facts.plan(&result.fields);
            self.split_active(ctx, &plan);
        }
        if let Some(result) = self.answered(ctx, EXTRACT) {
            let f = &result.fields;
            self.extract_selection(
                ctx,
                ExtractOptions {
                    separate: f.bool("separate").unwrap_or(false),
                    delete: f.bool("delete").unwrap_or(false),
                    name: f.text("name").unwrap_or_default().to_string(),
                    pages: f.text("pages").unwrap_or_default().to_string(),
                },
            );
        }
        if let Some(result) = self.answered(ctx, ROTATE)
            && let Some(range) = PageRangeOptions::value(&result.fields, "pages")
            && let Some((i, id)) = self.active_ids()
        {
            let count = self.session.get(id).map_or(0, |d| d.info.pages.len());
            let base = range.pages(count, self.views[i].current(), &self.views[i].target_pages());

            self.rotate_pages(ctx, degrees_of(&result.fields), base, parity_of(range.subset), orientation_of(&result.fields));
        }
        if let Some(result) = self.answered(ctx, RESIZE)
            && let Some(range) = PageRangeOptions::value(&result.fields, "pages")
            && let Some((i, id)) = self.active_ids()
        {
            let count = self.session.get(id).map_or(0, |d| d.info.pages.len());
            let pages = range.pages(count, self.views[i].current(), &self.views[i].target_pages());
            let (width, height) = resize_target(&result.fields);
            let options = ResizeOptions {
                width,
                height,
                mode: resize_mode_of(&result.fields),
                rotation: resize_rotation_of(&result.fields),
                enlarge: result.fields.bool("enlarge").unwrap_or(true),
                shrink: result.fields.bool("shrink").unwrap_or(true),
                verify: result.fields.bool("verify").unwrap_or(false),
                percent: (result.fields.text("size") == Some("percent")).then(|| result.fields.number("percentage").unwrap_or(100.0)),
            };
            self.apply_edit(ctx, Edit::ResizePages { pages, options });
        }
        if let Some(result) = self.answered(ctx, REPEAT)
            && let Some(range) = PageRangeOptions::value(&result.fields, "pages")
            && let Some((i, id)) = self.active_ids()
        {
            let count = self.session.get(id).map_or(0, |d| d.info.pages.len());
            let pages = range.pages(count, self.views[i].current(), &self.views[i].target_pages());
            let (width, height) = repeat_sheet(&result.fields);
            let options = pdfcraft_organize::RepeatOptions {
                sheet: (width, height),
                columns: usize::try_from(result.fields.int("columns").unwrap_or(2).max(1)).unwrap_or(1),
                rows: usize::try_from(result.fields.int("rows").unwrap_or(2).max(1)).unwrap_or(1),
                gap: (result.fields.number("gap_x").unwrap_or(10.0), result.fields.number("gap_y").unwrap_or(10.0)),
                margin: result.fields.number("margin").unwrap_or(10.0),
                center: result.fields.bool("center").unwrap_or(true),
                crop: result.fields.bool("crop").unwrap_or(false),
                marks: result.fields.bool("marks").unwrap_or(false),
            };
            self.apply_edit(ctx, Edit::RepeatPages { pages, options });
        }
        if let Some(result) = self.answered(ctx, SHUFFLE) {
            let options = pdfcraft_organize::ShuffleOptions {
                mode: match result.fields.text("mode").unwrap_or("keep") {
                    "odds_first" => pdfcraft_organize::ShuffleMode::OddsFirst,
                    _ => pdfcraft_organize::ShuffleMode::Keep,
                },
                reverse_evens: result.fields.bool("reverse_evens").unwrap_or(false),
                upside_down: result.fields.bool("upside_down").unwrap_or(false),
            };
            if options != pdfcraft_organize::ShuffleOptions::default() {
                self.apply_edit(ctx, Edit::ShufflePages { options });
            }
        }
        if let Some(result) = self.answered(ctx, JOIN)
            && let (Some(first), Some(second)) = (result.fields.int("first"), result.fields.int("second"))
            && first != second
            && first >= 1
            && second >= 1
        {
            self.apply_edit(ctx, Edit::JoinPages { first: first as usize - 1, second: second as usize - 1 });
        }

        if let Some(result) = self.answered(ctx, TRIM)
            && let Some(range) = PageRangeOptions::value(&result.fields, "pages")
            && let Some((i, id)) = self.active_ids()
        {
            let count = self.session.get(id).map_or(0, |d| d.info.pages.len());
            let pages = range.pages(count, self.views[i].current(), &self.views[i].target_pages());
            let options = trim_options(&result.fields);
            if options.trim != pdfcraft_organize::Trim::None || options.shift != (0.0, 0.0) {
                self.apply_edit(ctx, Edit::TrimShiftPages { pages, options });
            }
        }
        if let Some(result) = self.answered(ctx, TILE)
            && let Some(range) = PageRangeOptions::value(&result.fields, "pages")
            && let Some((i, id)) = self.active_ids()
        {
            let count = self.session.get(id).map_or(0, |d| d.info.pages.len());
            let pages = range.pages(count, self.views[i].current(), &self.views[i].target_pages());
            if !pages.is_empty() {
                self.apply_edit(ctx, Edit::TilePages { pages, options: tile_options(&result.fields) });
            }
        }
        if let Some(result) = self.answered(ctx, NUMBER) {
            let (from, to) = span(&result.fields);
            self.apply_edit(
                ctx,
                Edit::NumberPages {
                    from: from - 1,
                    to: to.max(from) - 1,
                    style: style_of(&result.fields),
                    prefix: result.fields.text("prefix").unwrap_or_default().to_string(),
                    first: result.fields.int("start").map_or(1, |n| n.max(1) as u32),
                },
            );
        }
        if let Some(done) = self.dialogs.take_by_id::<HostedParamDialog>(dialog_id(REPLACE)) {
            let source = self.replace_source.take();
            if let (DialogResult::Ok(result), Some(source)) = (done, source)
                // The pages belong to the document the dialog was opened on (#167).
                && self.still_pick_target(source.target)
            {
                let pages = source.pages(&result.fields);
                let src_from = result.fields.int("src_from").map_or(1, |s| s.max(1) as usize);
                let n = pages.len();
                self.apply_edit(
                    ctx,
                    Edit::ReplacePages {
                        pages,
                        name: source.name.clone(),
                        bytes: source.bytes.clone(),
                        src_pages: (src_from - 1..src_from - 1 + n).collect(),
                    },
                );
            }
        }
    }
}
