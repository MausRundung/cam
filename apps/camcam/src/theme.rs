//! Visual language: neutral zinc palette, Segoe UI text, Phosphor Duotone icons.

#![allow(dead_code)]

use std::sync::Arc;

use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect, Response, Sense,
    Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};

pub const BG: Color32 = Color32::from_rgb(0x0A, 0x0A, 0x0B);
pub const SURFACE: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x20);
pub const BORDER: Color32 = Color32::from_rgb(0x2A, 0x2A, 0x2F);
pub const INK: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF5);
pub const MUTED: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xAA);
pub const ACCENT: Color32 = Color32::from_rgb(0xE4, 0xE4, 0xE7);
pub const FIELD: Color32 = Color32::from_rgb(0x0F, 0x0F, 0x11);
pub const GREEN: Color32 = Color32::from_rgb(0x4A, 0xDE, 0x80);
pub const RED: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);
pub const AMBER: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
pub const BRAND_PINK: Color32 = Color32::from_rgb(0xDE, 0x00, 0x78);
pub const BRAND_BLUE: Color32 = Color32::from_rgb(0x37, 0x58, 0xFF);
pub const BRAND_YELLOW: Color32 = Color32::from_rgb(0xFF, 0xC4, 0x25);
pub const BRAND_GREEN: Color32 = Color32::from_rgb(0x4F, 0xAA, 0x34);

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe".to_owned(), Arc::new(FontData::from_owned(bytes)));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "segoe".to_owned());
        }
    }
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf"))
    {
        fonts
            .font_data
            .insert("segoe-bold".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts.families.insert(
            FontFamily::Name("bold".into()),
            vec!["segoe-bold".to_owned(), "segoe".to_owned()],
        );
    }
    // Phosphor Icons (MIT). The duotone font is a two-codepoint icon set:
    // a fill layer plus a detail layer drawn on top.
    fonts.font_data.insert(
        "phosphor".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/icons/Phosphor.ttf"
        ))),
    );
    fonts.font_data.insert(
        "phosphor-duotone".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/icons/Phosphor-Duotone.ttf"
        ))),
    );
    fonts.families.insert(
        FontFamily::Name("ph".into()),
        vec!["phosphor".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name("ph-duotone".into()),
        vec!["phosphor-duotone".to_owned()],
    );
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    let visuals = &mut style.visuals;
    visuals.dark_mode = true;
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = FIELD;
    visuals.faint_bg_color = SURFACE;
    visuals.override_text_color = Some(INK);
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.22);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, INK);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);
    visuals.widgets.inactive.bg_fill = SURFACE_HI;
    visuals.widgets.inactive.weak_bg_fill = SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, INK);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x27, 0x27, 0x2C);
    visuals.widgets.hovered.weak_bg_fill = visuals.widgets.hovered.bg_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x3F, 0x3F, 0x46));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, INK);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.bg_fill = Color32::from_rgb(0x2E, 0x2E, 0x33);
    visuals.widgets.active.weak_bg_fill = visuals.widgets.active.bg_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x52, 0x52, 0x5B));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, INK);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.widgets.open.bg_fill = SURFACE_HI;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };

    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.combo_width = 260.0;

    let bold = FontFamily::Name("bold".into());
    style.text_styles = [
        (TextStyle::Heading, FontId::new(21.0, bold.clone())),
        (TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace)),
    ]
    .into();
    ctx.set_style(style);
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Single recessed surface used for meters and log views.
pub fn inset_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 10))
}

/// Floating surface for menus and toasts.
pub fn popover_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .shadow(egui::epaint::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(110),
        })
}

/// Dim layer painted behind modals.
pub const BACKDROP: Color32 = Color32::from_black_alpha(120);

/// Shared dialog card: flat surface, generous padding, soft drop shadow.
pub fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(20))
        .shadow(egui::epaint::Shadow {
            offset: [0, 16],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(150),
        })
}

fn modal_close_button(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), Color32::from_white_alpha(12));
    }
    paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(12.0)),
        Icon::Close,
        if response.hovered() { INK } else { MUTED },
    );
    response
}

