//! Fenêtre des paramètres : apparence, mises à jour, à propos.

use super::style::{bascule, petit, principal, teinte, Main};
use super::{mo, Application};
use crate::maj::{self, Nouvelle, Recherche, Source, DEPOT, VERSION};
use eframe::egui::{self, vec2, RichText};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

pub enum EtatMaj {
    Repos,
    Recherche(Receiver<Result<Recherche, String>>),
    AJour,
    Aucune,
    Disponible(Nouvelle),
    Installation(Nouvelle, Arc<AtomicU64>, Receiver<Result<(), String>>),
    /// En place : elle sert au prochain démarrage.
    Prete(String),
    Echec(String),
}

pub struct Maj {
    pub etat: EtatMaj,
    /// Notée au démarrage : après l'échange, c'est la nouvelle version qui porte ce nom.
    exe: Option<PathBuf>,
}

impl Maj {
    pub fn new(ctx: &egui::Context, auto: bool) -> Self {
        let mut m = Self { etat: EtatMaj::Repos, exe: std::env::current_exe().ok() };
        if cfg!(test) {
            return m;
        }
        if let Some(exe) = m.exe.clone() {
            std::thread::spawn(move || {
                // Après un redémarrage, l'ancien programme met un instant à se fermer.
                for _ in 0..3 {
                    maj::nettoyer(&exe);
                    std::thread::sleep(std::time::Duration::from_secs(3));
                }
            });
        }
        if auto {
            m.chercher(ctx);
        }
        m
    }

