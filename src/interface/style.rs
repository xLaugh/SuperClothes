//! Couleurs, police et petits éléments dessinés.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};
use std::cell::Cell;
use std::sync::Arc;

/// Couleurs d'un thème. Garder est bleu, retirer est brique : distincts aussi pour un daltonien.
pub struct Palette {
    /// Derrière les vêtements : gris moyen, lisible sous du noir comme sous du blanc.
    pub studio: [u8; 3],
    pub papier: Color32,
    pub papier_clair: Color32,
    pub survol: Color32,
    pub appui: Color32,
    pub filet: Color32,
    pub bord: Color32,
    pub encre: Color32,
    pub encre_douce: Color32,
    /// Texte secondaire posé sur un aplat d'encre.
    pub doux_sur_encre: Color32,
    /// En texte ou en trait, puis en aplat sous du blanc.
    pub garder: Color32,
    pub garder_plein: Color32,
    pub retirer: Color32,
    pub retirer_plein: Color32,
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

static BLANC: Palette = Palette {
    studio: [196, 194, 188],
    papier: c(238, 236, 230),
    papier_clair: c(250, 249, 246),
    survol: c(226, 222, 211),
    appui: c(208, 203, 190),
    filet: c(205, 202, 193),
    bord: c(160, 156, 146),
    encre: c(33, 31, 28),
    encre_douce: c(92, 88, 80),
    doux_sur_encre: c(205, 202, 193),
    garder: c(27, 79, 128),
    garder_plein: c(27, 79, 128),
    retirer: c(160, 55, 34),
    retirer_plein: c(160, 55, 34),
};

static NOIR: Palette = Palette {
    studio: [104, 102, 97],
    papier: c(20, 19, 18),
    papier_clair: c(34, 33, 30),
    survol: c(50, 48, 44),
    appui: c(70, 67, 61),
    filet: c(62, 59, 54),
    bord: c(112, 108, 100),
    encre: c(242, 240, 235),
    encre_douce: c(172, 167, 157),
    doux_sur_encre: c(92, 88, 80),
    garder: c(126, 176, 226),
    garder_plein: c(44, 104, 163),
    retirer: c(238, 142, 116),
    retirer_plein: c(178, 66, 43),
};

thread_local! {
    static SOMBRE: Cell<bool> = const { Cell::new(false) };
}

/// Palette du thème en cours. L'interface ne se dessine que sur un fil.
pub fn teinte() -> &'static Palette {
    if SOMBRE.get() {
        &NOIR
    } else {
        &BLANC
    }
}

pub fn fond_studio() -> Color32 {
    let [r, v, b] = teinte().studio;
    c(r, v, b)
}

pub fn installer(ctx: &egui::Context) {
    let mut polices = egui::FontDefinitions::default();
    // Bahnschrift est fournie avec Windows ; sans elle, la police d'egui prend le relais.
    if let Ok(o) = std::fs::read("C:/Windows/Fonts/bahnschrift.ttf") {
        polices.font_data.insert("bahnschrift".into(), Arc::new(egui::FontData::from_owned(o)));
        polices.families.entry(FontFamily::Proportional).or_default().insert(0, "bahnschrift".into());
    }
    ctx.set_fonts(polices);
}

pub fn appliquer(ctx: &egui::Context, sombre: bool) {
    SOMBRE.set(sombre);
    let t = teinte();
    let (theme, systeme) = match sombre {
        true => (egui::Theme::Dark, egui::SystemTheme::Dark),
        false => (egui::Theme::Light, egui::SystemTheme::Light),
    };
    ctx.set_theme(theme);
    // La barre de titre de Windows suit.
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(systeme));
    ctx.style_mut_of(theme, |s| {
        s.text_styles = [
            (TextStyle::Heading, 21.0),
            (TextStyle::Body, 14.5),
            (TextStyle::Button, 14.5),
            (TextStyle::Small, 12.5),
            (TextStyle::Monospace, 13.0),
        ]
        .map(|(t, n)| (t, FontId::proportional(n)))
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.button_padding = egui::vec2(11.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.animation_time = 0.0;
        let v = &mut s.visuals;
        v.panel_fill = t.papier;
        v.window_fill = t.papier_clair;
        v.extreme_bg_color = t.papier_clair;
        v.override_text_color = Some(t.encre);
        v.selection.bg_fill = t.appui;
        v.selection.stroke = Stroke::new(2.0, t.encre);
        v.window_corner_radius = CornerRadius::same(4);
        v.window_stroke = Stroke::new(1.0, if sombre { t.bord } else { t.encre });
        v.window_shadow = egui::Shadow::NONE;
        v.popup_shadow = egui::Shadow::NONE;
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        for (w, fond, trait_) in [
            (&mut v.widgets.noninteractive, t.papier, t.filet),
            (&mut v.widgets.inactive, t.papier_clair, t.bord),
            (&mut v.widgets.hovered, t.survol, t.encre),
            (&mut v.widgets.active, t.appui, t.encre),
            (&mut v.widgets.open, t.survol, t.encre),
        ] {
            w.bg_fill = fond;
            w.weak_bg_fill = fond;
            w.bg_stroke = Stroke::new(1.0, trait_);
            w.fg_stroke = Stroke::new(1.5, t.encre);
            w.corner_radius = CornerRadius::same(2);
            w.expansion = 0.0;
        }
    });
}

