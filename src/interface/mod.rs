//! Fenêtre principale : types à gauche, vêtements au centre, grande vue à droite.

mod atelier;
mod barre;
mod edition;
mod export;
mod fiche;
mod parametres;
mod style;

use crate::allegement::{Niveau, Poids, SEUIL};
use crate::catalogue::{Catalogue, Emplacement, Sexe, ACCESSOIRES, COMPOSANTS, IMAGES};
use crate::choix::{Choix, Decision};
use crate::rendu::Vue;
use crate::retouche::{ParTexture, Retouches};
use atelier::{peser_tout, Cle, Demande, Gain, GrandeVue, Partage, Vignettes, COTE_VIGNETTE};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Key, Rect, Sense, Stroke, StrokeKind};
use export::FenetreExport;
use fiche::Onglet;
use parametres::Maj;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime};
use style::{bascule, doux, fond_studio, petit, plein, principal, teinte, Main};

/// Vignettes gardées en mémoire (environ 150 Ko chacune).
const MAX_VIGNETTES: usize = 900;

#[derive(Clone, Copy, PartialEq)]
enum Filtre {
    Tous,
    ADecider,
    Gardes,
    Retires,
    Modifies,
    Lourds,
    Problemes,
}

/// Ce que « Annuler » sait défaire.
enum Action {
    Decisions(Vec<(usize, Option<Decision>)>),
    Apparence(usize, Option<ParTexture>),
}

enum Image {
    Attente,
    Prete(egui::TextureHandle),
    Erreur(String),
}

struct Vignette {
    image: Image,
    vue_le: u64,
    /// Retouche montrée, et retouche voulue : l'ancienne image reste en attendant la neuve.
    version: u64,
    voulue: u64,
}

/// Tout ce qui dépend du dossier ouvert.
struct Session {
    catalogue: Arc<Catalogue>,
    choix: Choix,
    vignettes: Vignettes,
    images: HashMap<Cle, Vignette>,
    grande: GrandeVue,
    apercu: Option<(Demande, egui::TextureHandle)>,
    erreur_apercu: Option<String>,
    infos: (usize, String),
    /// Mémoire de chaque vêtement ; vide tant que la pesée n'est pas finie.
    poids: Vec<Poids>,
    pesee: Receiver<Vec<Poids>>,
    comparer: Option<Niveau>,
    gains: Option<[Gain; 2]>,
    vue: Option<Vue>,
    demande: Option<Demande>,

    sexe: Sexe,
    emplacement: Emplacement,
    pack: Option<usize>,
    filtre: Filtre,
    /// Vêtements affichés. Figés tant que les filtres ne changent pas, pour que
    /// la grille ne bouge pas sous la souris pendant le tri.
    liste: Vec<usize>,
    actif: usize,
    texture: usize,
    selection: BTreeSet<usize>,
    defiler: bool,
    colonnes: usize,
    historique: Vec<Action>,
    retouches: Partage,
    /// Onglets « Couleurs » et « Image », et bouton « ajouter » des variantes.
    edition: bool,
    onglet: Onglet,
    /// Le prochain clic dans la vue choisit la couleur à changer.
    pipette: bool,
    pointe: Option<[usize; 2]>,
    /// Vêtement dont un curseur est en train de glisser.
    geste: Option<usize>,
    modifiable: Option<(PathBuf, Result<(), String>)>,
    erreur_edition: Option<String>,
    dates: HashMap<String, SystemTime>,
    derniere_ronde: Instant,
    /// La vue a été tournée, zoomée ou déplacée à la main.
    bougee: bool,
    /// Dernière texture amenée à l'écran dans la rangée.
    montree: Cle,
    a_enregistrer: Option<Instant>,
    /// Total, reste à décider, lourds.
    comptes: BTreeMap<(Sexe, Emplacement), [usize; 3]>,
    /// Numéro de l'image en cours, pour savoir quelles vignettes sont à l'écran.
    image: u64,
}

pub struct Application {
    session: Option<Session>,
    chargement: Option<(PathBuf, Receiver<Result<Catalogue, String>>)>,
    message: Option<String>,
    export: Option<FenetreExport>,
    parametres: bool,
    maj: Maj,
    reglages: Reglages,
    logo: egui::TextureHandle,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Reglages {
    dossier: Option<PathBuf>,
    theme_noir: bool,
    maj_manuelle: bool,
}

impl Reglages {
    fn lire() -> Self {
        let texte = fichier_reglages().and_then(|f| std::fs::read_to_string(f).ok());
        texte.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Un échec est sans gravité : on perd seulement le confort de la réouverture.
    fn ecrire(&self) {
        if let (Some(f), Ok(t)) = (fichier_reglages(), serde_json::to_string_pretty(self)) {
            let _ = f.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(f, t);
        }
    }
}

fn fichier_reglages() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let exe = std::env::current_exe().ok();
    if let Some(f) = exe.as_deref().and_then(reglages_portables) {
        return Some(f);
    }
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("SuperClothes").join("reglages.json"))
}

