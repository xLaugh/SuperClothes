//! Fenêtre d'export : réglages, résumé, avancement et résultat du contrôle.

use super::{mo, pluriel};
use super::style::{bascule, petit, principal, teinte, Main};
use crate::allegement::{Niveau, Poids, SEUIL};
use crate::catalogue::Catalogue;
use crate::choix::Choix;
use crate::export::{executer, nettoyer_nom, preparer, Avancement, Bilan, Mode, Options, Plan};
use crate::retouche::Retouches;
use crate::verification::{verifier, Rapport};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

enum Etat {
    Reglages,
    Copie(Receiver<Result<PathBuf, String>>),
    Controle(PathBuf, Receiver<Result<Rapport, String>>),
    Fini(PathBuf, Result<Rapport, String>),
}

struct Calcul {
    options: Options,
    plan: Result<Plan, String>,
}

pub struct FenetreExport {
    options: Options,
    etat: Etat,
    calcul: Option<Calcul>,
    avancement: Arc<Avancement>,
    bilan: Option<Bilan>,
    erreur: Option<String>,
}

impl FenetreExport {
    pub fn new(c: &Catalogue) -> Self {
        // Un pack ouvert seul ne doit pas recevoir son propre export.
        let base = if crate::catalogue::est_pack(&c.racine) {
            c.racine.parent().unwrap_or(&c.racine).to_path_buf()
        } else {
            c.racine.clone()
        };
        Self {
            options: Options {
                nom: "mes_vetements".into(),
                parent: base.join("exports"),
                mode: Mode::Fusion,
                inclure_indecis: false,
                autres_fichiers: false,
                allegement: Niveau::Aucun,
            },
            etat: Etat::Reglages,
            calcul: None,
            avancement: Default::default(),
            bilan: None,
            erreur: None,
        }
    }

    /// Affiche la fenêtre ; renvoie faux quand elle doit se fermer.
    pub fn afficher(&mut self, ctx: &egui::Context, c: &Arc<Catalogue>, choix: &Choix, retouches: &Retouches, poids: &[Poids]) -> bool {
        self.avancer(ctx, c);
        let mut ouverte = true;
        let cadre = egui::Frame::popup(&ctx.global_style()).inner_margin(20);
        let reponse = egui::Modal::new(egui::Id::unique("export")).frame(cadre).show(ctx, |ui| {
            ui.set_width(620.0);
            ui.heading("Exporter un pack");
            ui.add_space(4.0);
            match &self.etat {
                Etat::Reglages => ouverte = self.reglages(ui, c, choix, retouches, poids),
                Etat::Copie(_) | Etat::Controle(..) => self.progression(ui),
                Etat::Fini(..) => ouverte = self.resultat(ui),
            }
        });
        let occupe = matches!(self.etat, Etat::Copie(_) | Etat::Controle(..));
        ouverte && (occupe || !reponse.should_close())
    }