    pub fn chercher(&mut self, ctx: &egui::Context) {
        let (envoi, recu) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = envoi.send(maj::chercher(&Source::officielle(), VERSION).map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
        self.etat = EtatMaj::Recherche(recu);
    }

    fn installer(&mut self, ctx: &egui::Context, n: Nouvelle) {
        let Some(exe) = self.exe.clone() else {
            self.etat = EtatMaj::Echec("emplacement du logiciel inconnu".into());
            return;
        };
        let (envoi, recu) = channel();
        let fait = Arc::new(AtomicU64::new(0));
        let (ctx, f, quoi) = (ctx.clone(), fait.clone(), n.clone());
        std::thread::spawn(move || {
            let _ = envoi.send(maj::installer(&Source::officielle(), &quoi, &exe, &f).map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
        self.etat = EtatMaj::Installation(n, fait, recu);
    }

    pub fn avancer(&mut self, ctx: &egui::Context, auto: bool) {
        match &self.etat {
            EtatMaj::Recherche(r) => match r.try_recv() {
                Ok(Ok(Recherche::AJour)) => self.etat = EtatMaj::AJour,
                Ok(Ok(Recherche::Aucune)) => self.etat = EtatMaj::Aucune,
                Ok(Ok(Recherche::Nouvelle(n))) if auto => self.installer(ctx, n),
                Ok(Ok(Recherche::Nouvelle(n))) => self.etat = EtatMaj::Disponible(n),
                Ok(Err(e)) => self.etat = EtatMaj::Echec(e),
                Err(_) => {}
            },
            EtatMaj::Installation(n, _, r) => match r.try_recv() {
                Ok(Ok(())) => self.etat = EtatMaj::Prete(n.version.clone()),
                Ok(Err(e)) => self.etat = EtatMaj::Echec(e),
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            },
            _ => {}
        }
    }
}

impl Application {
    /// Relance le logiciel sur la nouvelle version, une fois les choix enregistrés.
    pub(super) fn redemarrer(&mut self, ctx: &egui::Context) {
        self.enregistrer();
        if self.session.as_ref().is_some_and(|s| s.a_enregistrer.is_some()) {
            return;
        }
        let Some(exe) = &self.maj.exe else { return };
        let mut c = std::process::Command::new(exe);
        if let Some(s) = &self.session {
            c.arg(&s.catalogue.racine);
        }
        match c.spawn() {
            Ok(_) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => self.maj.etat = EtatMaj::Echec(format!("redémarrage impossible : {e}")),
        }
    }

    pub(super) fn fenetre_parametres(&mut self, ctx: &egui::Context) {
        let mut ouverte = true;
        let cadre = egui::Frame::popup(&ctx.global_style()).inner_margin(20);
        let r = egui::Modal::new(egui::Id::unique("parametres")).frame(cadre).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.horizontal(|ui| {
                ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(52.0, 52.0)).alt_text("Logo SC"));
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.heading("SuperClothes");
                    let portable = std::env::current_exe().is_ok_and(|f| super::reglages_portables(&f).is_some());
                    ui.label(petit(format!("Version {VERSION}{}", if portable { ", portable" } else { "" })));
                });
            });

            partie(ui, "Apparence");
            ui.horizontal(|ui| {
                let noir = self.reglages.theme_noir;
                for (nom, n) in [("Blanc", false), ("Noir", true)] {
                    if ui.add(bascule(nom, noir == n)).clicked() && noir != n {
                        self.changer_theme(ui.ctx());
                    }
                }
            });

            partie(ui, "Mises à jour");
            let mut auto = !self.reglages.maj_manuelle;
            if ui.checkbox(&mut auto, "Installer les nouvelles versions toutes seules").main().changed() {
                self.reglages.maj_manuelle = !auto;
                self.reglages.ecrire();
            }
            self.etat_maj(ui);

            partie(ui, "À propos");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label("Fait avec");
                coeur(ui);
                ui.label("par");
                ui.label(RichText::new("Laugh").strong());
            });
            let lien = |ui: &mut egui::Ui, nom: &str, adresse: String| {
                ui.hyperlink_to(RichText::new(nom).color(teinte().garder), &adresse).on_hover_text(&adresse);
            };
            lien(ui, DEPOT.trim_start_matches("https://"), DEPOT.into());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for (nom, suite) in [("Signaler un problème", "/issues"), ("Licence GPL 3", "/blob/main/LICENSE")] {
                    lien(ui, nom, format!("{DEPOT}{suite}"));
                }
            });

            ui.add_space(14.0);
            ouverte = !ui.button("Fermer").clicked();
        });
        self.parametres = ouverte && !r.should_close();
    }

    fn etat_maj(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (texte, rouge) = match &self.maj.etat {
            EtatMaj::Repos => ("Vous n'avez pas encore cherché.".into(), false),
            EtatMaj::Recherche(_) => ("Recherche en cours…".into(), false),
            EtatMaj::AJour => ("Vous avez la dernière version.".into(), false),
            EtatMaj::Aucune => ("Aucune version n'est encore publiée.".into(), false),
            EtatMaj::Disponible(n) => (format!("La version {} est disponible ({} Mo).", n.version, mo(n.taille as usize)), false),
            EtatMaj::Installation(n, fait, _) => {
                (format!("Téléchargement de la version {} : {} %", n.version, fait.load(Ordering::Relaxed) * 100 / n.taille), false)
            }
            EtatMaj::Prete(v) => (format!("La version {v} est installée. Elle servira au prochain démarrage."), false),
            EtatMaj::Echec(e) => (format!("Mise à jour impossible : {e}."), true),
        };
        let texte = if rouge { RichText::new(texte).color(teinte().retirer) } else { petit(texte).size(13.5) };
        ui.add(egui::Label::new(texte).wrap());
        match &self.maj.etat {
            EtatMaj::Disponible(n) => {
                let n = n.clone();
                if ui.add(principal("Installer cette version")).clicked() {
                    self.maj.installer(&ctx, n);
                }
            }
            EtatMaj::Prete(_) => {
                if ui.add(principal("Redémarrer maintenant")).clicked() {
                    self.redemarrer(&ctx);
                }
            }
            EtatMaj::Recherche(_) | EtatMaj::Installation(..) => {
                ui.add_enabled(false, egui::Button::new("Rechercher"));
            }
            _ => {
                if ui.button("Rechercher").clicked() {
                    self.maj.chercher(&ctx);
                }
            }
        }
    }
}

fn partie(ui: &mut egui::Ui, nom: &str) {
    ui.add_space(8.0);
    ui.separator();
    ui.label(RichText::new(nom).size(16.0));
}

fn coeur(ui: &mut egui::Ui) {
    let (rect, r) = ui.allocate_exact_size(vec2(15.0, 18.0), egui::Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "amour"));
    let (c, rouge) = (rect.center(), teinte().retirer);
    let p = ui.painter();
    // Deux ronds et la pointe, tangente aux ronds.
    p.circle_filled(c + vec2(-3.3, -2.2), 3.9, rouge);
    p.circle_filled(c + vec2(3.3, -2.2), 3.9, rouge);
    let pointe = vec![c + vec2(-6.3, 0.3), c + vec2(0.0, -2.6), c + vec2(6.3, 0.3), c + vec2(0.0, 7.0)];
    p.add(egui::Shape::convex_polygon(pointe, rouge, egui::Stroke::NONE));
}
