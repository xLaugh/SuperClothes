//! Barre du haut : elle tient lieu de barre de titre Windows.

use super::export::FenetreExport;
use super::parametres::EtatMaj;
use super::style::{self, doux, petit, plein, principal, teinte, Main};
use super::{pluriel, Application};
use crate::choix::Decision;
use eframe::egui::{self, pos2, vec2, Color32, Rect, RichText, Sense, Stroke, ViewportCommand};

pub const HAUTEUR: f32 = 46.0;
const BOUTON: f32 = 46.0;
/// Largeur du bord qui sert à redimensionner.
const BORD: f32 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum Commande {
    Reduire,
    Agrandir,
    Fermer,
}

fn agrandie(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized).unwrap_or(false)
}

/// Le vide de la barre déplace la fenêtre, un double-clic l'agrandit.
fn poignee(ui: &egui::Ui, rect: Rect) {
    let r = ui.interact(rect, ui.scope_id().with("poignee"), Sense::click_and_drag() - Sense::FOCUSABLE);
    if r.double_clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!agrandie(ui.ctx())));
    } else if r.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn zone_boutons(ecran: Rect) -> Rect {
    Rect::from_min_max(pos2(ecran.right() - 3.0 * BOUTON, ecran.top()), pos2(ecran.right(), ecran.top() + HAUTEUR - 1.0))
}

/// Réduire, agrandir, fermer. Toujours accessibles, même devant la fenêtre d'export.
pub fn commandes(ctx: &egui::Context, devant: bool) {
    let ecran = ctx.content_rect();
    let boutons = zone_boutons(ecran);
    let zone = if devant { Rect::from_min_max(ecran.min, boutons.max) } else { boutons };
    egui::Area::new(egui::Id::unique("fenetre")).order(egui::Order::Tooltip).fixed_pos(zone.min).constrain(false).show(ctx, |ui| {
        ui.set_min_size(zone.size());
        if devant {
            poignee(ui, zone);
        }
        let grande = agrandie(ctx);
        let agrandir = if grande { "Restaurer la fenêtre" } else { "Agrandir la fenêtre" };
        for (k, (c, nom)) in
            [(Commande::Reduire, "Réduire la fenêtre"), (Commande::Agrandir, agrandir), (Commande::Fermer, "Fermer SuperClothes")]
                .into_iter()
                .enumerate()
        {
            let rect = Rect::from_min_size(boutons.min + vec2(k as f32 * BOUTON, 0.0), vec2(BOUTON, boutons.height()));
            let r = ui.interact(rect, ui.scope_id().with(nom), Sense::click()).main();
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, nom));
            let t = teinte();
            let survol = r.hovered() || r.has_focus();
            let (fond, trait_) = match (c, survol, r.is_pointer_button_down_on()) {
                (Commande::Fermer, true, _) => (t.retirer_plein, Color32::WHITE),
                (_, _, true) => (t.appui, t.encre),
                (_, true, _) => (t.survol, t.encre),
                _ => (Color32::TRANSPARENT, t.encre),
            };
            let p = ui.painter();
            p.rect_filled(rect, 0, fond);
            let s = Stroke::new(1.2, trait_);
            let m = pos2(rect.center().x.round() + 0.5, rect.center().y.round() + 0.5);
            let carre = |d: egui::Vec2, n: f32| p.rect_stroke(Rect::from_center_size(m + d, vec2(n, n)), 0, s, egui::StrokeKind::Middle);
            match c {
                Commande::Reduire => drop(p.hline(m.x - 5.0..=m.x + 5.0, m.y, s)),
                Commande::Agrandir if grande => {
                    carre(vec2(-1.0, 1.0), 8.0);
                    p.line(vec![m + vec2(-2.0, -3.0), m + vec2(-2.0, -5.0), m + vec2(5.0, -5.0), m + vec2(5.0, 2.0), m + vec2(3.0, 2.0)], s);
                }
                Commande::Agrandir => drop(carre(egui::Vec2::ZERO, 10.0)),
                Commande::Fermer => {
                    p.line_segment([m - vec2(5.0, 5.0), m + vec2(5.0, 5.0)], s);
                    p.line_segment([m + vec2(-5.0, 5.0), m + vec2(5.0, -5.0)], s);
                }
            }
            if r.clicked() {
                ctx.send_viewport_cmd(match c {
                    Commande::Reduire => ViewportCommand::Minimized(true),
                    Commande::Agrandir => ViewportCommand::Maximized(!grande),
                    Commande::Fermer => ViewportCommand::Close,
                });
            }
        }
    });
}