/// La version portable se reconnaît à `portable.txt`, posé à côté du programme : ses réglages restent avec elle.
fn reglages_portables(exe: &Path) -> Option<PathBuf> {
    let d = exe.parent()?;
    d.join("portable.txt").is_file().then(|| d.join("reglages.json"))
}

pub const LOGO: &[u8] = include_bytes!("../../assets/logo.png");

fn image_logo() -> egui::ColorImage {
    let i = image::load_from_memory(LOGO).expect("logo intégré").into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i)
}

impl Application {
    pub fn new(ctx: &egui::Context, demande: Option<PathBuf>) -> Self {
        style::installer(ctx);
        let reglages = Reglages::lire();
        style::appliquer(ctx, reglages.theme_noir);
        let dernier = reglages.dossier.clone();
        let logo = ctx.load_texture("logo", image_logo(), egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
        let mut a = Self { session: None, chargement: None, message: None, export: None, parametres: false, maj: Maj::new(ctx, !reglages.maj_manuelle), reglages, logo };
        if let Some(d) = demande.or(dernier).filter(|d| d.is_dir()) {
            a.ouvrir(ctx, &d);
        }
        a
    }

    fn ouvrir(&mut self, ctx: &egui::Context, dossier: &Path) {
        self.enregistrer();
        // Recomposé pour n'avoir qu'une sorte de séparateur à l'affichage.
        let dossier = &dossier.components().collect::<PathBuf>();
        let (envoi, recu) = channel();
        let (d, ctx) = (dossier.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let _ = envoi.send(Catalogue::ouvrir(&d).map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
        self.message = None;
        self.chargement = Some((dossier.to_path_buf(), recu));
    }

    fn enregistrer(&mut self) {
        if let Some(s) = &mut self.session {
            if s.a_enregistrer.take().is_some() {
                if let Err(e) = s.choix.enregistrer().and_then(|_| s.retouches.read().unwrap().enregistrer()) {
                    self.message = Some(format!("{e:#}"));
                    s.a_enregistrer = Some(Instant::now() + Duration::from_secs(3));
                }
            }
        }
    }

    fn recevoir(&mut self, ctx: &egui::Context) {
        let Some((dossier, r)) = &self.chargement else { return };
        let Ok(resultat) = r.try_recv() else { return };
        match resultat {
            Ok(c) => {
                self.reglages.dossier = Some(dossier.clone());
                self.reglages.ecrire();
                let s = Session::new(c, ctx);
                self.message = s.choix.avertissement.clone().or(s.retouches.read().unwrap().avertissement.clone());
                self.session = Some(s);
            }
            Err(e) => self.message = Some(e),
        }
        self.chargement = None;
    }

    pub fn dessiner(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.recevoir(&ctx);
        self.maj.avancer(&ctx, !self.reglages.maj_manuelle);
        if let Some(s) = &mut self.session {
            s.image += 1;
            s.recevoir(&ctx);
            s.surveiller(&ctx);
            match s.a_enregistrer {
                Some(t) if t <= Instant::now() => self.enregistrer(),
                Some(t) => ctx.request_repaint_after(t - Instant::now()),
                None => {}
            }
        }
        let fenetre = self.export.is_some() || self.parametres;
        let depose = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(d) = depose.filter(|d| d.is_dir() && !fenetre) {
            self.ouvrir(&ctx, &d);
        }

        if fenetre {
            // Le fond ne répond plus, y compris aux lecteurs d'écran, sans changer d'aspect.
            ui.visuals_mut().disabled_alpha = 1.0;
            ui.disable();
        }
        self.entete(ui);
        if let Some(m) = self.message.clone() {
            egui::Panel::top("message").show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(teinte().retirer, m);
                    if ui.button("Fermer").clicked() {
                        self.message = None;
                    }
                });
            });
        }
        match &mut self.session {
            Some(s) => {
                if !fenetre {
                    s.clavier(&ctx);
                }
                s.types(ui);
                s.detail(ui);
                egui::CentralPanel::default().show(ui, |ui| s.grille(ui));
                s.demander();
            }
            None => {
                egui::CentralPanel::default().show(ui, |ui| self.accueil(ui));
            }
        }
        if let (Some(f), Some(s)) = (&mut self.export, &self.session) {
            if !f.afficher(&ctx, &s.catalogue, &s.choix, &s.retouches.read().unwrap(), &s.poids) {
                self.export = None;
            }
        }
        if self.parametres {
            self.fenetre_parametres(&ctx);
        }
        barre::commandes(&ctx, self.export.is_some() || self.parametres);
        barre::bords(&ctx);
        montrer_focus(&ctx);
    }

    fn choisir_dossier(&mut self, ctx: &egui::Context) {
        let mut d = rfd::FileDialog::new().set_title("Dossier qui contient les packs de vêtements");
        if let Some(s) = &self.session {
            d = d.set_directory(&s.catalogue.racine);
        }
        if let Some(d) = d.pick_folder() {
            self.ouvrir(ctx, &d);
        }
    }

    fn accueil(&mut self, ui: &mut egui::Ui) {
        if self.chargement.is_some() {
            return;
        }
        ui.add_space(ui.available_height() * 0.3);
        ui.vertical_centered(|ui| {
            ui.heading("Quels packs voulez-vous trier ?");
            ui.label(doux("Choisissez un pack, ou le dossier qui en contient plusieurs. Les packs ne sont jamais modifiés."));
            ui.add_space(8.0);
            if ui.add(principal("Ouvrir un dossier de packs…")).clicked() {
                self.choisir_dossier(ui.ctx());
            }
        });
    }
}

