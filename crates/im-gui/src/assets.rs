//! The assets of the app: the icons of gpui-component, such as the
//! arrow of the "Newest" button. Own icons come as bytes in `theme`.

/// The asset source for `Application::with_assets`.
pub fn assets() -> gpui_kit_assets::Assets {
    gpui_kit_assets::Assets
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AssetSource;

    #[test]
    fn the_component_icons_are_there() {
        let found = assets().load("icons/arrow-down.svg").unwrap();
        assert!(found.is_some_and(|svg| !svg.is_empty()));
    }
}