/// Sans cadre Windows, les bords de la fenêtre sont à gérer ici.
pub fn bords(ctx: &egui::Context) {
    if agrandie(ctx) {
        return;
    }
    let ecran = ctx.content_rect();
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("bords")));
    p.rect_stroke(ecran, 0, Stroke::new(1.0, teinte().bord), egui::StrokeKind::Inside);
    let Some(s) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    // Tirer le coin au-dessus de « Fermer » finirait en clic sur ce bouton.
    if zone_boutons(ecran).contains(s) || ctx.input(|i| i.pointer.is_decidedly_dragging()) {
        return;
    }
    use egui::{CursorIcon as C, ResizeDirection as D};
    let (o, e) = (s.x < ecran.left() + BORD, s.x >= ecran.right() - BORD);
    let (n, b) = (s.y < ecran.top() + BORD, s.y >= ecran.bottom() - BORD);
    let (curseur, sens) = match (n, b, o, e) {
        (true, _, true, _) => (C::ResizeNwSe, D::NorthWest),
        (true, _, _, true) => (C::ResizeNeSw, D::NorthEast),
        (_, true, true, _) => (C::ResizeNeSw, D::SouthWest),
        (_, true, _, true) => (C::ResizeNwSe, D::SouthEast),
        (true, ..) => (C::ResizeVertical, D::North),
        (_, true, ..) => (C::ResizeVertical, D::South),
        (_, _, true, _) => (C::ResizeHorizontal, D::West),
        (_, _, _, true) => (C::ResizeHorizontal, D::East),
        _ => return,
    };
    ctx.set_cursor_icon(curseur);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(sens));
    }
}