impl eframe::App for Application {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.dessiner(ui);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.enregistrer();
    }
}

/// Mettre à `true` pour rendre l'édition des couleurs et des images. Les tests l'activent toujours.
const EDITION: bool = false;

fn tous_emplacements() -> impl Iterator<Item = Emplacement> {
    (0..COMPOSANTS.len() as u8)
        .map(Emplacement::Composant)
        .chain((0..ACCESSOIRES.len() as u8).map(Emplacement::Accessoire))
        .chain((0..IMAGES.len() as u8).map(Emplacement::Image))
}

impl Session {
    fn new(c: Catalogue, ctx: &egui::Context) -> Self {
        let catalogue = Arc::new(c);
        let premier = catalogue.vetements.first().map(|v| (v.sexe, v.emplacement));
        let (sexe, emplacement) = premier.unwrap_or((Sexe::Homme, Emplacement::Composant(11)));
        let retouches: Partage = Arc::new(RwLock::new(Retouches::charger(&catalogue.racine)));
        let mut s = Session {
            choix: Choix::charger(&catalogue.racine),
            vignettes: Vignettes::new(catalogue.clone(), retouches.clone(), ctx),
            grande: GrandeVue::new(catalogue.clone(), retouches.clone(), ctx),
            retouches,
            edition: EDITION,
            onglet: if EDITION { Onglet::Couleurs } else { Onglet::Fichier },
            pipette: false,
            pointe: None,
            geste: None,
            modifiable: None,
            erreur_edition: None,
            dates: HashMap::new(),
            derniere_ronde: Instant::now(),
            bougee: false,
            montree: (usize::MAX, 0),
            pesee: peser_tout(catalogue.clone(), ctx),
            poids: Vec::new(),
            comparer: None,
            gains: None,
            catalogue,
            images: HashMap::new(),
            apercu: None,
            erreur_apercu: None,
            infos: Default::default(),
            vue: None,
            demande: None,
            sexe,
            emplacement,
            pack: None,
            filtre: Filtre::Tous,
            liste: Vec::new(),
            actif: 0,
            texture: 0,
            selection: BTreeSet::new(),
            defiler: false,
            colonnes: 1,
            historique: Vec::new(),
            a_enregistrer: None,
            comptes: BTreeMap::new(),
            image: 0,
        };
        s.recompter();
        s.filtrer();
        s
    }

    fn compter(&self, d: Decision) -> usize {
        self.catalogue.vetements.iter().filter(|v| self.choix.de(&v.cle) == Some(d)).count()
    }

    fn lourd(&self, i: usize) -> bool {
        self.poids.get(i).is_some_and(|p| p.textures > SEUIL || p.modele > SEUIL)
    }

    fn recompter(&mut self) {
        self.comptes.clear();
        for (i, v) in self.catalogue.vetements.iter().enumerate().filter(|(_, v)| self.pack.is_none_or(|p| v.dans_pack(p))) {
            let lourd = self.lourd(i) as usize;
            // Une image sert aux deux personnages.
            for sexe in [Sexe::Homme, Sexe::Femme].into_iter().filter(|s| v.est_image() || *s == v.sexe) {
                let c = self.comptes.entry((sexe, v.emplacement)).or_default();
                c[0] += 1;
                c[1] += self.choix.de(&v.cle).is_none() as usize;
                c[2] += lourd;
            }
        }
    }