pub fn doux(t: impl Into<String>) -> egui::RichText {
    egui::RichText::new(t).color(teinte().encre_douce)
}

pub fn petit(t: impl Into<String>) -> egui::RichText {
    egui::RichText::new(t).color(teinte().encre_douce).size(12.5)
}

/// Bouton en aplat de couleur, pour garder et retirer.
pub fn plein(t: &str, couleur: Color32) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(t).color(Color32::WHITE)).fill(couleur).stroke(Stroke::NONE)
}

/// Bouton en aplat d'encre, réservé à l'action principale d'un écran.
pub fn principal(t: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(t).color(teinte().papier_clair)).fill(teinte().encre).stroke(Stroke::NONE)
}

/// Bouton d'un groupe où un seul est choisi.
pub fn bascule(t: &str, choisi: bool) -> egui::Button<'_> {
    let p = teinte();
    let b = egui::Button::selectable(choisi, egui::RichText::new(t).color(if choisi { p.papier_clair } else { p.encre }));
    if choisi {
        b.fill(p.encre)
    } else {
        b
    }
}

/// Onglet : le trait épais dit lequel est ouvert.
pub fn onglet(ui: &mut egui::Ui, nom: &str, actif: bool) -> egui::Response {
    let t = teinte();
    let g = ui.painter().layout_no_wrap(nom.into(), FontId::proportional(16.0), if actif { t.encre } else { t.encre_douce });
    let (rect, r) = ui.allocate_exact_size(egui::vec2(g.size().x, 32.0), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), actif, nom));
    let trait_ = match (actif, r.hovered()) {
        (true, _) => Some(Stroke::new(3.0, t.encre)),
        (_, true) => Some(Stroke::new(3.0, t.bord)),
        _ => None,
    };
    ui.painter().galley(egui::pos2(rect.left(), rect.center().y - g.size().y / 2.0 - 1.0), g, t.encre);
    if let Some(s) = trait_ {
        ui.painter().hline(rect.x_range(), rect.bottom() - 1.5, s);
    }
    r.main()
}

/// Carré de couleur à cliquer ; barré, il rend la couleur d'origine.
pub fn nuance(ui: &mut egui::Ui, nom: &str, couleur: Option<[u8; 3]>, choisie: bool) -> egui::Response {
    let t = teinte();
    let (rect, r) = ui.allocate_exact_size(egui::vec2(24.0, 30.0), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), choisie, nom));
    let carre = egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0));
    let p = ui.painter();
    p.rect_filled(carre, 2, couleur.map_or(t.papier_clair, |[r, v, b]| c(r, v, b)));
    if couleur.is_none() {
        p.line_segment([carre.left_bottom() + egui::vec2(4.0, -4.0), carre.right_top() + egui::vec2(-4.0, 4.0)], Stroke::new(1.5, t.encre_douce));
    }
    p.rect_stroke(carre, 2, Stroke::new(1.0, if r.hovered() { t.encre } else { t.bord }), egui::StrokeKind::Inside);
    if choisie {
        p.rect_stroke(carre, 2, Stroke::new(2.0, t.papier), egui::StrokeKind::Outside);
        p.rect_stroke(carre.expand(0.5), 3, Stroke::new(2.5, t.encre), egui::StrokeKind::Outside);
    }
    r.main().on_hover_text(nom)
}

/// Pointeur en forme de main. egui ne le met de lui-même que sur ses propres boutons.
pub trait Main {
    fn main(self) -> Self;
}

impl Main for egui::Response {
    fn main(self) -> Self {
        self.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}