/// Dialog header: bold title with a close button on the right.
/// Returns true when the close button was clicked.
pub fn modal_header(ui: &mut Ui, title: &str) -> bool {
    let mut closed = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).font(bold(15.0)).color(INK));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if modal_close_button(ui).clicked() {
                closed = true;
            }
        });
    });
    ui.add_space(12.0);
    closed
}

/// Secondary caption line used under a dialog title or body copy.
pub fn modal_caption(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(11.0).color(MUTED));
}

pub fn section_label(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .size(9.5)
            .color(MUTED)
            .extra_letter_spacing(1.2),
    );
}

pub fn divider(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, BORDER),
    );
}

pub fn key_value(ui: &mut Ui, key: &str, value: impl Into<String>) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(92.0, 16.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(egui::RichText::new(key).size(11.0).color(MUTED));
            },
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(value.into())
                    .size(11.5)
                    .color(INK),
            )
            .truncate(),
        );
    });
}

/// KPI tile: label with accent dot, large value and a short accent caption.
pub fn metric_card(ui: &mut Ui, width: f32, label: &str, value: &str, sub: &str, accent: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 92.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), SURFACE);
    let inner = rect.shrink2(vec2(14.0, 10.0));
    let dot = Rect::from_center_size(
        pos2(inner.left() + 3.0, inner.top() + 5.0),
        Vec2::splat(6.0),
    );
    painter.circle_filled(dot.center(), 3.0, accent);
    painter.text(
        pos2(inner.left() + 12.0, inner.top() + 5.0),
        Align2::LEFT_CENTER,
        label.to_uppercase(),
        FontId::new(9.0, FontFamily::Proportional),
        MUTED,
    );
    painter.text(
        pos2(inner.left(), inner.top() + 22.0),
        Align2::LEFT_TOP,
        value,
        bold(22.0),
        INK,
    );
    painter.text(
        pos2(inner.left(), rect.bottom() - 9.0),
        Align2::LEFT_BOTTOM,
        sub,
        FontId::new(9.5, FontFamily::Proportional),
        accent.gamma_multiply(0.85),
    );
}

/// Small neutral badge (shadcn badge).
pub fn chip(ui: &mut Ui, text: &str, text_color: Color32, dot: Option<Color32>) -> Response {
    let font = FontId::new(10.5, FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), text_color);
    let dot_width = if dot.is_some() { 11.0 } else { 0.0 };
    let size = vec2(galley.size().x + 16.0 + dot_width, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(4),
        SURFACE_HI,
        Stroke::new(1.0_f32, BORDER),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 8.0;
    if let Some(color) = dot {
        painter.circle_filled(pos2(x + 3.5, rect.center().y), 3.0, color);
        x += 11.0;
    }
    painter.galley(
        pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    response
}

pub fn chip_button(ui: &mut Ui, text: &str) -> Response {
    chip_button_active(ui, text, false)
}

pub fn chip_button_active(ui: &mut Ui, text: &str, active: bool) -> Response {
    let font = FontId::new(11.0, FontFamily::Proportional);
    let ink = if active { Color32::from_rgb(0x14, 0x14, 0x16) } else { INK };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), ink);
    let size = vec2(galley.size().x + 20.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(6),
        if active {
            ACCENT
        } else if hovered {
            Color32::from_rgb(0x27, 0x27, 0x2C)
        } else {
            SURFACE_HI
        },
        Stroke::new(1.0_f32, if active { ACCENT } else { BORDER }),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    response
}

pub fn avatar(ui: &mut Ui, size: f32, initials: &str, hue_seed: u64) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let top = match hue_seed % 4 {
        0 => Color32::from_rgb(0x2E, 0x2E, 0x33),
        1 => Color32::from_rgb(0x26, 0x26, 0x2B),
        2 => Color32::from_rgb(0x33, 0x33, 0x39),
        _ => Color32::from_rgb(0x22, 0x22, 0x27),
    };
    let painter = ui.painter();
    painter.circle_filled(rect.center(), size / 2.0, top);
    painter.circle_stroke(
        rect.center(),
        size / 2.0,
        Stroke::new(1.0_f32, BORDER),
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        initials,
        bold(size * 0.34),
        INK,
    );
    response
}