    fn avancer(&mut self, ctx: &egui::Context, _c: &Arc<Catalogue>) {
        match &self.etat {
            Etat::Copie(r) => match r.try_recv() {
                Ok(Ok(dossier)) => {
                    let (envoi, recu) = channel();
                    self.bilan = (self.options.allegement != Niveau::Aucun)
                        .then(|| self.avancement.allegement.lock().unwrap().clone());
                    self.avancement = Default::default();
                    let (a, d, ctx) = (self.avancement.clone(), dossier.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let _ = envoi.send(verifier(&d, &a).map_err(|e| format!("{e:#}")));
                        ctx.request_repaint();
                    });
                    self.etat = Etat::Controle(dossier, recu);
                }
                Ok(Err(e)) => {
                    self.erreur = Some(e);
                    self.calcul = None;
                    self.etat = Etat::Reglages;
                }
                Err(_) => {}
            },
            Etat::Controle(d, r) => {
                if let Ok(x) = r.try_recv() {
                    self.etat = Etat::Fini(d.clone(), x);
                }
            }
            _ => {}
        }
        if matches!(self.etat, Etat::Copie(_) | Etat::Controle(..)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn reglages(&mut self, ui: &mut egui::Ui, c: &Arc<Catalogue>, choix: &Choix, retouches: &Retouches, poids: &[Poids]) -> bool {
        // Sur une petite fenêtre, les réglages défilent et les boutons restent visibles.
        let haut = (ui.ctx().content_rect().height() - 300.0).max(200.0);
        egui::ScrollArea::vertical().max_height(haut).show(ui, |ui| self.champs(ui, c, choix, poids));

        let a_jour = self.calcul.as_ref().is_some_and(|k| k.options == self.options);
        if !a_jour {
            self.calcul = Some(Calcul {
                options: self.options.clone(),
                plan: preparer(c, choix, retouches, &self.options).map_err(|e| format!("{e:#}")),
            });
        }
        ui.add_space(4.0);
        ui.separator();
        let destination = self.options.parent.join(nettoyer_nom(&self.options.nom));
        let pret = match &self.calcul.as_ref().unwrap().plan {
            Err(e) => {
                ui.colored_label(teinte().retirer, e);
                false
            }
            Ok(p) if p.gardes + p.images == 0 => {
                ui.colored_label(teinte().retirer, "Rien n'est marqué « garder » pour l'instant.");
                false
            }
            Ok(p) => {
                let images = match p.images {
                    0 => String::new(),
                    n => format!(", {}", pluriel(n, "tatouage ou maquillage")),
                };
                let titre = format!("{}{images}, {} Mo", pluriel(p.gardes, "vêtement"), p.octets.div_ceil(1 << 20));
                ui.label(RichText::new(titre).strong().size(17.0));
                let mut details = Vec::new();
                if p.deplaces > 0 {
                    details.push(format!("{} changent de numéro", p.deplaces));
                }
                if p.modifies > 0 {
                    details.push(format!("{} avec vos modifications", p.modifies));
                }
                if p.vides > 0 {
                    details.push(format!("{} places occupées par un modèle invisible", p.vides));
                }
                if !details.is_empty() {
                    ui.label(petit(details.join(", ") + "."));
                }
                ui.add(egui::Label::new(petit(format!("Sera écrit dans {}", destination.display()))).wrap());
                egui::ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                    for a in &p.avertissements {
                        ui.add(egui::Label::new(petit(format!("• {a}"))).wrap());
                    }
                });
                let existe = destination.exists();
                if existe {
                    ui.colored_label(teinte().retirer, "Ce dossier existe déjà. Choisissez un autre nom : rien n'est jamais écrasé.");
                }
                !existe
            }
        };
        if let Some(e) = &self.erreur {
            ui.add(egui::Label::new(RichText::new(format!("L'export a échoué : {e}")).color(teinte().retirer)).wrap());
        }
        ui.add_space(8.0);
        let mut ouverte = true;
        ui.horizontal(|ui| {
            if ui.add_enabled(pret, principal("Exporter ce pack")).clicked() {
                let Some(Calcul { options, plan: Ok(plan) }) = self.calcul.take() else { return };
                self.erreur = None;
                self.avancement = Default::default();
                let (envoi, recu) = channel();
                let (c, a, ctx) = (c.clone(), self.avancement.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let _ = envoi.send(executer(&c, &plan, &options, &a).map_err(|e| format!("{e:#}")));
                    ctx.request_repaint();
                });
                self.etat = Etat::Copie(recu);
            }
            ouverte = !ui.button("Fermer").clicked();
        });
        ouverte
    }

    fn champs(&mut self, ui: &mut egui::Ui, c: &Catalogue, choix: &Choix, poids: &[Poids]) {
        let o = &mut self.options;
        egui::Grid::new("grille_export").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            let l = ui.label("Nom du pack");
            ui.add(egui::TextEdit::singleline(&mut o.nom).desired_width(300.0)).labelled_by(l.id);
            ui.end_row();
            ui.label("Dossier");
            ui.horizontal(|ui| {
                if ui.button("Changer…").clicked() {
                    if let Some(d) = rfd::FileDialog::new().set_directory(c.racine.as_path()).pick_folder() {
                        o.parent = d;
                    }
                }
                ui.add(egui::Label::new(petit(o.parent.display().to_string())).truncate());
            });
            ui.end_row();
        });
        ui.add_space(6.0);
        for (mode, titre, texte) in [
            (
                Mode::Fusion,
                "Un seul pack",
                "Tout est réuni et renuméroté à partir de 0. Les tenues déjà enregistrées avec les anciens packs ne correspondront plus.",
            ),
            (
                Mode::ParPack,
                "Un pack par pack d'origine, sans trous",
                "Mêmes noms de collection, mais les numéros qui suivent un vêtement retiré descendent. Les tenues enregistrées qui s'en servent changent.",
            ),
            (
                Mode::ParPackNumerosGardes,
                "Un pack par pack d'origine, mêmes numéros",
                "Un modèle invisible occupe chaque place retirée. Les tenues enregistrées restent justes ; une pièce retirée n'affiche plus rien.",
            ),
        ] {
            ui.radio_value(&mut o.mode, mode, RichText::new(titre).strong()).main();
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                ui.add(egui::Label::new(petit(texte)).wrap());
            });
        }
        ui.add_space(4.0);
        ui.checkbox(&mut o.inclure_indecis, "Exporter aussi les vêtements sans décision").main();
        let images = c.vetements.iter().filter(|v| v.est_image() && choix.de(&v.cle).is_none()).count();
        let autres: usize = images + c.packs.iter().map(|p| p.autres.len()).sum::<usize>();
        if autres > 0 {
            ui.checkbox(&mut o.autres_fichiers, format!("Exporter aussi les tatouages et maquillages sans décision ({autres})")).main();
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Alléger les textures").strong());
            ui.label(petit("(optionnel)"));
        });
        ui.horizontal_wrapped(|ui| {
            for (n, nom) in [
                (Niveau::Aucun, "Non"),
                (Niveau::Signales, "Fichiers lourds"),
                (Niveau::Tous, "Tous les fichiers"),
                (Niveau::Reduits, "Tous, images réduites"),
            ] {
                if ui.add(bascule(nom, o.allegement == n)).clicked() {
                    o.allegement = n;
                }
            }
        });
        let lourds = match &self.calcul {
            Some(Calcul { plan: Ok(p), .. }) => {
                p.exportes.iter().filter(|i| !p.intacts.contains(i)).filter_map(|i| poids.get(*i)).filter(|p| p.textures > SEUIL).count()
            }
            _ => 0,
        };
        let texte = match o.allegement {
            Niveau::Aucun if lourds > 0 => format!(
                "Les fichiers sont copiés tels quels. {lourds} élément(s) gardé(s) dépassent 16 Mo et risquent de ne pas s'afficher : « Fichiers lourds » est conseillé."
            ),
            Niveau::Aucun if poids.is_empty() => "Les fichiers sont copiés tels quels.".into(),
            Niveau::Aucun => "Les fichiers sont copiés tels quels. Rien de ce qui est gardé n'a besoin d'être allégé.".into(),
            Niveau::Signales => format!(
                "Compresse seulement les fichiers de plus de 16 Mo ({lourds} ici), et réduit l'image si cela ne suffit pas. Différence à peine visible."
            ),
            Niveau::Tous => "Compresse aussi les autres fichiers, sans réduire leur image. Le gain hors fichiers lourds reste modeste.".into(),
            Niveau::Reduits => "Limite en plus les images à 2048 pixels de côté : c'est le plus gros gain, avec un peu moins de détail de près.".into(),
        };
        ui.add(egui::Label::new(petit(texte)).wrap());
    }

    fn progression(&self, ui: &mut egui::Ui) {
        let (fait, total) =
            (self.avancement.fait.load(Ordering::Relaxed), self.avancement.total.load(Ordering::Relaxed));
        let copie = matches!(self.etat, Etat::Copie(_));
        ui.label(if copie && self.options.allegement != Niveau::Aucun { "Copie et allègement des fichiers" } else if copie { "Copie des fichiers" } else { "Contrôle du pack : chaque modèle et chaque texture est relu" });
        ui.add(
            egui::ProgressBar::new(if total == 0 { 0.0 } else { fait as f32 / total as f32 })
                .corner_radius(2)
                .fill(teinte().garder_plein),
        );
        ui.label(petit(format!("{fait} sur {total}")));
        if copie && ui.button("Annuler l'export").clicked() {
            self.avancement.annule.store(true, Ordering::Relaxed);
        }
    }

    fn resultat(&self, ui: &mut egui::Ui) -> bool {
        let Etat::Fini(dossier, rapport) = &self.etat else { return true };
        match rapport {
            Err(e) => {
                ui.colored_label(teinte().retirer, format!("Le pack est écrit, mais son contrôle a échoué : {e}"));
            }
            Ok(r) => {
                let (titre, couleur) = match r.erreurs.len() {
                    0 if r.avertissements.is_empty() => ("Pack écrit et contrôlé, sans erreur".into(), teinte().garder),
                    0 => ("Pack écrit et contrôlé, sans erreur. À lire :".into(), teinte().garder),
                    n => (format!("Pack écrit, mais le contrôle relève {n} erreur(s)"), teinte().retirer),
                };
                ui.label(RichText::new(titre).color(couleur).size(17.0));
                let images = match r.images {
                    0 => String::new(),
                    n => format!("{}, ", pluriel(n, "tatouage ou maquillage")),
                };
                ui.label(format!("{} vêtements, {images}{} textures, {} fichiers relus.", r.vetements, r.textures, r.fichiers));
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for e in &r.erreurs {
                        ui.add(egui::Label::new(RichText::new(e).color(teinte().retirer)).wrap());
                    }
                    for a in &r.avertissements {
                        ui.add(egui::Label::new(petit(format!("• {a}"))).wrap());
                    }
                });
            }
        }
        if let Some(b) = &self.bilan {
            let n = b.sans_perte + b.compresses + b.reduits;
            let mut t = format!("Mémoire des textures : {} Mo avant, {} Mo après. {n} fichier(s) allégé(s)", mo(b.avant), mo(b.apres));
            if n > 0 {
                t += &format!(", dont {} sans changer un pixel, {} compressés et {} réduits", b.sans_perte, b.compresses, b.reduits);
            }
            t += ".";
            if b.refuses > 0 {
                t += &format!(" {} gardé(s) tels quels, leur structure étant inhabituelle.", b.refuses);
            }
            ui.add(egui::Label::new(t).wrap());
            ui.label(petit("Le détail est dans allegement.csv."));
        }
        ui.add(egui::Label::new(petit(dossier.display().to_string())).wrap());
        if !dossier.join("fxmanifest.lua").exists() {
            let nom = dossier.file_name().unwrap_or_default().to_string_lossy();
            let t = format!("Ce dossier contient plusieurs ressources. Sur le serveur, nommez-le [{nom}], avec les crochets : sans eux, FiveM ne les trouve pas.");
            ui.add(egui::Label::new(t).wrap());
        }
        ui.label(petit("correspondance.csv donne l'ancien et le nouveau numéro de chaque vêtement. Essayez le pack sur le serveur de test avant la production."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(principal("Ouvrir le dossier")).clicked() {
                let _ = std::process::Command::new("explorer").arg(dossier).spawn();
            }
            !ui.button("Fermer").clicked()
        })
        .inner
    }
}

#[cfg(test)]
impl FenetreExport {
    pub fn destination_essai(&mut self, parent: &std::path::Path) {
        self.options.parent = parent.to_path_buf();
    }

    pub fn niveau_essai(&self) -> Niveau {
        self.options.allegement
    }

    pub fn resultat_essai(&self) -> Option<(PathBuf, usize)> {
        match &self.etat {
            Etat::Fini(d, r) => Some((d.clone(), r.as_ref().expect("contrôle terminé").erreurs.len())),
            _ => None,
        }
    }
}