    /// Éléments du personnage, du type et du pack choisis à gauche.
    fn du_type(&self) -> impl Iterator<Item = usize> + '_ {
        self.catalogue.vetements.iter().enumerate().filter_map(|(i, v)| {
            let bon = v.emplacement == self.emplacement
                && (v.sexe == self.sexe || v.est_image())
                && self.pack.is_none_or(|p| v.dans_pack(p));
            bon.then_some(i)
        })
    }

    fn passe(&self, i: usize, f: Filtre) -> bool {
        let v = &self.catalogue.vetements[i];
        match f {
            Filtre::Tous => true,
            Filtre::ADecider => self.choix.de(&v.cle).is_none(),
            Filtre::Gardes => self.choix.de(&v.cle) == Some(Decision::Garder),
            Filtre::Retires => self.choix.de(&v.cle) == Some(Decision::Retirer),
            Filtre::Modifies => self.est_modifie(i),
            Filtre::Lourds => self.lourd(i),
            Filtre::Problemes => {
                let illisible = |k| self.images.get(&(i, k)).is_some_and(|x| matches!(x.image, Image::Erreur(_)));
                !v.problemes.is_empty() || (0..v.textures.len().max(1)).any(illisible)
            }
        }
    }

    fn filtrer(&mut self) {
        let ancien = self.courant();
        self.liste = self.du_type().filter(|&i| self.passe(i, self.filtre)).collect();
        let place = ancien.and_then(|a| self.liste.iter().position(|&i| i == a)).unwrap_or(0);
        self.selection.clear();
        self.aller(place);
    }

    fn courant(&self) -> Option<usize> {
        self.liste.get(self.actif).copied()
    }

    fn aller(&mut self, place: usize) {
        let avant = self.courant();
        self.actif = place.min(self.liste.len().saturating_sub(1));
        self.defiler = true;
        if self.courant() != avant || self.demande.is_none_or(|d| Some(d.cle.0) != self.courant()) {
            self.texture = self.courant().map_or(0, |i| self.premiere(i));
            self.vue = None;
            self.bougee = false;
            self.pipette = false;
            self.pointe = None;
            self.erreur_edition = None;
        }
    }

    /// Applique une décision à la sélection, ou au vêtement affiché, puis passe au suivant.
    fn decider(&mut self, d: Option<Decision>) {
        let groupe: Vec<usize> = match self.selection.len() {
            0 | 1 => self.courant().into_iter().collect(),
            _ => self.selection.iter().copied().collect(),
        };
        let seul = groupe.len() == 1;
        self.appliquer(groupe, d);
        self.selection.clear();
        if seul && d.is_some() && self.actif + 1 < self.liste.len() {
            self.aller(self.actif + 1);
        }
    }

    fn appliquer(&mut self, groupe: Vec<usize>, d: Option<Decision>) {
        let mut avant = Vec::new();
        for i in groupe {
            let cle = &self.catalogue.vetements[i].cle;
            let ancienne = self.choix.de(cle);
            if ancienne != d {
                avant.push((i, ancienne));
                self.choix.fixer(cle, d);
            }
        }
        if !avant.is_empty() {
            self.historique.push(Action::Decisions(avant));
            self.change();
        }
    }

    fn annuler(&mut self) {
        let avant = match self.historique.pop() {
            None => return,
            Some(Action::Decisions(a)) => a,
            Some(Action::Apparence(i, t)) => {
                self.retouches.write().unwrap().fixer(&self.catalogue.vetements[i].cle, t);
                if let Some(p) = self.liste.iter().position(|x| *x == i) {
                    let texture = self.texture;
                    self.aller(p);
                    self.texture = texture.min(self.entrees(i).len().saturating_sub(1));
                }
                self.change();
                return;
            }
        };
        for (i, d) in &avant {
            self.choix.fixer(&self.catalogue.vetements[*i].cle, *d);
        }
        self.change();
        if let Some(p) = avant.first().and_then(|(i, _)| self.liste.iter().position(|x| x == i)) {
            self.aller(p);
        }
    }

    fn change(&mut self) {
        self.a_enregistrer = Some(Instant::now() + Duration::from_millis(400));
        self.recompter();
    }

    fn changer_texture(&mut self, pas: isize) {
        if let Some(i) = self.courant() {
            let n = self.entrees(i).len() as isize;
            if n > 0 {
                self.texture = (self.texture as isize + pas).rem_euclid(n) as usize;
            }
        }
    }

    fn clavier(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx) {
            return;
        }
        let appui = |k: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::Z)) {
            self.annuler();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::A)) {
            self.selection = self.liste.iter().copied().collect();
        }
        if appui(Key::G) {
            self.decider(Some(Decision::Garder));
        }
        if appui(Key::R) {
            self.decider(Some(Decision::Retirer));
        }
        if appui(Key::Backspace) {
            self.decider(None);
        }
        if appui(Key::Delete) {
            self.basculer_variante();
        }
        if appui(Key::Escape) {
            self.selection.clear();
        }
        if appui(Key::PageDown) {
            self.changer_texture(1);
        }
        if appui(Key::PageUp) {
            self.changer_texture(-1);
        }
        // Un élément atteint avec Tab garde ses flèches ; la grille les prend sinon.
        if ctx.memory(|m| m.focused()).is_none() {
            for (k, pas) in [
                (Key::ArrowRight, 1),
                (Key::ArrowLeft, -1),
                (Key::ArrowDown, self.colonnes as isize),
                (Key::ArrowUp, -(self.colonnes as isize)),
            ] {
                if appui(k) {
                    let p = self.actif as isize + pas;
                    if (0..self.liste.len() as isize).contains(&p) {
                        self.selection.clear();
                        self.aller(p as usize);
                    }
                }
            }
        }
    }

    fn recevoir(&mut self, ctx: &egui::Context) {
        if let Ok(p) = self.pesee.try_recv() {
            self.poids = p;
            self.recompter();
            if self.filtre == Filtre::Lourds {
                self.filtrer();
            }
        }
        let mut arrivees = Vec::new();
        arrivees.extend(self.vignettes.recevoir());
        for (cle, fond, version, r) in arrivees {
            if fond != teinte().studio {
                continue;
            }
            let image_prete = match r {
                Ok(i) => Image::Prete(ctx.load_texture(format!("v{cle:?}"), i, Default::default())),
                Err(e) => Image::Erreur(e),
            };
            let voulue = self.version(cle);
            self.images.insert(cle, Vignette { image: image_prete, vue_le: self.image, version, voulue });
        }
        if self.images.len() > MAX_VIGNETTES {
            let mut ages: Vec<_> = self
                .images
                .iter()
                .filter(|(_, v)| matches!(v.image, Image::Prete(_)))
                .map(|(k, v)| (v.vue_le, *k))
                .collect();
            ages.sort_unstable();
            for (_, k) in ages.iter().take(MAX_VIGNETTES / 4) {
                self.images.remove(k);
            }
        }
        if let Some(a) = self.grande.recevoir() {
            if self.demande.is_some_and(|d| (d.cle, d.comparer) == (a.demande.cle, a.demande.comparer)) {
                self.infos = (a.triangles, a.texture);
                self.gains = a.gains;
                let pointee = a.demande.pointe.is_some() && a.demande.pointe == self.pointe;
                if pointee {
                    self.pointer(a.pointee);
                }
                match a.image {
                    Ok(i) => {
                        let t = ctx.load_texture("grande", i, Default::default());
                        self.apercu = Some((a.demande, t));
                        self.erreur_apercu = None;
                        // Un aperçu d'une autre taille aurait un autre cadrage.
                        if self.demande.is_some_and(|d| d.taille == a.demande.taille) {
                            self.vue.get_or_insert(a.vue);
                        }
                    }
                    Err(e) => {
                        self.apercu = None;
                        self.erreur_apercu = Some(e);
                    }
                }
            }
        }
    }

    fn vignette(&mut self, cle: Cle) -> &Image {
        let (image, voulue) = (self.image, self.version(cle));
        let v = self.images.entry(cle).or_insert(Vignette { image: Image::Attente, vue_le: image, version: voulue, voulue });
        v.vue_le = image;
        v.voulue = voulue;
        &v.image
    }

    /// Envoie aux fils de travail ce qui manque à l'écran.
    fn demander(&mut self) {
        let image = self.image;
        let mut manque: Vec<Cle> = self
            .images
            .iter()
            .filter(|(_, v)| v.vue_le == image && (v.version != v.voulue || matches!(v.image, Image::Attente)))
            .map(|(k, _)| *k)
            .collect();
        manque.sort_unstable();
        self.images.retain(|_, v| v.vue_le == image || !matches!(v.image, Image::Attente));
        self.vignettes.demander(manque, teinte().studio);
    }

    fn types(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("types").resizable(false).exact_size(236.0).show(ui, |ui| {
            let mut change = false;
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (s, nom) in [(Sexe::Homme, "Homme"), (Sexe::Femme, "Femme")] {
                    let b = bascule(nom, self.sexe == s);
                    if ui.add_sized([104.0, 30.0], b).clicked() && self.sexe != s {
                        self.sexe = s;
                        change = true;
                        if !self.comptes.contains_key(&(s, self.emplacement)) {
                            if let Some((_, e)) = self.comptes.keys().find(|(x, _)| *x == s) {
                                self.emplacement = *e;
                            }
                        }
                    }
                }
            });
            let nom_pack = self.pack.map_or("Tous les packs".into(), |p| self.catalogue.packs[p].nom.clone());
            let c = self.catalogue.clone();
            egui::ComboBox::from_id_salt("pack").width(212.0).selected_text(nom_pack).truncate().show_ui(ui, |ui| {
                change |= ui.selectable_value(&mut self.pack, None, "Tous les packs").changed();
                for (i, p) in c.packs.iter().enumerate() {
                    change |= ui.selectable_value(&mut self.pack, Some(i), &p.nom).changed();
                }
            }).response.main();
            if change {
                self.recompter();
            }
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let mut groupe = "";
                for e in tous_emplacements() {
                    let Some(&[total, reste, lourds]) = self.comptes.get(&(self.sexe, e)) else { continue };
                    let sien = match e {
                        Emplacement::Composant(_) => "Vêtements",
                        Emplacement::Accessoire(_) => "Accessoires",
                        Emplacement::Image(_) => "Tatouages et maquillages",
                    };
                    if std::mem::replace(&mut groupe, sien) != sien {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(9.0);
                            ui.label(petit(sien));
                        });
                        ui.add_space(3.0);
                    }
                    let compte = match (self.filtre, reste) {
                        (Filtre::Lourds, _) if lourds == 0 => String::new(),
                        (Filtre::Lourds, _) => pluriel(lourds, "lourd"),
                        (_, 0) => format!("{total} triés"),
                        _ if reste == total => total.to_string(),
                        _ => format!("{} sur {total}", total - reste),
                    };
                    if ligne_type(ui, e.nom(), total, reste, compte, self.emplacement == e).clicked() {
                        self.emplacement = e;
                        change = true;
                    }
                }
            });
            if change {
                self.filtrer();
            }
        });
    }

    fn grille(&mut self, ui: &mut egui::Ui) {
        let mut filtre = None;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading(self.emplacement.nom());
            if !self.emplacement.est_image() {
                ui.label(petit(self.emplacement.code())).on_hover_text("Nom de ce type dans les fichiers du jeu");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let n = self.liste.len();
                ui.add_enabled_ui(n > 0, |ui| {
                    ui.menu_button("Tout décider", |ui| {
                        for (verbe, d) in [("Garder", Decision::Garder), ("Retirer", Decision::Retirer)] {
                            if ui.button(format!("{verbe} tout ce qui est affiché ({n})")).clicked() {
                                self.appliquer(self.liste.clone(), Some(d));
                                ui.close();
                            }
                        }
                    });
                });
                if ui.add_enabled(!self.historique.is_empty(), egui::Button::new("Annuler")).on_hover_text("Ctrl+Z").clicked() {
                    self.annuler();
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if self.selection.len() > 1 {
                ui.label(format!("{} sélectionnés", self.selection.len()));
                if ui.add(plein("Garder la sélection", teinte().garder_plein)).clicked() {
                    self.decider(Some(Decision::Garder));
                }
                if ui.add(plein("Retirer la sélection", teinte().retirer_plein)).clicked() {
                    self.decider(Some(Decision::Retirer));
                }
                if ui.button("Désélectionner").clicked() {
                    self.selection.clear();
                }
                return;
            }
            ui.spacing_mut().item_spacing.x = 2.0;
            for (f, nom) in [
                (Filtre::Tous, "Tous"),
                (Filtre::ADecider, "À décider"),
                (Filtre::Gardes, "Gardés"),
                (Filtre::Retires, "Retirés"),
                (Filtre::Modifies, "Modifiés"),
                (Filtre::Lourds, "Lourds"),
                (Filtre::Problemes, "Problèmes"),
            ] {
                let n = self.du_type().filter(|i| self.passe(*i, f)).count();
                // Ces trois-là ne se montrent que s'il y a quelque chose à voir.
                let rare = matches!(f, Filtre::Modifies | Filtre::Lourds | Filtre::Problemes);
                if (!rare || n > 0 || self.filtre == f) && ui.add(bascule(&format!("{nom} {n}"), self.filtre == f)).clicked() {
                    filtre = Some(f);
                }
            }
        });
        if let Some(f) = filtre {
            self.filtre = f;
            self.filtrer();
        }
        ui.add_space(2.0);
        if self.liste.is_empty() {
            ui.add_space(60.0);
            ui.vertical_centered(|ui| {
                ui.label(match self.filtre {
                    Filtre::ADecider => "Tout est décidé pour ce type. Passez au suivant dans la liste de gauche.",
                    Filtre::Gardes => "Rien de gardé ici pour l'instant.",
                    Filtre::Retires => "Rien de retiré ici pour l'instant.",
                    Filtre::Modifies if !self.edition => "Rien de modifié ici. Une variante retirée compte comme une modification.",
                    Filtre::Modifies => "Rien de modifié ici. Les onglets « Couleurs » et « Image », à droite, changent un vêtement.",
                    Filtre::Lourds if self.poids.is_empty() => "Pesée des fichiers en cours.",
                    Filtre::Lourds => "Rien ne dépasse 16 Mo ici. La liste de gauche compte les fichiers lourds de chaque type.",
                    Filtre::Problemes => "Aucun problème relevé sur ce type.",
                    Filtre::Tous => "Rien de ce type dans ce pack.",
                });
            });
            return;
        }

        const ECART: f32 = 8.0;
        let largeur = ui.available_width() - 14.0;
        self.colonnes = ((largeur + ECART) / (168.0 + ECART)).floor().max(1.0) as usize;
        let cote = ((largeur + ECART) / self.colonnes as f32 - ECART).min(COTE_VIGNETTE as f32);
        let (pas_x, pas_y) = (cote + ECART, cote + 24.0 + ECART);
        let lignes = self.liste.len().div_ceil(self.colonnes);
        egui::ScrollArea::vertical().auto_shrink(false).show_viewport(ui, |ui, visible| {
            ui.set_height(lignes as f32 * pas_y);
            let origine = ui.min_rect().min;
            if std::mem::take(&mut self.defiler) {
                let y = origine.y + (self.actif / self.colonnes) as f32 * pas_y;
                ui.scroll_to_rect(Rect::from_min_size(pos2(origine.x, y), vec2(cote, pas_y)), None);
            }
            let debut = (visible.min.y / pas_y).floor().max(0.0) as usize;
            let fin = ((visible.max.y / pas_y).ceil() as usize).min(lignes);
            for k in debut * self.colonnes..(fin * self.colonnes).min(self.liste.len()) {
                let coin = origine + vec2((k % self.colonnes) as f32 * pas_x, (k / self.colonnes) as f32 * pas_y);
                self.case(ui, k, Rect::from_min_size(coin, vec2(cote, cote + 24.0)));
            }
        });
    }

    fn case(&mut self, ui: &mut egui::Ui, k: usize, rect: Rect) {
        let i = self.liste[k];
        let c = self.catalogue.clone();
        let v = &c.vetements[i];
        let decision = self.choix.de(&v.cle);
        let r = ui.interact(rect, ui.scope_id().with(("case", i)), Sense::click()).main();
        let etat = match decision {
            Some(Decision::Garder) => "gardé",
            Some(Decision::Retirer) => "retiré",
            None => "à décider",
        };
        r.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                k == self.actif,
                match v.est_image() {
                    true => format!("{}, {etat}", v.titre()),
                    false => format!("{} {} de {}, {etat}", v.emplacement.nom(), v.numero, c.packs[v.pack].nom),
                },
            )
        });
        if r.clicked() {
            let m = ui.input(|i| i.modifiers);
            if m.shift {
                let (a, b) = (self.actif.min(k), self.actif.max(k));
                self.selection.extend(&self.liste[a..=b]);
            } else if m.command {
                if self.selection.is_empty() {
                    self.selection.extend(self.courant());
                }
                if !self.selection.remove(&i) {
                    self.selection.insert(i);
                }
            } else {
                self.selection.clear();
            }
            self.aller(k);
            self.defiler = false;
        }

        let p = ui.painter().clone();
        let studio = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width()));
        p.rect_filled(rect, 2, teinte().papier_clair);
        p.rect_filled(studio, 2, fond_studio());
        let retire = decision == Some(Decision::Retirer);
        match self.vignette((i, self.premiere(i))) {
            Image::Prete(t) => {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                p.image(t.id(), studio, uv, Color32::WHITE);
            }
            Image::Attente => {
                p.text(studio.center(), Align2::CENTER_CENTER, "lecture", FontId::proportional(12.5), teinte().encre);
            }
            Image::Erreur(e) => {
                let g = p.layout(format!("Illisible : {e}"), FontId::proportional(12.5), teinte().encre, studio.width() - 16.0);
                p.galley(studio.center() - g.size() / 2.0, g, teinte().encre);
            }
        }
        if retire {
            // Pièce barrée, comme une étiquette démarquée.
            p.rect_filled(studio, 2, teinte().papier.gamma_multiply(0.67));
            p.line_segment([studio.left_bottom(), studio.right_top()], Stroke::new(2.5, teinte().retirer));
        }
        if let Some(d) = decision {
            etiquette(&p, studio.left_top() + vec2(6.0, 6.0), d);
        }
        let bas = pos2(rect.left() + 7.0, rect.bottom() - 12.0);
        let droite = match if self.est_modifie(i) { self.entrees(i).iter().filter(|e| !e.retiree).count() } else { v.textures.len() } {
            0 | 1 => String::new(),
            n => format!("{n} variantes"),
        };
        let (texte, couleur) = match (v.problemes.is_empty(), self.lourd(i)) {
            (false, _) => ("problème".into(), teinte().retirer),
            (_, true) => (format!("lourd, {} Mo", mo(self.poids[i].textures.max(self.poids[i].modele))), teinte().retirer),
            _ if self.est_modifie(i) => ("modifié".into(), teinte().garder),
            _ => (droite, teinte().encre_douce),
        };
        let pris = p.text(pos2(rect.right() - 7.0, bas.y), Align2::RIGHT_CENTER, texte, FontId::proportional(12.5), couleur);
        if v.est_image() {
            // C'est la fin du nom qui distingue deux fichiers : on coupe donc le début.
            let titre = v.titre();
            let place = pris.left() - bas.x - 6.0;
            let nom = (0..titre.len()).filter(|k| titre.is_char_boundary(*k)).find_map(|k| {
                let t = if k == 0 { titre.clone() } else { format!("…{}", &titre[k..]) };
                let g = p.layout_no_wrap(t, FontId::proportional(12.5), teinte().encre);
                (g.size().x <= place).then_some(g)
            });
            if let Some(g) = nom {
                p.galley(pos2(bas.x, bas.y - g.size().y / 2.0), g, teinte().encre);
            }
        } else {
            p.text(bas, Align2::LEFT_CENTER, format!("{:03}", v.numero), FontId::proportional(14.0), teinte().encre);
        }
        let choisi = self.selection.contains(&i);
        let (epaisseur, couleur) = match (k == self.actif || choisi, r.has_focus() || r.hovered()) {
            (true, _) => (3.0, teinte().encre),
            (_, true) => (2.0, teinte().encre_douce),
            _ => (1.0, teinte().filet),
        };
        p.rect_stroke(rect, 2, Stroke::new(epaisseur, couleur), StrokeKind::Inside);
        let aide = match v.est_image() {
            true => format!("{}\n{}", v.titre(), c.origine(v)),
            false => format!("{}\n{}", c.packs[v.pack].nom, c.collection(v).complet()),
        };
        r.on_hover_text(aide);
    }

}

