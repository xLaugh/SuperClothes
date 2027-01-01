//! Onglets « Couleurs » et « Image », et tout ce qui change l'apparence d'un vêtement.

use super::style::{bascule, nuance, petit, teinte, Main};
use super::{Action, Session};
use crate::allegement::verifier_modifiable;
use crate::catalogue::Vetement;
use crate::retouche::{lire_image, Cible, Couleurs, Entree, Retouche, Retouches};
use crate::rsc7::lire_fichier;
use eframe::egui::{self, RichText};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

/// Windows lit ces commandes à sa façon : des guillemets ajoutés d'office empêchent la première d'aboutir.
fn lancer(programme: &str, suite: String) -> std::io::Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(programme).raw_arg(suite).spawn()
}

impl Session {
    pub(super) fn entrees(&self, i: usize) -> Vec<Entree> {
        self.retouches.read().unwrap().liste(&self.catalogue.vetements[i])
    }

    pub(super) fn est_modifie(&self, i: usize) -> bool {
        self.retouches.read().unwrap().est_modifie(&self.catalogue.vetements[i].cle)
    }

    /// Version de la retouche de cette texture ; 0 sans retouche.
    pub(super) fn version(&self, cle: super::Cle) -> u64 {
        if !self.est_modifie(cle.0) {
            return 0;
        }
        self.entrees(cle.0).get(cle.1).and_then(|e| e.retouche.as_ref()).map_or(0, |r| r.version)
    }

    /// Change l'apparence d'un vêtement. Un glissement de curseur compte pour un seul « Annuler ».
    pub(super) fn modifier(&mut self, i: usize, f: impl FnOnce(&mut Retouches)) {
        let cle = self.catalogue.vetements[i].cle.clone();
        let mut r = self.retouches.write().unwrap();
        if self.geste != Some(i) {
            self.historique.push(Action::Apparence(i, r.table(&cle).cloned()));
            self.geste = Some(i);
        }
        f(&mut r);
        drop(r);
        self.a_enregistrer = Some(Instant::now() + Duration::from_millis(400));
        self.texture = self.texture.min(self.entrees(i).len().saturating_sub(1));
    }

    pub(super) fn poser(&mut self, i: usize, e: &Entree, r: Retouche) {
        let cle = self.catalogue.vetements[i].cle.clone();
        let index = e.index;
        self.modifier(i, |t| t.poser(&cle, index, r));
    }

    /// Le point cliqué donne la couleur à changer.
    pub(super) fn pointer(&mut self, couleur: Option<[u8; 3]>) {
        self.pointe = None;
        let (Some(i), Some(couleur)) = (self.courant(), couleur) else { return };
        let Some(e) = self.entrees(i).into_iter().nth(self.texture) else { return };
        self.pipette = false;
        let mut r = e.retouche.clone().unwrap_or(Retouche { base: e.index, ..Default::default() });
        let marge = r.couleurs.cible.map_or(25.0, |c| c.marge);
        r.couleurs.cible = Some(Cible { couleur, marge });
        self.poser(i, &e, r);
    }