impl Application {
    pub(super) fn entete(&mut self, ui: &mut egui::Ui) {
        let cadre = egui::Frame::NONE.fill(teinte().papier).inner_margin(egui::Margin { left: 10, right: 0, top: 0, bottom: 0 });
        egui::Panel::top("entete").frame(cadre).exact_size(HAUTEUR).show(ui, |ui| {
            let plein = ui.max_rect();
            poignee(ui, Rect::from_min_max(plein.min - vec2(10.0, 0.0), plein.max));
            ui.horizontal_centered(|ui| {
                ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(28.0, 28.0)).alt_text("Logo SC"));
                ui.label(RichText::new("SuperClothes").size(18.0));
                ui.add_space(10.0);
                if let Some((d, _)) = &self.chargement {
                    ui.spinner();
                    ui.label(format!("Lecture de {}", d.display()));
                } else if ui.button("Ouvrir un dossier…").clicked() {
                    self.choisir_dossier(ui.ctx());
                }
                let Some(s) = self.session.as_ref().filter(|_| self.chargement.is_none()) else {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(3.0 * BOUTON + 6.0);
                        self.bouton_parametres(ui);
                        self.bouton_theme(ui);
                        self.bouton_maj(ui);
                    });
                    return;
                };
                let c = s.catalogue.clone();
                let (gardes, retires) = (s.compter(Decision::Garder), s.compter(Decision::Retirer));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(3.0 * BOUTON + 6.0);
                    if ui.add(principal("Exporter…")).clicked() {
                        self.export = Some(FenetreExport::new(&c));
                    }
                    self.bouton_parametres(ui);
                    self.bouton_theme(ui);
                    self.bouton_maj(ui);
                    ui.add_space(4.0);
                    ui.label(doux(format!("{} à décider", c.vetements.len() - gardes - retires)));
                    ui.colored_label(teinte().retirer, pluriel(retires, "retiré"));
                    ui.colored_label(teinte().garder, pluriel(gardes, "gardé"));
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        remarques(ui, &c);
                        let chemin = c.racine.display().to_string();
                        let nom = c.racine.file_name().map_or(chemin.clone(), |n| n.to_string_lossy().into_owned());
                        ui.add(egui::Label::new(petit(nom)).truncate()).on_hover_text(chemin);
                    });
                });
            });
        });
    }

    /// N'apparaît que lorsqu'une nouvelle version est en place.
    fn bouton_maj(&mut self, ui: &mut egui::Ui) {
        let EtatMaj::Prete(v) = &self.maj.etat else { return };
        let aide = format!("La version {v} est installée. Cliquez pour redémarrer, vos choix sont enregistrés.");
        if ui.add(plein("Mettre à jour", teinte().garder_plein)).on_hover_text(aide).clicked() {
            self.redemarrer(ui.ctx());
        }
    }

    fn bouton_parametres(&mut self, ui: &mut egui::Ui) {
        let (r, trait_, fond) = icone(ui, "Paramètres");
        let (p, c) = (ui.painter(), r.rect.center());
        for k in 0..8 {
            let d = egui::Vec2::angled(k as f32 * std::f32::consts::TAU / 8.0);
            p.line_segment([c + d * 5.5, c + d * 9.5], Stroke::new(3.4, trait_));
        }
        p.circle_filled(c, 7.0, trait_);
        p.circle_filled(c, 3.0, fond);
        if r.main().on_hover_text("Paramètres").clicked() {
            self.parametres = true;
        }
    }

    /// Lune ou soleil : le thème que l'on obtient en cliquant.
    fn bouton_theme(&mut self, ui: &mut egui::Ui) {
        let noir = self.reglages.theme_noir;
        let nom = if noir { "Thème blanc" } else { "Thème noir" };
        let (r, trait_, fond) = icone(ui, nom);
        let (p, c) = (ui.painter(), r.rect.center());
        if noir {
            p.circle_filled(c, 4.6, trait_);
            for k in 0..8 {
                let d = egui::Vec2::angled(k as f32 * std::f32::consts::TAU / 8.0);
                p.line_segment([c + d * 7.2, c + d * 10.0], Stroke::new(1.8, trait_));
            }
        } else {
            // Croissant : un disque entamé par un autre, de la couleur du fond.
            p.circle_filled(c + vec2(-1.0, 0.5), 8.6, trait_);
            p.circle_filled(c + vec2(3.2, -2.6), 7.4, fond);
        }
        if r.main().on_hover_text(nom).clicked() {
            self.changer_theme(ui.ctx());
        }
    }

    pub(super) fn changer_theme(&mut self, ctx: &egui::Context) {
        self.reglages.theme_noir = !self.reglages.theme_noir;
        self.reglages.ecrire();
        style::appliquer(ctx, self.reglages.theme_noir);
        if let Some(s) = &mut self.session {
            s.images.clear();
        }
        ctx.request_repaint();
    }
}

/// Place d'une icône à cliquer : sa réponse, la couleur du trait et celle du fond.
fn icone(ui: &mut egui::Ui, nom: &str) -> (egui::Response, Color32, Color32) {
    let (rect, r) = ui.allocate_exact_size(vec2(34.0, 30.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), nom));
    let t = teinte();
    let (fond, trait_) = match (r.is_pointer_button_down_on(), r.hovered()) {
        (true, _) => (t.appui, t.encre),
        (_, true) => (t.survol, t.encre),
        _ => (t.papier, t.encre_douce),
    };
    ui.painter().rect_filled(rect, 2, fond);
    (r, trait_, fond)
}

fn remarques(ui: &mut egui::Ui, c: &crate::catalogue::Catalogue) {
    let liste: Vec<_> = c.packs.iter().flat_map(|p| p.problemes.iter().map(move |x| (p.nom.as_str(), x))).collect();
    if liste.is_empty() {
        return;
    }
    ui.menu_button(pluriel(liste.len(), "remarque"), |ui| {
        ui.set_max_width(560.0);
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            for (pack, x) in &liste {
                ui.label(RichText::new(*pack).strong());
                ui.add(egui::Label::new(x.as_str()).wrap());
            }
        });
    });
}