/// Cadre bleu autour de l'élément atteint avec Tab, le même partout, boutons pleins compris.
fn montrer_focus(ctx: &egui::Context) {
    let Some(r) = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)) else { return };
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("focus")));
    p.rect_stroke(r.interact_rect.expand(1.0), 3, Stroke::new(4.0, teinte().papier_clair), StrokeKind::Outside);
    p.rect_stroke(r.interact_rect.expand(2.0), 3, Stroke::new(2.0, teinte().garder), StrokeKind::Outside);
}

/// Mégaoctets, avec une décimale sous 10.
fn mo(octets: usize) -> String {
    let n = octets as f64 / (1 << 20) as f64;
    if n >= 10.0 || n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.1}").replace('.', ",") }
}

fn pluriel(n: usize, mot: &str) -> String {
    format!("{n} {mot}{}", if n > 1 { "s" } else { "" })
}

/// Étiquette de vêtement : coin coupé, trou de ficelle, décision en toutes lettres.
fn etiquette(p: &egui::Painter, coin: egui::Pos2, d: Decision) {
    let (texte, couleur) = match d {
        Decision::Garder => ("GARDER", teinte().garder_plein),
        Decision::Retirer => ("RETIRER", teinte().retirer_plein),
    };
    let g = p.layout_no_wrap(texte.into(), FontId::proportional(12.0), Color32::WHITE);
    let (l, h) = (g.size().x + 25.0, 20.0);
    let points = [(6.0, 0.0), (l, 0.0), (l, h), (6.0, h), (0.0, h - 6.0), (0.0, 6.0)];
    let points = points.iter().map(|(x, y)| coin + vec2(*x, *y)).collect();
    p.add(egui::Shape::convex_polygon(points, couleur, Stroke::NONE));
    p.circle_filled(coin + vec2(9.0, h / 2.0), 2.5, fond_studio());
    p.galley(coin + vec2(17.0, (h - g.size().y) / 2.0), g, Color32::WHITE);
}