    /// Relit les images enregistrées depuis un autre logiciel.
    pub(super) fn surveiller(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.pointer.any_down()) {
            self.geste = None;
        }
        let Some(i) = self.courant().filter(|i| self.est_modifie(*i)) else { return };
        let images: Vec<_> = self.entrees(i).into_iter().filter_map(|e| Some((e.index, e.retouche.filter(|r| r.image.is_some())?))).collect();
        if images.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(600));
        if self.derniere_ronde.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.derniere_ronde = Instant::now();
        let cle = self.catalogue.vetements[i].cle.clone();
        for (index, r) in images {
            let Some(date) = self.retouches.read().unwrap().date_image(&r) else { continue };
            let nom = r.image.unwrap();
            // Un fichier tout juste modifié est peut-être encore en cours d'écriture.
            if SystemTime::now().duration_since(date).is_ok_and(|d| d < Duration::from_millis(300)) {
                continue;
            }
            if self.dates.insert(nom, date).is_some_and(|d| d != date) {
                self.retouches.write().unwrap().relire(&cle, index);
            }
        }
    }

    /// Date de départ : tout enregistrement qui suit sera vu, même immédiat.
    fn noter_date(&mut self, nom: &str) {
        let f = self.retouches.read().unwrap().dossier.join(nom);
        if let Ok(date) = std::fs::metadata(f).and_then(|m| m.modified()) {
            self.dates.insert(nom.to_string(), date);
        }
    }

    /// Met une image à la place de celle du pack ; elle est copiée, l'original n'est plus nécessaire.
    pub(super) fn prendre_image(&mut self, i: usize, e: &Entree, chemin: &Path) -> Result<(), String> {
        let image = lire_image(chemin).map_err(|e| format!("{e:#}"))?;
        let v = &self.catalogue.vetements[i];
        let nom = self.retouches.read().unwrap().ecrire_image(v, e.index, &image).map_err(|e| format!("{e:#}"))?;
        let r = e.retouche.clone().unwrap_or(Retouche { base: e.index, ..Default::default() });
        self.noter_date(&nom);
        self.poser(i, e, Retouche { image: Some(nom), ..r });
        Ok(())
    }

    /// Sort l'image si besoin et renvoie son nom.
    pub(super) fn sortir_image(&mut self, i: usize, e: &Entree) -> Result<String, String> {
        if let Some(nom) = e.retouche.as_ref().and_then(|r| r.image.clone()) {
            return Ok(nom);
        }
        let nom = self.retouches.read().unwrap().sortir_image(&self.catalogue.vetements[i], e).map_err(|e| format!("{e:#}"))?;
        let r = e.retouche.clone().unwrap_or(Retouche { base: e.index, ..Default::default() });
        self.noter_date(&nom);
        self.poser(i, e, Retouche { image: Some(nom.clone()), ..r });
        Ok(nom)
    }

    pub(super) fn retirer_retouche(&mut self, i: usize, e: &Entree) {
        let cle = self.catalogue.vetements[i].cle.clone();
        self.pipette = false;
        self.modifier(i, |t| t.retirer(&cle, e.index));
    }

    /// Rang de la première variante gardée : c'est elle qui représente le vêtement.
    pub(super) fn premiere(&self, i: usize) -> usize {
        if !self.est_modifie(i) {
            return 0;
        }
        self.entrees(i).iter().position(|e| !e.retiree).unwrap_or(0)
    }

    /// Un vêtement garde au moins une variante.
    pub(super) fn derniere(&self, i: usize, e: &Entree) -> bool {
        !e.retiree && self.entrees(i).iter().filter(|e| !e.retiree).count() < 2
    }

    /// Retire la variante affichée, ou la remet.
    pub(super) fn basculer_variante(&mut self) {
        let Some(i) = self.courant() else { return };
        let Some(e) = self.entrees(i).into_iter().nth(self.texture) else { return };
        if self.catalogue.vetements[i].est_image() || self.derniere(i, &e) {
            return;
        }
        if e.variante {
            return self.retirer_retouche(i, &e);
        }
        let cle = self.catalogue.vetements[i].cle.clone();
        self.geste = None;
        self.modifier(i, |t| t.ecarter(&cle, e.index, !e.retiree));
        self.geste = None;
    }

    /// Dit si l'image de cette texture pourra être réécrite. Le dernier résultat est retenu.
    pub(super) fn verifier(&mut self, v: &Vetement, e: &Entree) -> Result<(), String> {
        let chemin = &v.textures[e.base].chemin;
        if self.modifiable.as_ref().is_none_or(|m| m.0 != *chemin) {
            let r = lire_fichier(chemin).and_then(|o| verifier_modifiable(&o)).map_err(|e| format!("{e:#}"));
            self.modifiable = Some((chemin.clone(), r));
        }
        self.modifiable.as_ref().unwrap().1.clone()
    }

    pub(super) fn couleurs(&mut self, ui: &mut egui::Ui, i: usize, e: &Entree) {
        let depart = e.retouche.clone().unwrap_or(Retouche { base: e.index, ..Default::default() });
        let mut k = depart.couleurs;
        if e.variante && k == Couleurs::default() && depart.image.is_none() && !self.pipette {
            let x = format!("Copie de la variante {}. Choisissez-lui une couleur.", (b'a' + depart.base) as char);
            ui.label(RichText::new(x).color(teinte().garder));
        }
        ui.horizontal_wrapped(|ui| {
            let large = ui.available_width() > 430.0;
            titre(ui, "Couleur");
            ui.spacing_mut().item_spacing.x = if large { 4.0 } else { 2.0 };
            if nuance(ui, "Couleur d'origine", None, k.recolorer.is_none()).clicked() {
                k.recolorer = None;
            }
            for (nom, c) in NUANCES {
                if nuance(ui, nom, Some(c), k.recolorer == Some(c)).clicked() {
                    k.recolorer = Some(c);
                }
            }
            if large {
                ui.label(petit("autre"));
            }
            let mut autre = k.recolorer.unwrap_or([120, 120, 120]);
            if ui.color_edit_button_srgb(&mut autre).main().on_hover_text("Une autre couleur, au choix").changed() {
                k.recolorer = Some(autre);
            }
        });
        ui.horizontal_wrapped(|ui| {
            titre(ui, "Sur");
            let partielle = k.cible.is_some() || self.pipette;
            if ui.add(bascule("Tout", !partielle)).clicked() {
                self.pipette = false;
                k.cible = None;
            }
            let aide = "Vous cliquez une couleur du vêtement, et elle seule change.";
            if ui.add(bascule("Une seule couleur", partielle)).on_hover_text(aide).clicked() && !partielle {
                self.pipette = true;
            }
            if self.pipette {
                ui.label(RichText::new(if ui.available_width() > 150.0 { "Cliquez-la sur la vue." } else { "Cliquez-la." }).color(teinte().garder));
            } else if let Some(x) = &mut k.cible {
                ui.color_edit_button_srgb(&mut x.couleur).main().on_hover_text("Couleur à changer");
                if ui.button("Pointer").on_hover_text("La choisir en cliquant sur le vêtement").clicked() {
                    self.pipette = true;
                }
            }
        });
        let largeur = ((ui.available_width() - 284.0) / 2.0).clamp(40.0, 220.0);
        if let Some(x) = k.cible.as_mut().filter(|_| !self.pipette) {
            ui.horizontal(|ui| {
                let l = titre(ui, "Étendue");
                ui.spacing_mut().slider_width = largeur;
                ui.add(egui::Slider::new(&mut x.marge, 1.0..=100.0).integer())
                    .labelled_by(l)
                    .on_hover_text("Plus haut : les couleurs voisines changent aussi.");
            });
        }
        egui::Grid::new("couleurs").num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.spacing_mut().slider_width = largeur;
            for (rang, (nom, valeur, max, unite)) in [
                ("Teinte", &mut k.teinte, 180.0, "°"),
                ("Saturation", &mut k.saturation, 100.0, ""),
                ("Luminosité", &mut k.luminosite, 100.0, ""),
                ("Contraste", &mut k.contraste, 100.0, ""),
            ]
            .into_iter()
            .enumerate()
            {
                let l = ui.label(nom);
                ui.add(egui::Slider::new(valeur, -max..=max).integer().suffix(unite)).labelled_by(l.id);
                if rang % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        if k != depart.couleurs {
            self.poser(i, e, Retouche { couleurs: k, ..depart });
        }
    }

    pub(super) fn image(&mut self, ui: &mut egui::Ui, i: usize, e: &Entree) {
        let depart = e.retouche.clone().unwrap_or(Retouche { base: e.index, ..Default::default() });
        let mut ligne = |nom: &str, texte: &str| {
            ui.horizontal(|ui| {
                let r = ui.add_sized([190.0, 32.0], egui::Button::new(nom)).clicked();
                ui.add(egui::Label::new(petit(texte)).wrap());
                r
            })
            .inner
        };
        if ligne("Dessiner dessus…", "Dans Photoshop, Paint… Enregistrez en PNG, la vue se met à jour.") {
            let fait = self.sortir_image(i, e).and_then(|nom| {
                let f = self.retouches.read().unwrap().dossier.join(nom);
                // La fenêtre « Ouvrir avec » de Windows : l'ouverture simple lance souvent une visionneuse.
                lancer("rundll32", format!("shell32.dll,OpenAs_RunDLL {}", f.display())).map_err(|e| e.to_string())
            });
            self.erreur_edition = fait.err();
        }
        if ligne("Prendre une autre image…", "PNG ou JPEG, mis à la taille de l'image d'origine.") {
            if let Some(f) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg"]).pick_file() {
                self.erreur_edition = self.prendre_image(i, e, &f).err();
            }
        }
        let Some(nom) = &depart.image else { return };
        if ligne("Montrer le fichier", nom) {
            let f = self.retouches.read().unwrap().dossier.join(nom);
            let _ = lancer("explorer", format!("/select,\"{}\"", f.display()));
        }
        if ligne("Reprendre l'image du pack", "Votre fichier reste dans le dossier des retouches.") {
            self.poser(i, e, Retouche { image: None, ..depart });
        }
    }
}

/// Teintes courantes, un peu éteintes comme du tissu.
const NUANCES: [(&str, [u8; 3]); 10] = [
    ("Noir", [30, 30, 32]),
    ("Gris", [128, 128, 128]),
    ("Blanc", [232, 231, 227]),
    ("Beige", [196, 172, 138]),
    ("Marron", [98, 64, 42]),
    ("Rouge", [158, 32, 36]),
    ("Jaune", [212, 168, 48]),
    ("Vert", [54, 100, 64]),
    ("Bleu", [38, 84, 140]),
    ("Rose", [214, 132, 158]),
];

/// Libellé de largeur fixe, pour que les réglages commencent au même endroit.
fn titre(ui: &mut egui::Ui, nom: &str) -> egui::Id {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(60.0, 30.0), egui::Sense::hover());
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    ui.label(nom).id
}
