//! Help ▸ About: the framework's hosted About dialog over the app's info and the baked credits.

use craft::ui::patterns::form_dialogs::{AboutImage, AboutInfo, AboutTab, HostedAbout};

use crate::PdfCraftApp;

/// The KarmaPDF mark, drawn through the framework's SVG picture.
const MARK: &[u8] = include_bytes!("../../../../docs/brand/karmapdf-mark.svg");

/// What the About tab shows: KarmaPDF's name, blurb and version, and the project link.
fn info() -> AboutInfo {
    AboutInfo::new(
        "KarmaPDF",
        tl!("An open-source PDF workbench for print shops, prepared for INK&CO. Built on KarmaPDF (Apache-2.0) and modified for this shop."),
        pdfcraft_engine::build_info::version(),
    )
    .mark(AboutImage::svg("KarmaPDF", MARK))
    .built_with("Rendering: hayro (bootstrap) · UI: egui · Icons: Lucide (ISC) · Fonts: Inter, JetBrains Mono, Dancing Script (OFL)")
}

impl PdfCraftApp {
    /// Opens the About window on `tab` (Help ▸ About, `help.about`).
    pub(crate) fn open_about(&mut self, tab: AboutTab) {
        crate::dialogs::host::open(self, HostedAbout::new(info(), crate::credits_data::credits()).tab(tab));
    }

    /// Opens the link the user activated in the About window, the way the `help.*` link commands do.
    pub(crate) fn about_pass(&mut self, _ctx: &egui::Context) {
        let Some(url) = self.dialogs.get_mut::<HostedAbout>().and_then(HostedAbout::take_link) else {
            return;
        };
        self.open_url(&url);
    }
}