/// Avatar filled with a contact accent color.
pub fn avatar_colored(ui: &mut Ui, size: f32, initials: &str, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter();
    painter.circle_filled(rect.center(), size / 2.0, color);
    painter.circle_stroke(
        rect.center(),
        size / 2.0,
        Stroke::new(1.0_f32, color.gamma_multiply(0.8)),
    );
    let luminance = 0.299 * f32::from(color.r())
        + 0.587 * f32::from(color.g())
        + 0.114 * f32::from(color.b());
    let ink = if luminance > 150.0 {
        Color32::from_rgb(0x14, 0x14, 0x16)
    } else {
        Color32::from_rgb(0xF4, 0xF4, 0xF5)
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        initials,
        bold(size * 0.36),
        ink,
    );
    response
}

/// Small painted vector icons (no fonts, no emoji).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Dialpad,
    Contacts,
    Log,
    Gear,
    Keypad,
    Phone,
    PhoneDown,
    Hold,
    Play,
    Message,
    Mute,
    Stats,
    Transfer,
    Record,
    Conference,
    Panel,
    Minimize,
    Maximize,
    Restore,
    Close,
    Pin,
    PopOut,
    Edit,
    Trash,
}

impl Icon {
    /// Phosphor Duotone glyph pair: (fill layer, detail layer).
    fn glyphs(self) -> (u32, u32) {
        match self {
            Icon::Dialpad => (0xe1fc, 0xe1fd),
            Icon::Contacts => (0xe4d6, 0xe4d7),
            Icon::Log => (0xe1a0, 0xe1a1),
            Icon::Gear => (0xe272, 0xe273),
            Icon::Keypad => (0xe296, 0xe297),
            Icon::Phone => (0xe3b8, 0xe3b9),
            Icon::PhoneDown => (0xe3bc, 0xe3bd),
            Icon::Hold => (0xe39e, 0xe39f),
            Icon::Play => (0xe3d0, 0xe3d1),
            Icon::Message => (0xe16e, 0xe16f),
            Icon::Mute => (0xe328, 0xe329),
            Icon::Stats => (0xe156, 0xe157),
            Icon::Transfer => (0xe026, 0xe027),
            Icon::Record => (0xe3ee, 0xe3f3),
            Icon::Conference => (0xe68e, 0xe68f),
            Icon::Panel => (0xec24, 0xec25),
            Icon::Minimize => (0xe32a, 0xe32b),
            Icon::Maximize => (0xe45e, 0xe45f),
            Icon::Restore => (0xe1ca, 0xe1cb),
            Icon::Close => (0xe4f6, 0xe4f7),
            Icon::Pin => (0xe3e2, 0xe3e3),
            Icon::PopOut => (0xe0f6, 0xe0f7),
            Icon::Edit => (0xe3b4, 0xe3b5),
            Icon::Trash => (0xe4a8, 0xe4a9),
        }
    }
}

/// Phosphor Duotone rendering: a translucent fill layer plus the solid detail.
pub fn paint_icon(painter: &egui::Painter, rect: egui::Rect, icon: Icon, color: Color32) {
    let (fill, detail) = icon.glyphs();
    let size = rect.width().min(rect.height()) * 0.96;
    let family = FontFamily::Name("ph-duotone".into());
    if let Some(glyph) = char::from_u32(fill) {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::new(size, family.clone()),
            color.gamma_multiply(0.22),
        );
    }
    if let Some(glyph) = char::from_u32(detail) {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::new(size, family),
            color,
        );
    }
}

/// Flat, square title-bar button (minimize / maximize / close).
pub fn window_button(ui: &mut Ui, icon: Icon, danger: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(38.0, 26.0), Sense::click());
    let hovered = response.hovered();
    if hovered {
        let fill = if danger {
            RED.gamma_multiply(0.85)
        } else {
            Color32::from_white_alpha(16)
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), fill);
    }
    let color = if hovered {
        if danger {
            Color32::from_rgb(0x18, 0x05, 0x05)
        } else {
            INK
        }
    } else {
        MUTED
    };
    paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(13.0)),
        icon,
        color,
    );
    response
}

