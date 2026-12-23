use super::*;

// Scheme::key is part of saved profiles and settings.
pub(crate) fn scheme_label(scheme: Scheme) -> &'static str {
    match scheme {
        Scheme::Theme => "terminal.colors.theme",
        Scheme::Light => "terminal.colors.light",
        Scheme::Dark => "terminal.colors.dark",
        Scheme::Green => "terminal.colors.green",
        Scheme::Amber => "terminal.colors.amber",
        Scheme::SolarizedLight => "terminal.colors.solarized_light",
        Scheme::SolarizedDark => "terminal.colors.solarized_dark",
        Scheme::Custom(_) => "terminal.colors.custom",
    }
}