/// Ligne d'un type de vêtement : nom, reste à décider, et part déjà triée.
fn ligne_type(ui: &mut egui::Ui, nom: &str, total: usize, reste: usize, compte: String, actif: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let r = r.main();
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, actif, format!("{nom}, {reste} à décider sur {total}"))
    });
    let p = ui.painter();
    let (fond, encre, douce) = match (actif, r.hovered()) {
        (true, _) => (teinte().encre, teinte().papier_clair, teinte().doux_sur_encre),
        (_, true) => (teinte().survol, teinte().encre, teinte().encre_douce),
        _ => (Color32::TRANSPARENT, teinte().encre, teinte().encre_douce),
    };
    p.rect_filled(rect, 2, fond);
    p.text(rect.left_center() + vec2(9.0, -2.0), Align2::LEFT_CENTER, nom, FontId::proportional(14.5), encre);
    p.text(rect.right_center() + vec2(-9.0, -2.0), Align2::RIGHT_CENTER, compte, FontId::proportional(12.5), douce);
    if reste < total {
        let base = pos2(rect.left() + 9.0, rect.bottom() - 4.0);
        let l = (rect.width() - 18.0) * (total - reste) as f32 / total as f32;
        p.line_segment([base, base + vec2(l, 0.0)], Stroke::new(2.0, douce));
    }
    r
}

#[cfg(test)]
mod tests;
