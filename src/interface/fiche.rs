//! Côté droit : le vêtement choisi, du plus visible au plus précis.
//! Vue, variantes, onglets de réglage, décision. Chaque partie garde sa place.

use super::atelier::{Cle, Demande, Gain};
use super::style::{bascule, doux, fond_studio, onglet, petit, plein, teinte, Main};
use super::{mo, Image, Session};
use crate::allegement::{Niveau, Perte, SEUIL};
use crate::catalogue::Vetement;
use crate::choix::Decision;
use crate::export::textures_annoncees;
use crate::retouche::{Couleurs, Entree, Retouche, MAX_TEXTURES};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind};

#[derive(Clone, Copy, PartialEq)]
pub enum Onglet {
    Couleurs,
    Image,
    Fichier,
}

const TUILE: f32 = 62.0;

impl Session {
    pub(super) fn detail(&mut self, ui: &mut egui::Ui) {
        let max = (ui.available_width() - 236.0 - 400.0).max(420.0);
        egui::Panel::right("detail").resizable(true).default_size(480.0).size_range(420.0..=max).show(ui, |ui| {
            let Some(i) = self.courant() else {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.label(doux("Choisissez un élément pour le voir en grand.")));
                return;
            };
            let c = self.catalogue.clone();
            let v = &c.vetements[i];
            if self.comparer == Some(Niveau::Aucun) && self.version((i, self.texture)) == 0 {
                self.comparer_avec(None);
            }
            let bas = |nom: &'static str| {
                egui::Panel::bottom(nom).frame(egui::Frame::NONE).resizable(false).show_separator_line(false)
            };
            let hauteur = (ui.available_height() * 0.27).clamp(150.0, 226.0);
            bas("decision").show(ui, |ui| self.decision(ui, v));
            bas("reglages").exact_size(hauteur).show(ui, |ui| self.reglages(ui, i));
            bas("variantes").show(ui, |ui| self.variantes(ui, i));
            egui::CentralPanel::no_frame().show(ui, |ui| {
                self.titre(ui, i);
                let taille = vec2(ui.available_width(), (ui.available_height() - 2.0).max(110.0));
                self.vue_3d(ui, i, taille);
            });
        });
    }

    fn titre(&mut self, ui: &mut egui::Ui, i: usize) {
        let c = self.catalogue.clone();
        let v = &c.vetements[i];
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            match v.est_image() {
                true => ui.add(egui::Label::new(RichText::new(v.titre()).heading()).truncate()),
                false => ui.heading(format!("{} {:03}", v.emplacement.nom(), v.numero)),
            };
            match self.choix.de(&v.cle) {
                Some(Decision::Garder) => ui.colored_label(teinte().garder, "gardé"),
                Some(Decision::Retirer) => ui.colored_label(teinte().retirer, "retiré"),
                None => ui.label(doux("à décider")),
            };
        });
        let poids = self.poids.get(i).copied().unwrap_or_default();
        let conseils = [
            (poids.textures > SEUIL).then(|| format!("À alléger : {} Mo d'images, FiveM signale au-delà de 16 Mo.", mo(poids.textures))),
            (poids.modele > SEUIL).then(|| {
                format!("Modèle 3D de {} Mo : l'allègement n'y change rien, mieux vaut le retirer.", mo(poids.modele))
            }),
        ];
        for x in conseils.iter().flatten().chain(&v.problemes) {
            ui.add(egui::Label::new(RichText::new(x).color(teinte().retirer)).wrap());
        }
    }

    pub(super) fn comparer_avec(&mut self, n: Option<Niveau>) {
        if self.comparer != n {
            self.comparer = n;
            self.gains = None;
            // Le cadrage dépend de la largeur de la vue.
            self.vue = None;
            self.bougee = false;
        }
    }

    fn variantes(&mut self, ui: &mut egui::Ui, i: usize) {
        let c = self.catalogue.clone();
        let v = &c.vetements[i];
        let liste = self.entrees(i);
        let Some(e) = liste.get(self.texture).cloned() else { return };
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            let lettre = (b'a' + e.index) as char;
            let etat = match (e.variante, &e.retouche) {
                _ if e.retiree => "retirée",
                (true, _) => "ajoutée par vous",
                (_, Some(_)) => "modifiée",
                _ => "du pack",
            };
            let (nom, etat) = match v.est_image() {
                true => ("Image".to_string(), etat.to_string()),
                false => ("Variantes".to_string(), format!("{lettre} sur {}, {etat}", liste.len())),
            };
            ui.label(RichText::new(nom).size(16.0));
            ui.label(petit(etat));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !v.est_image() {
                    let (nom, aide) = match (e.retiree, e.variante) {
                        (true, _) => ("Remettre", "Cette variante sera de nouveau exportée. Touche Suppr."),
                        (_, true) => ("Supprimer", "Efface cette variante. Ctrl+Z la fait revenir."),
                        _ => ("Retirer la variante", "Elle ne sera pas exportée, le reste du vêtement oui. Touche Suppr."),
                    };
                    let r = ui.add_enabled(!self.derniere(i, &e), egui::Button::new(nom)).on_hover_text(aide);
                    if r.on_disabled_hover_text("C'est la dernière variante : retirez plutôt le vêtement.").clicked() {
                        self.basculer_variante();
                    }
                }
                let aide = "Efface vos changements sur cette image.";
                if e.retouche.is_some() && !e.variante && ui.button("Original").on_hover_text(aide).clicked() {
                    self.retirer_retouche(i, &e);
                }
            });
        });
        if v.est_image() {
            return;
        }
        // La case « + » suit les variantes, et reste visible au bord quand il y en a beaucoup.
        let (rangee, _) = ui.allocate_exact_size(vec2(ui.available_width(), TUILE + 28.0), Sense::hover());
        let voulu = liste.len() as f32 * (TUILE + 8.0);
        let coupe = match self.edition {
            true => rangee.left() + voulu.min(rangee.width() - TUILE),
            false => rangee.right() + 8.0,
        };
        let partie = |ui: &mut egui::Ui, a: f32, b: f32| {
            let r = Rect::from_min_max(pos2(a, rangee.top()), pos2(b, rangee.bottom()));
            ui.new_child(egui::UiBuilder::new().id_salt(a as i32).max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Min)))
        };
        let mut gauche = partie(ui, rangee.left(), coupe - 8.0);
        egui::ScrollArea::horizontal().id_salt("textures").show(&mut gauche, |ui| {
            for (t, f) in liste.iter().enumerate() {
                let r = self.pastille(ui, (i, t), f);
                if t == self.texture && self.montree != (i, t) {
                    r.scroll_to_me(None);
                    self.montree = (i, t);
                }
            }
        });
        if self.edition {
            self.bouton_ajouter(&mut partie(ui, coupe, coupe + TUILE), i, v, &e);
        }
    }

    fn bouton_ajouter(&mut self, ui: &mut egui::Ui, i: usize, v: &Vetement, e: &Entree) {
        let refus = match (self.place_libre(i), self.verifier(v, e)) {
            (None, _) => Some("26 variantes au plus par vêtement.".to_string()),
            (_, Err(x)) => Some(format!("Ce fichier ne peut pas être modifié : {x}.")),
            _ => None,
        };
        let libre = refus.is_none();
        ui.add_enabled_ui(libre, |ui| {
            let (rect, r) = ui.allocate_exact_size(vec2(TUILE, TUILE + 16.0), Sense::click());
            let r = r.main();
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, libre, "Ajouter une variante"));
            let carre = Rect::from_min_size(rect.min, vec2(TUILE, TUILE));
            let t = teinte();
            let (fond, trait_) = match (libre, r.hovered() || r.has_focus()) {
                (false, _) => (t.papier, t.filet),
                (_, true) => (t.survol, t.encre),
                _ => (t.papier_clair, t.bord),
            };
            let encre = if libre { t.encre } else { t.bord };
            let p = ui.painter();
            p.rect(carre, 2, fond, Stroke::new(1.0, trait_), StrokeKind::Inside);
            let (m, s) = (carre.center(), Stroke::new(2.0, encre));
            p.line_segment([m - vec2(9.0, 0.0), m + vec2(9.0, 0.0)], s);
            p.line_segment([m - vec2(0.0, 9.0), m + vec2(0.0, 9.0)], s);
            p.text(pos2(m.x, rect.bottom() - 7.0), Align2::CENTER_CENTER, "ajouter", FontId::proportional(12.5), encre);
            let r = r.on_hover_text("Une variante de plus, copiée de celle affichée. Les autres ne changent pas.");
            if r.on_disabled_hover_text(refus.unwrap_or_default()).clicked() {
                self.ajouter_variante(i, e);
            }
        });
    }

    /// Première lettre libre après celles du pack, celles que sa fiche annonce et les vôtres.
    pub(super) fn place_libre(&self, i: usize) -> Option<u8> {
        let v = &self.catalogue.vetements[i];
        let pris = self.entrees(i).iter().map(|e| e.index as usize + 1).max().unwrap_or(0);
        // Une fiche du jeu de base annonce parfois des textures que le pack ne fournit pas.
        let annoncees = if v.remplace { textures_annoncees(&self.catalogue, v).unwrap_or(0) } else { 0 };
        Some(pris.max(annoncees)).filter(|n| *n < MAX_TEXTURES).map(|n| n as u8)
    }

    fn reglages(&mut self, ui: &mut egui::Ui, i: usize) {
        let c = self.catalogue.clone();
        let v = &c.vetements[i];
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            for (o, nom) in [(Onglet::Couleurs, "Couleurs"), (Onglet::Image, "Image"), (Onglet::Fichier, "Fichier")] {
                if !self.edition && o != Onglet::Fichier {
                    continue;
                }
                if onglet(ui, nom, self.onglet == o).clicked() && self.onglet != o {
                    self.onglet = o;
                    self.pipette = false;
                    self.erreur_edition = None;
                    self.comparer_avec(None);
                }
            }
            let Some(e) = self.entrees(i).get(self.texture).cloned().filter(|_| self.onglet == Onglet::Couleurs) else { return };
            let Some(r) = e.retouche.clone().filter(|r| r.couleurs != Couleurs::default()) else { return };
            // Sinon, « Original » dit déjà la même chose.
            if e.variante || r.image.is_some() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Couleurs d'origine").on_hover_text("Annule les couleurs, garde l'image.").clicked() {
                        self.poser(i, &e, Retouche { couleurs: Couleurs::default(), ..r });
                    }
                });
            }
        });
        let y = ui.cursor().top() - ui.spacing().item_spacing.y;
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, teinte().filet));
        ui.add_space(3.0);
        egui::ScrollArea::vertical().id_salt(("reglages", self.onglet as u8)).auto_shrink(false).show(ui, |ui| {
            if self.onglet == Onglet::Fichier {
                return self.fichier(ui, i);
            }
            let Some(e) = self.entrees(i).get(self.texture).cloned() else {
                ui.label(petit("Aucune image à modifier."));
                return;
            };
            if let Err(x) = self.verifier(v, &e) {
                let x = RichText::new(format!("Ce fichier ne peut pas être modifié : {x}.")).color(teinte().retirer);
                ui.add(egui::Label::new(x).wrap());
                return;
            }
            if let Some(x) = &self.erreur_edition {
                ui.add(egui::Label::new(RichText::new(x).color(teinte().retirer)).wrap());
            }
            match self.onglet {
                Onglet::Couleurs => self.couleurs(ui, i, &e),
                _ => self.image(ui, i, &e),
            }
        });
    }

    fn fichier(&mut self, ui: &mut egui::Ui, i: usize) {
        let c = self.catalogue.clone();
        let v = &c.vetements[i];
        let poids = self.poids.get(i).copied().unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            let actif = self.comparer.is_some();
            let aide = "À gauche, le fichier du pack. À droite, le même une fois allégé.";
            let nom = "Voir l'effet de l'allègement";
            if ui.add(if actif { bascule(nom, true) } else { egui::Button::new(nom) }).on_hover_text(aide).clicked() {
                self.comparer_avec((!actif).then_some(Niveau::Tous));
            }
            let mut reduire = self.comparer == Some(Niveau::Reduits);
            let aide = "2048 pixels de côté au plus. Encore plus léger, mais un peu moins net de près.";
            if actif && ui.checkbox(&mut reduire, "Réduire aussi l'image").main().on_hover_text(aide).changed() {
                self.comparer_avec(Some(if reduire { Niveau::Reduits } else { Niveau::Tous }));
            }
        });
        if self.comparer.is_some() {
            ui.add(egui::Label::new(petit(texte_gains(self.gains, v.est_image()))).wrap());
        }
        let mut intact = self.choix.intacts.contains(&v.cle);
        let nom = if v.est_image() { "Ne jamais alléger cette image" } else { "Ne jamais alléger ce vêtement" };
        if ui.checkbox(&mut intact, nom).main().changed() {
            match intact {
                true => self.choix.intacts.insert(v.cle.clone()),
                false => self.choix.intacts.remove(&v.cle),
            };
            self.change();
        }
        ui.add_space(4.0);
        egui::Grid::new("fichier").num_columns(2).spacing([14.0, 3.0]).min_row_height(18.0).show(ui, |ui| {
            let mut ligne = |nom: &str, texte: String| {
                ui.label(doux(nom));
                ui.add(egui::Label::new(texte).truncate());
                ui.end_row();
            };
            ligne("Pack", c.packs[v.pack].nom.clone());
            if !v.est_image() {
                ligne("Collection", format!("{}, {}", c.collection(v).complet(), v.titre()));
                ligne("Modèle", format!("{} triangles, {} Mo en mémoire", self.infos.0, mo(poids.modele)));
            }
            ligne("Image", self.infos.1.clone());
            ligne("Mémoire", format!("{} Mo pour toutes ses images", mo(poids.textures)));
        });
        let notes = [
            (v.remplace, "Remplace un vêtement du jeu de base."),
            (v.est_image(), "Remplace l'image du jeu du même nom ; retirée, celle de GTA revient. Ici à plat, en jeu posée sur la peau."),
            (v.emplacement.teinte_par_le_joueur(), "Couleur brute du fichier : en jeu, la teinte choisie par le joueur s'applique."),
        ];
        for (_, x) in notes.iter().filter(|n| n.0) {
            ui.add(egui::Label::new(petit(*x)).wrap());
        }
    }

    fn decision(&mut self, ui: &mut egui::Ui, v: &Vetement) {
        let decision = self.choix.de(&v.cle);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let l = (ui.available_width() - 16.0) / 3.0;
            for (nom, couleur, d) in [
                ("Garder  (G)", teinte().garder_plein, Decision::Garder),
                ("Retirer  (R)", teinte().retirer_plein, Decision::Retirer),
            ] {
                if ui.add_sized([l, 38.0], plein(nom, couleur)).clicked() {
                    self.selection.clear();
                    self.decider(Some(d));
                }
            }
            let b = |ui: &mut egui::Ui| ui.add_sized([l, 38.0], egui::Button::new("Effacer le choix"));
            if ui.add_enabled_ui(decision.is_some(), b).inner.clicked() {
                self.selection.clear();
                self.decider(None);
            }
        });
        ui.add_space(6.0);
    }

    fn vue_3d(&mut self, ui: &mut egui::Ui, i: usize, taille: egui::Vec2) {
        let (rect, r) = ui.allocate_exact_size(taille, Sense::click_and_drag());
        let a_plat = self.catalogue.vetements[i].est_image();
        let mut bouge = false;
        if self.pipette {
            self.comparer_avec(None);
            if let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked()) {
                let k = ui.ctx().pixels_per_point();
                self.pointe = Some([(p.x - rect.left()) * k, (p.y - rect.top()) * k].map(|x| x.max(0.0) as usize));
            }
        }
        if let Some(vue) = &mut self.vue {
            let d = r.drag_delta();
            if d != egui::Vec2::ZERO {
                bouge = true;
                if r.dragged_by(egui::PointerButton::Primary) && !a_plat {
                    vue.lacet -= d.x * 0.01;
                    vue.tangage = (vue.tangage + d.y * 0.01).clamp(-1.5, 1.5);
                } else {
                    vue.decalage[0] += d.x / rect.height();
                    vue.decalage[1] += d.y / rect.height();
                }
            }
            if r.hovered() {
                let molette = ui.input(|i| i.smooth_scroll_delta().y);
                if molette != 0.0 {
                    let f = (molette * 0.003).exp();
                    let zoom = (vue.zoom * f).clamp(0.15, 30.0);
                    let f = zoom / vue.zoom;
                    vue.zoom = zoom;
                    vue.decalage = vue.decalage.map(|x| x * f);
                    bouge = true;
                }
            }
        }
        if r.double_clicked() {
            self.vue = None;
            self.bougee = false;
        }
        self.bougee |= bouge;
        let ppp = ui.ctx().pixels_per_point();
        let pixels = [rect.width(), rect.height()].map(|x| ((x * ppp) as usize).clamp(64, 1600));
        // Le cadrage automatique suit la taille de la vue, pas celui que l'on a choisi soi-même.
        if !self.bougee && self.demande.is_some_and(|d| d.taille != pixels) {
            self.vue = None;
        }
        let demande = Demande {
            cle: (i, self.texture),
            vue: self.vue,
            taille: pixels,
            finesse: if bouge || r.dragged() { 1 } else { 2 },
            fond: teinte().studio,
            comparer: self.comparer,
            version: self.version((i, self.texture)),
            pointe: self.pointe,
        };
        // Le premier rendu fixe le cadrage ; inutile de le redemander pour autant.
        let deja = self.demande.is_some_and(|d| d == demande || (Demande { vue: demande.vue, ..d } == demande && d.vue.is_none()));
        if !deja {
            self.grande.demander(demande);
        }
        if !deja || demande.vue.is_none() {
            self.demande = Some(demande);
        }

        let p = ui.painter();
        p.rect_filled(rect, 2, fond_studio());
        let centre = |t: String| {
            let g = p.layout(t, FontId::proportional(14.5), teinte().encre, rect.width() - 40.0);
            p.galley(rect.center() - g.size() / 2.0, g, teinte().encre);
        };
        match (&self.erreur_apercu, &self.apercu) {
            (Some(e), _) => centre(format!("{} illisible : {e}", if a_plat { "Image" } else { "Modèle" })),
            (_, Some((d, t))) if d.cle.0 == i && d.comparer.is_some() == self.comparer.is_some() => {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                p.image(t.id(), rect, uv, Color32::WHITE);
            }
            _ => centre(if a_plat { "Lecture de l'image" } else { "Lecture du modèle" }.into()),
        }
        if self.comparer.is_some() {
            p.line_segment([rect.center_top(), rect.center_bottom()], Stroke::new(2.0, teinte().encre));
            for (x, nom) in [(rect.left(), "Avant"), (rect.center().x + 1.0, "Après")] {
                let g = p.layout_no_wrap(nom.into(), FontId::proportional(14.5), teinte().papier_clair);
                let fond = Rect::from_min_size(pos2(x, rect.top()), g.size() + vec2(16.0, 8.0));
                p.rect_filled(fond, 0, teinte().encre);
                p.galley(fond.min + vec2(8.0, 4.0), g, teinte().papier_clair);
            }
        }
        p.rect_stroke(rect, 2, Stroke::new(1.0, teinte().filet), StrokeKind::Inside);
        r.on_hover_cursor(if self.pipette { egui::CursorIcon::Crosshair } else { egui::CursorIcon::Grab })
            .on_hover_text_at_pointer(match a_plat {
                true => "Glisser : déplacer. Molette : zoomer. Double-clic : recadrer.",
                false => "Glisser : tourner. Molette : zoomer. Clic droit : déplacer. Double-clic : recadrer.",
            });
        self.boutons_de_vue(ui, i, rect);
    }

    /// Posés sur la vue : ce qui change la façon de regarder, pas le vêtement.
    fn boutons_de_vue(&mut self, ui: &mut egui::Ui, i: usize, rect: Rect) {
        let coin = Rect::from_min_max(pos2(rect.left() + 8.0, rect.bottom() - 38.0), rect.max - vec2(8.0, 8.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(coin).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if self.onglet != Onglet::Fichier && self.version((i, self.texture)) != 0 && !self.pipette {
            let actif = self.comparer.is_some();
            let b = if actif { bascule("Avant / après", true) } else { egui::Button::new("Avant / après") };
            if ui.add(b).on_hover_text("À gauche, le pack d'origine. À droite, votre version.").clicked() {
                self.comparer_avec((!actif).then_some(Niveau::Aucun));
            }
        }
        if self.bougee {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Recadrer").clicked() {
                    self.vue = None;
                    self.bougee = false;
                }
            });
        }
    }

    fn pastille(&mut self, ui: &mut egui::Ui, cle: Cle, e: &Entree) -> egui::Response {
        let lettre = (b'a' + e.index) as char;
        let (rect, r) = ui.allocate_exact_size(vec2(TUILE, TUILE + 16.0), Sense::click());
        let r = r.main();
        let choisie = self.texture == cle.1;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, choisie, format!("Variante {lettre}")));
        if r.clicked() {
            self.texture = cle.1;
            self.pipette = false;
        }
        if ui.is_rect_visible(rect) {
            let carre = Rect::from_min_size(rect.min, vec2(TUILE, TUILE));
            let p = ui.painter().clone();
            p.rect_filled(carre, 2, fond_studio());
            match self.vignette(cle) {
                Image::Prete(t) => {
                    p.image(t.id(), carre, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                Image::Erreur(_) => {
                    p.text(carre.center(), Align2::CENTER_CENTER, "illisible", FontId::proportional(12.5), teinte().encre);
                }
                Image::Attente => {}
            }
            if e.retiree {
                // Barrée comme un vêtement retiré.
                p.rect_filled(carre, 2, teinte().papier.gamma_multiply(0.67));
                p.line_segment([carre.left_bottom(), carre.right_top()], Stroke::new(2.5, teinte().retirer));
            }
            let trait_ = match (choisie, r.hovered() || r.has_focus()) {
                (true, _) => Stroke::new(3.0, teinte().encre),
                (_, true) => Stroke::new(2.0, teinte().encre_douce),
                _ => Stroke::new(1.0, teinte().filet),
            };
            p.rect_stroke(carre, 2, trait_, StrokeKind::Inside);
            // Bleu : vous l'avez ajoutée ou modifiée.
            let couleur = match (e.retiree, e.retouche.is_some()) {
                (true, _) => teinte().retirer,
                (_, true) => teinte().garder,
                _ => teinte().encre,
            };
            p.text(pos2(carre.center().x, rect.bottom() - 7.0), Align2::CENTER_CENTER, lettre, FontId::proportional(13.5), couleur);
        }
        r
    }

    fn ajouter_variante(&mut self, i: usize, e: &Entree) {
        let Some(index) = self.place_libre(i) else { return };
        let v = &self.catalogue.vetements[i];
        let (cle, base) = (v.cle.clone(), v.textures[e.base].index);
        let depart = e.retouche.clone().unwrap_or_default();
        self.modifier(i, |t| t.poser(&cle, index, Retouche { base, ..depart }));
        self.texture = self.entrees(i).iter().position(|e| e.index == index).unwrap_or(0);
        if self.onglet == Onglet::Fichier {
            self.onglet = Onglet::Couleurs;
            self.comparer_avec(None);
        }
    }
}

fn texte_gains(gains: Option<[Gain; 2]>, image: bool) -> String {
    let phrase = |nom: &str, g: Gain| match g.perte {
        None => format!("{nom} : {} Mo, inchangé.", mo(g.avant)),
        Some(p) => format!(
            "{nom} : {} Mo avant, {} Mo après, {}.",
            mo(g.avant),
            mo(g.apres),
            match p {
                Perte::Aucune => "aucun pixel changé",
                Perte::Compression => "image compressée",
                Perte::Reduction => "image réduite",
            }
        ),
    };
    match gains {
        None => "Calcul de la version allégée…".into(),
        Some([t, m]) if t.perte.is_none() && m.perte.is_none() => {
            "Rien à gagner sans abîmer l'image : ces fichiers seraient copiés tels quels.".into()
        }
        Some(g) if image => phrase("Image", g[0]),
        Some(g) => format!("{}\n{}", phrase("Image", g[0]), phrase("Modèle", g[1])),
    }
}
