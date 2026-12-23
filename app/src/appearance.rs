//! Shared matte palette. All components consume GPUI theme roles, not per-control colors.
use gpui_kit::{App, component::Theme, rgb};
pub fn apply(cx: &mut App) {
    Theme::update(cx, |theme| {
        let c = &mut theme.colors;
        let dark = theme.mode.is_dark();
        let (
            bg,
            fg,
            border,
            muted,
            secondary,
            muted_fg,
            button,
            hover,
            active,
            primary,
            primary_hover,
            primary_active,
            ring,
        ) = if dark {
            (
                0x202126, 0xf2f2f4, 0x383a41, 0x191a1e, 0x2a2b31, 0xafb1bb, 0x2d2e35, 0x373942,
                0x424650, 0xb9d5ff, 0xccdfff, 0xa8c6f2, 0xb9d5ff,
            )
        } else {
            (
                0xfafafa, 0x25262b, 0xdedee3, 0xf2f2f4, 0xededf0, 0x626570, 0xffffff, 0xeaecef,
                0xdde0e6, 0x335786, 0x2c4e7a, 0x223f64, 0x365e93,
            )
        };
        macro_rules! col {
            ($name:ident,$v:expr) => {
                c.$name = rgb($v).into();
            };
        }
        col!(background, bg);
        col!(foreground, fg);
        col!(border, border);
        col!(input, border);
        col!(muted, muted);
        col!(muted_foreground, muted_fg);
        col!(secondary, secondary);
        col!(secondary_foreground, fg);
        col!(secondary_hover, hover);
        col!(secondary_active, active);
        col!(button, button);
        col!(button_foreground, fg);
        col!(button_hover, hover);
        col!(button_active, active);
        col!(primary, primary);
        col!(primary_foreground, if dark { 0x172437 } else { 0xffffff });
        col!(primary_hover, primary_hover);
        col!(primary_active, primary_active);
        col!(button_primary, if dark { 0x303c4d } else { 0xe4edf9 });
        col!(
            button_primary_foreground,
            if dark { 0xd8e8ff } else { 0x26456c }
        );
        col!(button_primary_hover, if dark { 0x3c4b60 } else { 0xd4e3f6 });
        col!(
            button_primary_active,
            if dark { 0x283444 } else { 0xc6d8ee }
        );
        col!(ring, ring);
        col!(caret, ring);
        col!(popover, button);
        col!(popover_foreground, fg);
    });
}