/// Square icon button used in chrome and toolbars.
pub fn icon_button(ui: &mut Ui, size: f32, icon: Icon, active: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = response.hovered();
    if active || hovered {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            if active {
                SURFACE_HI
            } else {
                Color32::from_white_alpha(12)
            },
        );
    }
    paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(size * 0.5)),
        icon,
        if active { INK } else if hovered { INK } else { MUTED },
    );
    response
}

/// Icon button for call actions. Pass `corner = diameter / 2.0` for a circle,
/// or a tile radius to match neighbouring rounded controls.
pub fn round_button(
    ui: &mut Ui,
    diameter: f32,
    corner: f32,
    fill: Color32,
    icon: Icon,
    icon_color: Color32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    let radius = CornerRadius::same(corner.round().clamp(0.0, 255.0) as u8);
    if hovered {
        painter.rect_filled(
            rect.expand(3.0),
            CornerRadius::same((radius.nw as f32 + 3.0).min(255.0) as u8),
            fill.gamma_multiply(0.22),
        );
    }
    painter.rect_filled(rect, radius, fill);
    paint_icon(
        painter,
        egui::Rect::from_center_size(rect.center(), Vec2::splat(diameter * 0.42)),
        icon,
        icon_color,
    );
    response
}

fn button_galley(ui: &Ui, label: &str, color: Color32) -> Arc<egui::Galley> {
    ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::new(12.5, FontFamily::Proportional),
        color,
    )
}

pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    primary_button_enabled(ui, label, true)
}

pub fn primary_button_enabled(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let text_color = if enabled { BG } else { MUTED };
    let galley = button_galley(ui, label, text_color);
    let size = vec2(galley.size().x + 24.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hovered = response.hovered() && enabled;
    let painter = ui.painter();
    let fill = if !enabled {
        SURFACE_HI
    } else if hovered {
        Color32::WHITE
    } else {
        INK
    };
    painter.rect(
        rect,
        CornerRadius::same(6),
        fill,
        Stroke::NONE,
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text_color,
    );
    response
}

/// Paired header action with a fixed footprint, so a primary button and a
/// toggle render at identical dimensions regardless of label length.
pub fn action_button(ui: &mut Ui, label: &str, primary: bool, active: bool) -> Response {
    let text_color = if primary || active { BG } else { INK };
    let galley = button_galley(ui, label, text_color);
    let (rect, response) = ui.allocate_exact_size(vec2(88.0, 30.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    let fill = if primary {
        if hovered { Color32::WHITE } else { INK }
    } else if active {
        ACCENT
    } else if hovered {
        Color32::from_rgb(0x27, 0x27, 0x2C)
    } else {
        SURFACE_HI
    };
    let stroke = if primary || active {
        Stroke::NONE
    } else {
        Stroke::new(1.0_f32, BORDER)
    };
    painter.rect(rect, CornerRadius::same(6), fill, stroke, StrokeKind::Inside);
    painter.galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text_color,
    );
    response
}

pub fn secondary_button(ui: &mut Ui, label: &str) -> Response {
    let galley = button_galley(ui, label, INK);
    let size = vec2(galley.size().x + 22.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(6),
        if hovered { SURFACE_HI } else { Color32::TRANSPARENT },
        Stroke::new(1.0_f32, BORDER),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        INK,
    );
    response
}

pub fn text_button(ui: &mut Ui, label: &str) -> Response {
    let galley = button_galley(ui, label, MUTED);
    let size = vec2(galley.size().x + 12.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), SURFACE_HI);
    }
    ui.painter().galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        if hovered { INK } else { MUTED },
    );
    response
}

/// Vertical icon + caption tile used on the call stage.
pub fn action_tile(ui: &mut Ui, icon: Icon, label: &str, active: bool, danger: bool) -> Response {
    let width = 58.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 56.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    if active || hovered {
        painter.rect(
            rect,
            CornerRadius::same(6),
            if active { SURFACE_HI } else { Color32::from_white_alpha(8) },
            Stroke::NONE,
            StrokeKind::Inside,
        );
    }
    let icon_color = if danger {
        RED
    } else if active || hovered {
        INK
    } else {
        MUTED
    };
    paint_icon(
        painter,
        egui::Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 22.0),
            Vec2::splat(20.0),
        ),
        icon,
        icon_color,
    );
    painter.text(
        pos2(rect.center().x, rect.bottom() - 13.0),
        Align2::CENTER_CENTER,
        label,
        FontId::new(10.5, FontFamily::Proportional),
        if danger {
            RED
        } else if active {
            INK
        } else {
            MUTED
        },
    );
    response
}

/// shadcn-style switch, returns the response.
pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(34.0, 19.0), Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    let painter = ui.painter();
    let track = if *on { INK } else { SURFACE_HI };
    painter.rect(
        rect,
        CornerRadius::same(10),
        track,
        Stroke::new(1.0_f32, if *on { INK } else { BORDER }),
        StrokeKind::Inside,
    );
    let knob_x = if *on {
        rect.right() - 9.5
    } else {
        rect.left() + 9.5
    };
    painter.circle_filled(pos2(knob_x, rect.center().y), 7.0, if *on { BG } else { MUTED });
    response
}

/// Label + switch row.
pub fn switch_row(ui: &mut Ui, label: &str, on: &mut bool) -> Response {
    let mut response = None;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(12.5));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            response = Some(switch(ui, on));
        });
    });
    response.unwrap_or_else(|| ui.allocate_response(Vec2::ZERO, Sense::hover()))
}

/// Two-state (or n-state) segmented control. Returns the clicked index.
pub fn segmented(ui: &mut Ui, options: &[&str], current: usize) -> Option<usize> {
    let mut widths = Vec::with_capacity(options.len());
    for option in options {
        let galley = ui.painter().layout_no_wrap(
            (*option).to_owned(),
            FontId::new(11.5, FontFamily::Proportional),
            INK,
        );
        widths.push(galley.size().x + 20.0);
    }
    let height = 26.0;
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(6),
        FIELD,
        Stroke::new(1.0_f32, BORDER),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 2.0;
    let mut clicked = None;
    for (index, option) in options.iter().enumerate() {
        let item = egui::Rect::from_min_size(
            pos2(x, rect.top() + 2.0),
            vec2(widths[index], height - 4.0),
        );
        let response = ui.interact(item, ui.id().with(("seg", index)), Sense::click());
        if response.clicked() {
            clicked = Some(index);
        }
        if index == current {
            painter.rect_filled(item, CornerRadius::same(4), SURFACE_HI);
        }
        painter.text(
            item.center(),
            Align2::CENTER_CENTER,
            *option,
            FontId::new(11.5, FontFamily::Proportional),
            if index == current {
                INK
            } else if response.hovered() {
                INK
            } else {
                MUTED
            },
        );
        x += widths[index];
    }
    clicked
}

pub fn input(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    password: bool,
    width: Option<f32>,
    height: f32,
) -> Response {
    let width = width.unwrap_or_else(|| ui.available_width());
    let inner_width = (width - 20.0).max(40.0);
    egui::Frame::new()
        .fill(SURFACE_HI)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 0))
        .show(ui, |ui| {
            ui.set_width(inner_width);
            ui.add_sized(
                [inner_width, height],
                egui::TextEdit::singleline(value)
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .vertical_align(egui::Align::Center)
                    .hint_text(egui::RichText::new(hint).size(12.5).color(MUTED))
                    .password(password),
            )
        })
        .inner
}

pub fn input_multiline(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    height: f32,
) -> Response {
    egui::Frame::new()
        .fill(SURFACE_HI)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_sized(
                [ui.available_width(), height],
                egui::TextEdit::multiline(value)
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .hint_text(egui::RichText::new(hint).size(12.5).color(MUTED)),
            )
        })
        .inner
}
