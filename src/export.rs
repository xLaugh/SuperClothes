//! Export d'un pack trié dans un nouveau dossier. Les packs d'origine ne sont que lus.

use crate::allegement::{alleger, peser, Niveau, Perte};
use crate::catalogue::{nom_complet, Catalogue, Emplacement, Sexe, Vetement, MARQUE_EXPORT};
use crate::choix::{Choix, Decision};
use crate::metas::{self, Alternatives, Articles, Reference};
use crate::modele::rendre_invisible;
use crate::retouche::{exportees, Retouche, Retouches, MAX_TEXTURES};
use crate::rbf::{self, Noeud};
use crate::rsc7::{joaat, lire_fichier};
use crate::ymt::{accessoire_defaut, dessin_defaut, texture_accessoire, Variations};
use anyhow::{anyhow, bail, ensure, Context, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// Nombre de vêtements d'un même type dans un `.ymt`, au-delà duquel on en ouvre un autre.
pub const MAX_PAR_COLLECTION: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Tout dans une seule ressource, renumérotée.
    Fusion,
    /// Une ressource par pack d'origine, renumérotée sans trous.
    ParPack,
    /// Une ressource par pack d'origine ; les places retirées restent occupées par un modèle invisible.
    ParPackNumerosGardes,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub nom: String,
    pub parent: PathBuf,
    pub mode: Mode,
    pub inclure_indecis: bool,
    /// Tatouages et maquillages sans décision, et fichiers de stream non reconnus.
    pub autres_fichiers: bool,
    pub allegement: Niveau,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Vetement(usize),
    Vide,
}

pub struct CollectionSortie {
    pub ped: String,
    pub sexe: Sexe,
    pub dlc: String,
    pub places: BTreeMap<Emplacement, Vec<Place>>,
    /// Remplacements du jeu de base : fichiers et `.ymt` copiés avec leurs noms d'origine.
    pub remplacement: Option<(Option<PathBuf>, Vec<usize>)>,
}

pub struct RessourceSortie {
    /// Vide en mode fusion : la ressource est alors le dossier exporté lui-même.
    pub dossier: String,
    pub packs: Vec<usize>,
    pub collections: Vec<CollectionSortie>,
    /// Tatouages et maquillages, copiés sous leur nom.
    pub images: Vec<usize>,
    pub autres: Vec<PathBuf>,
}

pub struct Plan {
    pub ressources: Vec<RessourceSortie>,
    pub gardes: usize,
    pub images: usize,
    /// Rang des éléments exportés, et de ceux à ne pas alléger.
    pub exportes: Vec<usize>,
    pub intacts: HashSet<usize>,
    pub retouches: Retouches,
    /// Éléments exportés dont l'apparence a été modifiée.
    pub modifies: usize,
    pub vides: usize,
    pub deplaces: usize,
    pub octets: u64,
    pub avertissements: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Correspondance {
    pub pack: String,
    pub ancienne_collection: String,
    pub emplacement: String,
    pub ancien_numero: u16,
    pub ressource: String,
    pub nouvelle_collection: String,
    pub nouveau_numero: u16,
    pub textures: usize,
}

#[derive(Serialize, Deserialize)]
pub struct Marque {
    pub version: u32,
    pub mode: Mode,
    pub correspondances: Vec<Correspondance>,
    /// (collection, emplacement, numéro) des places remplies par un modèle invisible.
    pub places_vides: Vec<(String, String, u16)>,
    /// Noms de fichier des tatouages et maquillages.
    #[serde(default)]
    pub images: Vec<String>,
}

/// Avancement partagé avec l'interface.
#[derive(Default)]
pub struct Avancement {
    pub fait: AtomicUsize,
    pub total: AtomicUsize,
    pub annule: AtomicBool,
    pub allegement: Mutex<Bilan>,
}

/// Résultat de l'allègement, en octets de mémoire graphique.
#[derive(Default, Clone, Debug)]
pub struct Bilan {
    pub avant: usize,
    pub apres: usize,
    pub sans_perte: usize,
    pub compresses: usize,
    pub reduits: usize,
    /// Fichiers à la structure inhabituelle, copiés tels quels.
    pub refuses: usize,
    lignes: Vec<String>,
}

impl Avancement {
    pub fn un_de_plus(&self) -> Result<()> {
        self.fait.fetch_add(1, Ordering::Relaxed);
        ensure!(!self.annule.load(Ordering::Relaxed), "export annulé");
        Ok(())
    }
}

/// Nom de ressource accepté par FiveM et par les fichiers du jeu.
pub fn nettoyer_nom(nom: &str) -> String {
    let n: String = nom
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' => c,
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            _ => '_',
        })
        .collect();
    n.split('_').filter(|m| !m.is_empty()).collect::<Vec<_>>().join("_")
}

/// Nombre de textures annoncé par le `.ymt` du pack, s'il décrit ce vêtement.
pub fn textures_annoncees(c: &Catalogue, v: &Vetement) -> Option<usize> {
    c.collection(v).variations.as_ref().and_then(|f| match v.emplacement {
        Emplacement::Image(_) => None,
        Emplacement::Composant(s) => {
            f.composants[s as usize].as_ref()?.get(v.numero as usize).map(|d| d.textures.len())
        }
        Emplacement::Accessoire(a) => {
            f.accessoires.iter().find(|x| x.0 == a)?.1.get(v.numero as usize).map(|d| d.textures.len())
        }
    })
}

/// Une variante retirée laisse-t-elle sa lettre en place, occupée par une autre ?
fn combler(c: &Catalogue, retouches: &Retouches, v: &Vetement, mode: Mode) -> bool {
    match mode {
        Mode::Fusion => false,
        Mode::ParPackNumerosGardes => true,
        // Un remplacement ne se resserre que si le pack fournit tout ce que sa fiche annonce :
        // sinon les textures du jeu se retrouveraient sur son modèle.
        Mode::ParPack => {
            v.remplace
                && (textures_annoncees(c, v) != Some(v.textures.len())
                    || retouches.liste(v).iter().enumerate().any(|(k, e)| e.index as usize != k))
        }
    }
}

/// Textures réellement utilisables : présentes en fichiers et annoncées par le `.ymt`.
fn textures_utiles(c: &Catalogue, v: &Vetement) -> Vec<usize> {
    let annonces = textures_annoncees(c, v);
    (0..v.textures.len()).filter(|&i| annonces.is_none_or(|n| (v.textures[i].index as usize) < n)).collect()
}

pub fn preparer(c: &Catalogue, choix: &Choix, retouches: &Retouches, o: &Options) -> Result<Plan> {
    let nom = nettoyer_nom(&o.nom);
    ensure!(!nom.is_empty(), "donnez un nom au pack (lettres, chiffres, tirets bas)");
    ensure!(nom.len() <= 40, "nom de pack trop long (40 caractères au plus)");
    let mut plan = Plan {
        ressources: Vec::new(),
        gardes: 0,
        images: 0,
        exportes: Vec::new(),
        intacts: HashSet::new(),
        retouches: retouches.clone(),
        modifies: 0,
        vides: 0,
        deplaces: 0,
        octets: 0,
        avertissements: Vec::new(),
    };
    let mut garde = vec![false; c.vetements.len()];
    for (i, v) in c.vetements.iter().enumerate().filter(|(_, v)| !v.est_image()) {
        let voulu = match choix.de(&v.cle) {
            Some(Decision::Garder) => true,
            Some(Decision::Retirer) => false,
            None => o.inclure_indecis,
        };
        if !voulu {
            continue;
        }
        if v.modeles.is_empty() || textures_utiles(c, v).is_empty() {
            plan.avertissements.push(format!("{} : fichiers manquants, non exporté", v.cle.replace('|', " ")));
            continue;
        }
        let entrees = retouches.liste(v);
        let utiles = textures_utiles(c, v);
        if entrees.iter().all(|e| e.retiree || !utiles.contains(&e.base)) {
            plan.avertissements.push(format!("{} : aucune variante gardée n'est utilisable par le jeu, non exporté", v.cle.replace('|', " ")));
            continue;
        }
        garde[i] = true;
        plan.gardes += 1;
        plan.exportes.push(i);
        if choix.intacts.contains(&v.cle) {
            plan.intacts.insert(i);
        }
        for p in v.modeles.iter().chain(&v.tissus).map(|x| &x.1).chain(entrees.iter().filter(|e| !e.retiree).map(|e| &v.textures[e.base].chemin)) {
            plan.octets += std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        }
    }

    let images = choisir_images(c, choix, o, &mut plan);

    if o.mode == Mode::Fusion {
        let mut collections = Vec::new();
        for sexe in [Sexe::Homme, Sexe::Femme] {
            let mut par_type: BTreeMap<Emplacement, Vec<usize>> = BTreeMap::new();
            for (i, v) in c.vetements.iter().enumerate().filter(|(i, v)| garde[*i] && v.sexe == sexe) {
                par_type.entry(v.emplacement).or_default().push(i);
            }
            let nb = par_type.values().map(|l| l.len().div_ceil(MAX_PAR_COLLECTION)).max().unwrap_or(0);
            for k in 0..nb {
                let suffixe = if nb > 1 { format!("_{}", k + 1) } else { String::new() };
                collections.push(CollectionSortie {
                    ped: format!("mp_{}_freemode_01", sexe.lettre()),
                    sexe,
                    dlc: format!("mp_{}_{nom}{suffixe}", sexe.lettre()),
                    places: par_type
                        .iter()
                        .filter_map(|(e, l)| {
                            let part = l.chunks(MAX_PAR_COLLECTION).nth(k)?;
                            Some((*e, part.iter().map(|&i| Place::Vetement(i)).collect()))
                        })
                        .collect(),
                    remplacement: None,
                });
            }
        }
        if c.vetements.iter().enumerate().any(|(i, v)| garde[i] && v.remplace) {
            plan.avertissements.push(
                "Les vêtements qui remplaçaient ceux du jeu deviennent des vêtements ajoutés : \
                 les originaux de GTA réapparaissent à leur ancien numéro."
                    .into(),
            );
        }
        let packs: Vec<usize> = (0..c.packs.len())
            .filter(|p| c.vetements.iter().enumerate().any(|(i, v)| garde[i] && v.pack == *p))
            .collect();
        let autres = if o.autres_fichiers { autres_sans_doublon(c, &packs, &mut plan) } else { Vec::new() };
        plan.ressources.push(RessourceSortie { dossier: String::new(), packs, collections, images, autres });
    } else {
        let mut noms = HashSet::new();
        // Une image commune à plusieurs packs va une seule fois, dans un pack exporté de toute façon.
        let porteurs: HashSet<usize> = (0..garde.len()).filter(|i| garde[*i]).map(|i| c.vetements[i].pack).collect();
        let pack_de = |i: usize| {
            let v = &c.vetements[i];
            std::iter::once(&v.pack).chain(&v.autres_packs).copied().find(|p| porteurs.contains(p)).unwrap_or(v.pack)
        };
        for (p, pack) in c.packs.iter().enumerate() {
            let images: Vec<usize> = images.iter().copied().filter(|&i| pack_de(i) == p).collect();
            let mut collections = Vec::new();
            for (k, col) in pack.collections.iter().enumerate() {
                let du_lot = |i: &usize| c.vetements[*i].pack == p && c.vetements[*i].collection == k;
                let gardes: Vec<usize> = (0..c.vetements.len()).filter(|i| garde[*i]).filter(du_lot).collect();
                if gardes.is_empty() {
                    continue;
                }
                let mut sortie = CollectionSortie {
                    ped: col.ped.clone(),
                    sexe: col.sexe,
                    dlc: col.dlc.clone(),
                    places: BTreeMap::new(),
                    remplacement: None,
                };
                if col.dlc.is_empty() {
                    let total = (0..c.vetements.len()).filter(du_lot).count();
                    if gardes.len() < total {
                        plan.avertissements.push(format!(
                            "{} : {} remplacement(s) retiré(s) sur {}. Le vêtement d'origine de GTA revient à ces numéros, \
                             mais le .ymt du pack reste en place : le nombre de textures peut différer.",
                            pack.nom,
                            total - gardes.len(),
                            col.ped
                        ));
                    }
                    sortie.remplacement = Some((col.chemin_ymt.clone(), gardes));
                    collections.push(sortie);
                    continue;
                }
                for &i in &gardes {
                    let places = sortie.places.entry(c.vetements[i].emplacement).or_default();
                    if o.mode == Mode::ParPackNumerosGardes {
                        places.resize(c.vetements[i].numero as usize, Place::Vide);
                    }
                    places.push(Place::Vetement(i));
                }
                if o.mode == Mode::ParPackNumerosGardes {
                    // Les fins de liste aussi : d'autres packs sont numérotés à la suite.
                    for v in (0..c.vetements.len()).filter(du_lot).map(|i| &c.vetements[i]) {
                        let places = sortie.places.entry(v.emplacement).or_default();
                        if places.len() <= v.numero as usize {
                            places.resize(v.numero as usize + 1, Place::Vide);
                        }
                    }
                }
                if let Some((e, l)) = sortie.places.iter().find(|(_, l)| l.len() > 255) {
                    bail!("{} : {} vêtements de type {} dans une seule collection (255 au plus)", pack.nom, l.len(), e.code());
                }
                collections.push(sortie);
            }
            if collections.is_empty() && images.is_empty() {
                continue;
            }
            let dossier = nettoyer_nom(&pack.nom);
            ensure!(noms.insert(dossier.clone()), "deux packs donneraient le même dossier « {dossier} »");
            let autres = if o.autres_fichiers { autres_sans_doublon(c, &[p], &mut plan) } else { Vec::new() };
            plan.ressources.push(RessourceSortie { dossier, packs: vec![p], collections, images, autres });
        }
    }
    plan.modifies = plan.exportes.iter().filter(|i| retouches.est_modifie(&c.vetements[**i].cle)).count();
    let modifies = c.vetements.iter().filter(|v| retouches.est_modifie(&v.cle)).count();
    if modifies > plan.modifies {
        plan.avertissements.push(format!("{} élément(s) modifié(s) ne sont pas gardés, donc pas exportés", modifies - plan.modifies));
    }
    if o.mode != Mode::Fusion {
        let perdues = plan.exportes.iter().map(|i| &c.vetements[*i]).filter(|v| {
            v.remplace && retouches.a_variantes(v) && textures_annoncees(c, v).is_none()
        });
        let perdues = perdues.count();
        if perdues > 0 {
            plan.avertissements.push(format!(
                "{perdues} vêtement(s) remplacent ceux du jeu sans fiche .ymt dans leur pack : leurs variantes ajoutées \
                 ne peuvent pas suivre. Choisissez « Un seul pack » pour les garder."
            ));
        }
    }
    let (comblees, decalees): (Vec<_>, Vec<_>) =
        plan.exportes.iter().map(|i| &c.vetements[*i]).filter(|v| retouches.a_retirees(v)).partition(|v| combler(c, retouches, v, o.mode));
    if !comblees.is_empty() {
        plan.avertissements.push(format!(
            "{} vêtement(s) ont des variantes retirées dont la lettre doit rester : elles montrent la première variante gardée.",
            comblees.len()
        ));
    }
    if !decalees.is_empty() {
        plan.avertissements.push(format!(
            "{} vêtement(s) ont des variantes retirées : les lettres suivantes descendent, les tenues enregistrées qui s'en servent changent.",
            decalees.len()
        ));
    }
    for (_, _, _, places) in toutes_places(&plan.ressources) {
        for (n, place) in places.iter().enumerate() {
            match place {
                Place::Vide => plan.vides += 1,
                Place::Vetement(i) if c.vetements[*i].numero as usize != n => plan.deplaces += 1,
                _ => {}
            }
        }
    }
    Ok(plan)
}

type PlacesDe<'a> = (&'a RessourceSortie, &'a CollectionSortie, Emplacement, &'a Vec<Place>);

fn toutes_places(r: &[RessourceSortie]) -> impl Iterator<Item = PlacesDe<'_>> {
    r.iter().flat_map(|r| {
        r.collections.iter().flat_map(move |c| c.places.iter().map(move |(e, p)| (r, c, *e, p)))
    })
}

/// Tatouages et maquillages à exporter. Le jeu les cherche par nom : un seul fichier par nom.
fn choisir_images(c: &Catalogue, choix: &Choix, o: &Options, plan: &mut Plan) -> Vec<usize> {
    let (mut noms, mut images) = (HashSet::new(), Vec::new());
    for (i, v) in c.vetements.iter().enumerate().filter(|(_, v)| v.est_image()) {
        let voulu = match choix.de(&v.cle) {
            Some(d) => d == Decision::Garder,
            None => o.autres_fichiers,
        };
        if !voulu {
            continue;
        }
        if !noms.insert(v.titre()) {
            plan.avertissements.push(format!(
                "{} existe en plusieurs versions gardées : seule la première est exportée. Retirez celles dont vous ne voulez pas.",
                v.titre()
            ));
            continue;
        }
        plan.octets += std::fs::metadata(&v.textures[0].chemin).map(|m| m.len()).unwrap_or(0);
        plan.exportes.push(i);
        if choix.intacts.contains(&v.cle) {
            plan.intacts.insert(i);
        }
        images.push(i);
    }
    plan.images = images.len();
    images
}

fn autres_sans_doublon(c: &Catalogue, packs: &[usize], plan: &mut Plan) -> Vec<PathBuf> {
    let mut noms = HashSet::new();
    let (mut liste, mut doublons) = (Vec::new(), 0);
    for f in packs.iter().flat_map(|p| &c.packs[*p].autres) {
        let nom = f.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        if noms.insert(nom) {
            plan.octets += std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
            liste.push(f.clone());
        } else {
            doublons += 1;
        }
    }
    if doublons > 0 {
        plan.avertissements
            .push(format!("{doublons} fichier(s) hors vêtements fournis par plusieurs packs : le premier est gardé."));
    }
    liste
}

enum Contenu {
    Copie(PathBuf),
    /// Copie allégée si possible, à l'identique sinon.
    Allege(PathBuf),
    /// Texture retouchée, puis allégée si c'est demandé.
    Retouche { de: PathBuf, retouche: Retouche, allege: bool },
    Octets(Vec<u8>),
}

/// Écrit l'export et renvoie son dossier. Rien n'est écrasé.
pub fn executer(c: &Catalogue, plan: &Plan, o: &Options, a: &Avancement) -> Result<PathBuf> {
    ensure!(plan.gardes + plan.images > 0, "rien à exporter");
    let finale = o.parent.join(nettoyer_nom(&o.nom));
    ensure!(!finale.exists(), "le dossier {} existe déjà : choisissez un autre nom", finale.display());
    for p in &c.packs {
        ensure!(!finale.starts_with(&p.chemin), "l'export ne peut pas aller dans le pack d'origine {}", p.nom);
    }
    std::fs::create_dir_all(&o.parent)?;
    let libre = fs4::available_space(&o.parent).unwrap_or(u64::MAX);
    ensure!(
        libre > plan.octets + (200 << 20),
        "place insuffisante : {} Mo nécessaires, {} Mo libres",
        plan.octets >> 20,
        libre >> 20
    );
    let travail = finale.with_extension("en-cours");
    ensure!(!travail.exists(), "un export interrompu occupe {} : supprimez-le d'abord", travail.display());
    std::fs::create_dir(&travail)?;
    let resultat = ecrire_tout(c, plan, o, a, &travail);
    if let Err(e) = resultat {
        // Ce dossier vient d'être créé ici et ne contient que nos copies.
        let _ = std::fs::remove_dir_all(&travail);
        return Err(e);
    }
    // L'antivirus tient parfois un fichier ouvert juste après l'écriture.
    for essai in 0.. {
        match std::fs::rename(&travail, &finale) {
            Ok(()) => break,
            Err(_) if essai < 20 => std::thread::sleep(std::time::Duration::from_millis(250)),
            Err(e) => return Err(e).context(format!("export écrit dans {}, mais pas renommé", travail.display())),
        }
    }
    Ok(finale)
}

fn ecrire_tout(c: &Catalogue, plan: &Plan, o: &Options, a: &Avancement, racine: &Path) -> Result<()> {
    let mut fichiers: Vec<(PathBuf, Contenu)> = Vec::new();
    let mut marque =
        Marque { version: 1, mode: o.mode, correspondances: Vec::new(), places_vides: Vec::new(), images: Vec::new() };
    for r in &plan.ressources {
        preparer_ressource(c, plan, r, o, &racine.join(&r.dossier), &mut fichiers, &mut marque)
            .with_context(|| format!("ressource « {} »", if r.dossier.is_empty() { &o.nom } else { &r.dossier }))?;
    }
    let mut csv = String::from(
        "\u{feff}pack;ancienne collection;type;ancien numero;ressource;nouvelle collection;nouveau numero;textures\r\n",
    );
    for x in &marque.correspondances {
        csv += &format!(
            "{};{};{};{};{};{};{};{}\r\n",
            x.pack,
            x.ancienne_collection,
            x.emplacement,
            x.ancien_numero,
            x.ressource,
            x.nouvelle_collection,
            x.nouveau_numero,
            x.textures
        );
    }
    fichiers.push((racine.join("correspondance.csv"), Contenu::Octets(csv.into_bytes())));
    fichiers.push((racine.join(MARQUE_EXPORT), Contenu::Octets(serde_json::to_vec_pretty(&marque)?)));

    let mut vus = HashSet::new();
    for (p, _) in &fichiers {
        ensure!(vus.insert(p.to_string_lossy().to_ascii_lowercase()), "deux fichiers iraient au même endroit : {}", p.display());
    }
    let dossiers: HashSet<_> = fichiers.iter().filter_map(|(p, _)| p.parent()).collect();
    for d in dossiers {
        std::fs::create_dir_all(d)?;
    }
    a.total.store(fichiers.len(), Ordering::Relaxed);
    let ecrire = || fichiers.par_iter().try_for_each(|(vers, contenu)| {
        ensure!(!a.annule.load(Ordering::Relaxed), "export annulé");
        match contenu {
            Contenu::Allege(de) => {
                let octets = lire_fichier(de).with_context(|| de.display().to_string())?;
                ecrire_allege(&octets, vers, o.allegement, a)?
            }
            Contenu::Retouche { de, retouche, allege } => {
                let octets = lire_fichier(de).with_context(|| de.display().to_string())?;
                let neuf = retouche
                    .appliquer(&plan.retouches.dossier, &octets)
                    .with_context(|| format!("retouche impossible sur {}", de.file_name().unwrap().to_string_lossy()))?;
                if *allege {
                    ecrire_allege(&neuf, vers, o.allegement, a)?
                } else {
                    std::fs::write(vers, neuf).with_context(|| vers.display().to_string())?
                }
            }
            Contenu::Octets(o) => std::fs::write(vers, o).with_context(|| vers.display().to_string())?,
            Contenu::Copie(de) => {
                let attendu = std::fs::metadata(de)?.len();
                let copie = std::fs::copy(de, vers).with_context(|| de.display().to_string())?;
                ensure!(attendu == copie, "copie incomplète de {}", de.display());
            }
        }
        a.un_de_plus()
    });
    if o.allegement == Niveau::Aucun {
        return ecrire();
    }
    // Compresser occupe le processeur : on en laisse la moitié au reste de la machine.
    let fils = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 16);
    rayon::ThreadPoolBuilder::new().num_threads(fils).build()?.install(ecrire)?;
    let mut lignes = std::mem::take(&mut a.allegement.lock().unwrap().lignes);
    lignes.sort_unstable();
    let csv = format!("\u{feff}fichier;Mo avant;Mo apres;changement\r\n{}", lignes.concat());
    std::fs::write(racine.join("allegement.csv"), csv)?;
    Ok(())
}

fn ecrire_allege(octets: &[u8], vers: &Path, niveau: Niveau, a: &Avancement) -> Result<()> {
    // Un fichier piégé ne doit pas arrêter l'export : au moindre doute, on garde l'original.
    let essai = std::panic::catch_unwind(|| alleger(octets, niveau)).unwrap_or_else(|_| Err(anyhow!("fichier abîmé")));
    let sortie = match &essai {
        Ok(Some(x)) => &x.octets,
        _ => octets,
    };
    std::fs::write(vers, sortie).with_context(|| vers.display().to_string())?;
    let mut b = a.allegement.lock().unwrap();
    let (avant, apres, texte) = match &essai {
        Ok(Some(x)) => {
            let (compte, texte) = match x.perte {
                Perte::Aucune => (&mut b.sans_perte, "sans perte"),
                Perte::Compression => (&mut b.compresses, "compresse"),
                Perte::Reduction => (&mut b.reduits, "image reduite"),
            };
            *compte += 1;
            (x.avant, x.apres, texte.to_string())
        }
        reste => {
            let n = peser(vers).map_or(0, |p| p.textures);
            let Err(e) = reste else {
                b.avant += n;
                b.apres += n;
                return Ok(());
            };
            b.refuses += 1;
            (n, n, format!("garde tel quel : {e:#}"))
        }
    };
    b.avant += avant;
    b.apres += apres;
    let mo = |n: usize| format!("{:.1}", n as f64 / (1 << 20) as f64).replace('.', ",");
    b.lignes.push(format!("{};{};{};{texte}\r\n", vers.file_name().unwrap().to_string_lossy(), mo(avant), mo(apres)));
    Ok(())
}

/// `mp_f_freemode_01^berd_diff_048_a_uni.ytd` devient `…_048_d_uni.ytd`.
fn nom_de_variante(nom: &str, v: &Vetement, lettre: char) -> Result<String> {
    let debut = format!("_diff_{:03}_", v.numero);
    let p = nom.to_ascii_lowercase().find(&debut).ok_or_else(|| anyhow!("nom de texture inattendu : {nom}"))? + debut.len();
    ensure!(nom.is_char_boundary(p + 1) && nom.len() > p + 1, "nom de texture inattendu : {nom}");
    Ok(format!("{}{lettre}{}", &nom[..p], &nom[p + 1..]))
}

fn lettre(i: usize) -> Result<char> {
    ensure!(i < 26, "plus de 26 textures pour un vêtement");
    Ok((b'a' + i as u8) as char)
}

/// Modèle invisible et texture légère, pour occuper une place retirée.
struct Bouchon {
    fin: String,
    peau: String,
    masque_peau: bool,
    ydd: Vec<u8>,
    ytd: PathBuf,
}

fn bouchon(c: &Catalogue, pack: usize, e: Emplacement) -> Result<Bouchon> {
    let taille = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(u64::MAX);
    let mut candidats: Vec<&Vetement> = c
        .vetements
        .iter()
        .filter(|v| v.pack == pack && v.emplacement == e && v.modele().is_some() && !v.textures.is_empty())
        .collect();
    candidats.sort_by_key(|v| taille(v.modele().unwrap()));
    let ytd = candidats
        .iter()
        .flat_map(|v| &v.textures)
        .min_by_key(|t| taille(&t.chemin))
        .ok_or_else(|| anyhow!("aucun modèle pour remplir les places {}", e.code()))?
        .chemin
        .clone();
    for v in candidats {
        if let Ok(ydd) = lire_fichier(v.modele().unwrap()).and_then(|o| rendre_invisible(&o)) {
            return Ok(Bouchon {
                fin: if e.est_accessoire() { String::new() } else { v.modeles[0].0[..2].to_string() },
                peau: v.textures[0].peau.clone(),
                masque_peau: v.peau(),
                ydd,
                ytd,
            });
        }
    }
    bail!("aucun modèle lisible pour remplir les places {}", e.code())
}

fn preparer_ressource(
    c: &Catalogue,
    plan: &Plan,
    r: &RessourceSortie,
    o: &Options,
    racine: &Path,
    fichiers: &mut Vec<(PathBuf, Contenu)>,
    marque: &mut Marque,
) -> Result<()> {
    let nom_ressource = if r.dossier.is_empty() { nettoyer_nom(&o.nom) } else { r.dossier.clone() };
    let stream = racine.join("stream");
    let mut metas_manifeste: Vec<(&str, String)> = Vec::new();
    // (personnage, ancien dlc, emplacement, ancien numéro) → nouvelle place
    let mut nouvelles: HashMap<(String, String, Emplacement, u16), (String, usize)> = HashMap::new();
    let mut boutiques: HashMap<(usize, usize), Articles> = HashMap::new();

    let fichier = |i: usize, p: &Path| match o.allegement == Niveau::Aucun || plan.intacts.contains(&i) {
        true => Contenu::Copie(p.to_path_buf()),
        false => Contenu::Allege(p.to_path_buf()),
    };
    let texture = |i: usize, p: &Path, r: &Option<Retouche>| match r {
        None => fichier(i, p),
        Some(r) => Contenu::Retouche {
            de: p.to_path_buf(),
            retouche: r.clone(),
            allege: o.allegement != Niveau::Aucun && !plan.intacts.contains(&i),
        },
    };

    for col in &r.collections {
        let complet = nom_complet(&col.ped, &col.dlc);
        if let Some((ymt, gardes)) = &col.remplacement {
            let dossier = stream.join(&complet);
            // Les variantes s'ajoutent à la fiche du pack ; sans variante, elle est copiée telle quelle.
            let mut fiche = match gardes.iter().map(|i| &c.vetements[*i]).any(|v| plan.retouches.a_variantes(v) || plan.retouches.a_retirees(v)) {
                true => ymt.as_ref().map(|y| Variations::ouvrir(y).with_context(|| y.display().to_string())).transpose()?,
                false => None,
            };
            for &i in gardes {
                let v = &c.vetements[i];
                let mut nombre = 0;
                let combler = combler(c, &plan.retouches, v, o.mode);
                let mut entrees = exportees(plan.retouches.liste(v), combler);
                let resserrer = !combler && plan.retouches.a_retirees(v);
                if resserrer {
                    let bases: Vec<u8> = entrees.iter().map(|e| v.textures[e.base].index).collect();
                    let fait = fiche.as_mut().is_some_and(|f| f.garder_textures(v.emplacement, v.numero, &bases));
                    ensure!(fait, "{} : la fiche du pack ne décrit pas toutes ses variantes", v.cle.replace('|', " "));
                    entrees.iter_mut().enumerate().for_each(|(k, e)| e.index = k as u8);
                }
                for e in entrees {
                    let p = &v.textures[e.base].chemin;
                    let mut nom = p.file_name().unwrap().to_os_string();
                    if resserrer {
                        nom = nom_de_variante(&nom.to_string_lossy(), v, lettre(e.index as usize)?)?.into();
                    } else if let Some(t) = v.textures.iter().find(|t| t.index == e.index) {
                        nom = t.chemin.file_name().unwrap().to_os_string();
                    } else {
                        if !fiche.as_mut().is_some_and(|f| f.ajouter_texture(v.emplacement, v.numero, e.index, v.textures[e.base].index)) {
                            continue;
                        }
                        nom = nom_de_variante(&nom.to_string_lossy(), v, lettre(e.index as usize)?)?.into();
                    }
                    nombre += 1;
                    fichiers.push((dossier.join(nom), texture(i, p, &e.retouche)));
                }
                for p in v.modeles.iter().chain(&v.tissus).map(|x| &x.1) {
                    let contenu = if p.extension().is_some_and(|e| e == "yld") { Contenu::Copie(p.clone()) } else { fichier(i, p) };
                    fichiers.push((dossier.join(p.file_name().unwrap()), contenu));
                }
                marque.correspondances.push(correspondance(c, v, &nom_ressource, &complet, v.numero, nombre));
            }
            if let Some(y) = ymt {
                let contenu = fiche.map_or_else(|| Contenu::Copie(y.clone()), |f| Contenu::Octets(f.ecrire()));
                fichiers.push((stream.join(y.file_name().unwrap()), contenu));
            }
            continue;
        }

        let mut fiche = Variations { drapeaux: [1, 1, 0, 0], dlc: joaat(&col.dlc), nom: col.dlc.clone(), ..Default::default() };
        let (mut composants, mut accessoires) = (Vec::new(), Vec::new());
        let mut creature: Option<Noeud> = None;
        for (&e, places) in &col.places {
            let (dossier, prefixe) = if e.est_accessoire() {
                let p = format!("{}_p_{}", col.ped, col.dlc);
                (stream.join(&p), p)
            } else {
                (stream.join(&complet), complet.clone())
            };
            let code = e.code();
            let bouche_trou = match places.iter().any(|p| *p == Place::Vide) {
                true => Some(bouchon(c, r.packs[0], e)?),
                false => None,
            };
            let (mut dessins, mut liste) = (Vec::new(), Vec::new());
            for (n, place) in places.iter().enumerate() {
                let Place::Vetement(i) = place else {
                    let b = bouche_trou.as_ref().unwrap();
                    let fin = if b.peau.is_empty() { String::new() } else { format!("_{}", b.peau) };
                    fichiers.push((
                        dossier.join(format!("{prefixe}^{code}_{n:03}{}.ydd", b.fin)),
                        Contenu::Octets(b.ydd.clone()),
                    ));
                    fichiers.push((
                        dossier.join(format!("{prefixe}^{code}_diff_{n:03}_a{fin}.ytd")),
                        Contenu::Copie(b.ytd.clone()),
                    ));
                    dessins.push(dessin_defaut(b.masque_peau, 1));
                    liste.push(accessoire_defaut(1));
                    marque.places_vides.push((complet.clone(), code.into(), n as u16));
                    continue;
                };
                let v = &c.vetements[*i];
                let source = c.collection(v);
                for (ext, modeles) in [("ydd", &v.modeles), ("yld", &v.tissus)] {
                    for (fin, p) in modeles {
                        fichiers.push((
                            dossier.join(format!("{prefixe}^{code}_{n:03}{fin}.{ext}")),
                            if ext == "ydd" { fichier(*i, p) } else { Contenu::Copie(p.clone()) },
                        ));
                    }
                }
                // Une variante se glisse à la suite, avec la fiche de la texture dont elle part.
                let presentes = textures_utiles(c, v);
                let entrees = plan.retouches.liste(v).into_iter().filter(|e| presentes.contains(&e.base)).collect();
                let (utiles, retouches): (Vec<usize>, Vec<Option<Retouche>>) = exportees(entrees, combler(c, &plan.retouches, v, o.mode))
                    .into_iter()
                    .take(MAX_TEXTURES)
                    .map(|e| (e.base, e.retouche))
                    .unzip();
                for (t, (&k, retouche)) in utiles.iter().zip(&retouches).enumerate() {
                    let f = &v.textures[k];
                    let fin = if f.peau.is_empty() { String::new() } else { format!("_{}", f.peau) };
                    fichiers.push((
                        dossier.join(format!("{prefixe}^{code}_diff_{n:03}_{}{fin}.ytd", lettre(t)?)),
                        texture(*i, &f.chemin, retouche),
                    ));
                }
                let index = |k: &usize| v.textures[*k].index as usize;
                match e {
                    Emplacement::Image(_) => unreachable!("une image n'a pas de numéro"),
                    Emplacement::Composant(s) => {
                        let origine = source
                            .variations
                            .as_ref()
                            .and_then(|f| f.composants[s as usize].as_ref()?.get(v.numero as usize));
                        dessins.push(match origine {
                            Some(d) => {
                                let mut d = d.clone();
                                d.textures = utiles.iter().map(|k| d.textures[index(k)]).collect();
                                d
                            }
                            None => dessin_defaut(v.peau(), utiles.len()),
                        });
                    }
                    Emplacement::Accessoire(x) => {
                        let origine = source
                            .variations
                            .as_ref()
                            .and_then(|f| f.accessoires.iter().find(|a| a.0 == x)?.1.get(v.numero as usize));
                        liste.push(match origine {
                            Some(d) => {
                                let mut d = d.clone();
                                d.textures = utiles
                                    .iter()
                                    .enumerate()
                                    .map(|(t, k)| {
                                        let mut o = d.textures.get(index(k)).copied().unwrap_or(texture_accessoire(t));
                                        o[8] = t as u8;
                                        o
                                    })
                                    .collect();
                                d
                            }
                            None => accessoire_defaut(utiles.len()),
                        });
                    }
                }

                let articles = match boutiques.entry((v.pack, v.collection)) {
                    std::collections::hash_map::Entry::Occupied(x) => x.into_mut(),
                    std::collections::hash_map::Entry::Vacant(x) => x.insert(match &source.boutique {
                        Some(f) => metas::lire_boutique(f).with_context(|| f.display().to_string())?,
                        None => Articles::new(),
                    }),
                };
                for (t, k) in utiles.iter().enumerate() {
                    let unique = format!("CLO_{}_{code}_{n}_{t}", col.dlc).to_ascii_uppercase();
                    let original = articles.get(&(e, v.numero, index(k) as u8));
                    let sortie = if e.est_accessoire() { &mut accessoires } else { &mut composants };
                    sortie.push(metas::article(original, e, n, t, &unique));
                }
                if let Some(arbre) = source.creature.as_ref().and_then(|n| c.packs[v.pack].creatures.get(n)) {
                    reprendre_reglages(arbre, &mut creature, e, v.numero, n);
                }
                nouvelles.insert((source.ped.clone(), source.dlc.clone(), e, v.numero), (col.dlc.clone(), n));
                marque.correspondances.push(correspondance(c, v, &nom_ressource, &complet, n as u16, utiles.len()));
            }
            match e {
                Emplacement::Image(_) => unreachable!("une image n'a pas de numéro"),
                Emplacement::Composant(s) => fiche.composants[s as usize] = Some(dessins),
                Emplacement::Accessoire(x) => fiche.accessoires.push((x, liste)),
            }
        }
        let total: usize = fiche.accessoires.iter().map(|a| a.1.len()).sum();
        ensure!(total <= 255, "{complet} : {total} accessoires, le jeu en accepte 255 par collection");

        let nom_creature = creature.map(|arbre| {
            let nom = format!("MP_CreatureMetadata_{}", col.dlc);
            let chemin = stream.join("creaturemetadata").join(format!("{}.ymt", nom.to_ascii_lowercase()));
            fichiers.push((chemin, Contenu::Octets(rbf::ecrire(&arbre))));
            nom
        });
        fichiers.push((stream.join(format!("{complet}.ymt")), Contenu::Octets(fiche.ecrire())));
        let meta = format!("{complet}_shop.meta");
        let texte = metas::boutique(&col.ped, col.sexe, &col.dlc, nom_creature.as_deref(), &composants, &accessoires);
        fichiers.push((racine.join(&meta), Contenu::Octets(texte.into_bytes())));
        metas_manifeste.push(("SHOP_PED_APPAREL_META_FILE", meta));
    }

    let alternatives = reprendre_alternatives(c, r, &nouvelles)?;
    if !alternatives.is_empty() {
        let nom = "pedalternatevariations.meta";
        fichiers.push((racine.join(nom), Contenu::Octets(metas::ecrire_alternatives(&alternatives).into_bytes())));
        metas_manifeste.push(("ALTERNATE_VARIATIONS_FILE", nom.into()));
    }
    let premiere = reprendre_premiere_personne(c, r, &nouvelles)?;
    if !premiere.is_empty() {
        let nom = "first_person_alternates.meta";
        fichiers.push((racine.join(nom), Contenu::Octets(metas::ecrire_premiere_personne(&premiere).into_bytes())));
        metas_manifeste.push(("PED_FIRST_PERSON_ALTERNATE_DATA", nom.into()));
    }
    for &i in &r.images {
        let chemin = &c.vetements[i].textures[0].chemin;
        let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
        let retouche = plan.retouches.liste(&c.vetements[i]).swap_remove(0).retouche;
        fichiers.push((stream.join("images").join(&nom), texture(i, chemin, &retouche)));
        marque.images.push(nom);
    }
    for f in &r.autres {
        fichiers.push((stream.join("autres").join(f.file_name().unwrap()), Contenu::Copie(f.clone())));
    }

    let mut m = String::from("-- Pack trié avec SuperClothes\n\nfx_version 'cerulean'\ngame { 'gta5' }\n");
    if !metas_manifeste.is_empty() {
        m += "\nfiles {\n";
        for (_, f) in &metas_manifeste {
            m += &format!("  '{f}',\n");
        }
        m += "}\n\n";
        for (genre, f) in &metas_manifeste {
            m += &format!("data_file '{genre}' '{f}'\n");
        }
    }
    fichiers.push((racine.join("fxmanifest.lua"), Contenu::Octets(m.into_bytes())));
    Ok(())
}

fn correspondance(
    c: &Catalogue,
    v: &Vetement,
    ressource: &str,
    complet: &str,
    nouveau: u16,
    textures: usize,
) -> Correspondance {
    Correspondance {
        pack: c.packs[v.pack].nom.clone(),
        ancienne_collection: c.collection(v).complet(),
        emplacement: v.emplacement.code().into(),
        ancien_numero: v.numero,
        ressource: ressource.into(),
        nouvelle_collection: complet.into(),
        nouveau_numero: nouveau,
        textures,
    }
}

/// Recopie les réglages (talons, chapeaux sur cheveux) d'un vêtement avec son nouveau numéro.
fn reprendre_reglages(arbre: &Noeud, sortie: &mut Option<Noeud>, e: Emplacement, ancien: u16, nouveau: usize) {
    let (groupe, champ_type, champ_numero) = match e {
        Emplacement::Image(_) => unreachable!("une image n'a pas de numéro"),
        Emplacement::Composant(_) => ("pedCompExpressions", "pedCompID", "pedCompVarIndex"),
        Emplacement::Accessoire(_) => ("pedPropExpressions", "pedPropID", "pedPropVarIndex"),
    };
    let Some(source) = arbre.enfants().iter().find(|g| g.nom() == groupe) else { return };
    for item in source.enfants() {
        if item.entier(champ_type) != Some(e.numero_jeu() as u32) || item.entier(champ_numero) != Some(ancien as u32) {
            continue;
        }
        let cible = sortie.get_or_insert_with(|| {
            let mut vide = arbre.clone();
            if let Noeud::Structure { enfants, .. } = &mut vide {
                for g in enfants {
                    if let Noeud::Structure { enfants, .. } = g {
                        enfants.clear();
                    }
                }
            }
            vide
        });
        let mut item = item.clone();
        item.fixer_entier(champ_numero, nouveau as u32);
        let Noeud::Structure { enfants, .. } = cible else { return };
        if !enfants.iter().any(|g| g.nom() == groupe) {
            enfants.push(Noeud::Structure { nom: groupe.into(), reserve: [0; 4], attributs: 0, enfants: Vec::new() });
        }
        if let Some(Noeud::Structure { enfants, .. }) = enfants.iter_mut().find(|g| g.nom() == groupe) {
            enfants.push(item);
        }
    }
}

type Nouvelles = HashMap<(String, String, Emplacement, u16), (String, usize)>;

fn reprendre_alternatives(c: &Catalogue, r: &RessourceSortie, nouvelles: &Nouvelles) -> Result<Alternatives> {
    let mut sortie = Alternatives::new();
    for &p in &r.packs {
        let pack = &c.packs[p];
        let Some(f) = &pack.alternatives else { continue };
        for (ped, liste) in metas::lire_alternatives(f).with_context(|| f.display().to_string())? {
            // Une référence au pack suit son vêtement ; une référence extérieure reste telle quelle.
            let traduire = |x: &Reference| -> Option<Reference> {
                let dlc = x.dlc.to_ascii_lowercase();
                if dlc.is_empty() || !pack.collections.iter().any(|k| k.dlc == dlc) {
                    return Some(x.clone());
                }
                let cle = (ped.clone(), dlc, Emplacement::Composant(x.composant as u8), x.index as u16);
                let (dlc, n) = nouvelles.get(&cle)?;
                Some(Reference { dlc: dlc.clone(), composant: x.composant, index: *n as u32 })
            };
            for ((cible, alt), sources) in &liste {
                let Some(cible) = traduire(cible) else { continue };
                let sources: Vec<_> = sources.iter().filter_map(&traduire).collect();
                if !sources.is_empty() {
                    sortie.entry(ped.clone()).or_default().entry((cible, *alt)).or_default().extend(sources);
                }
            }
        }
    }
    Ok(sortie)
}

fn reprendre_premiere_personne(
    c: &Catalogue,
    r: &RessourceSortie,
    nouvelles: &Nouvelles,
) -> Result<Vec<(String, u32)>> {
    let mut sortie = Vec::new();
    for f in r.packs.iter().filter_map(|p| c.packs[*p].premiere_personne.as_ref()) {
        for (nom, alt) in metas::lire_premiere_personne(f).with_context(|| f.display().to_string())? {
            // Forme : MP_M_Freemode_01_mp_m_pack/jbib_113_u
            let Some((collection, piece)) = nom.split_once('/') else { continue };
            let mut parts = piece.splitn(3, '_');
            let (Some(code), Some(numero)) = (parts.next(), parts.next().and_then(|n| n.parse::<u16>().ok())) else { continue };
            let fin = parts.next().unwrap_or("u");
            let Some(e) = Emplacement::depuis_code(&code.to_ascii_lowercase()) else { continue };
            let collection = collection.to_ascii_lowercase();
            let trouve = nouvelles
                .iter()
                .find(|((ped, dlc, x, n), _)| *x == e && *n == numero && nom_complet(ped, dlc) == collection);
            if let Some(((ped, ..), (dlc, n))) = trouve {
                sortie.push((format!("{}/{code}_{n:03}_{fin}", nom_complet(ped, dlc)), alt));
            }
        }
    }
    Ok(sortie)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_de_pack() {
        assert_eq!(nettoyer_nom("  Vêtements du Serveur (2027) "), "vetements_du_serveur_2027");
        assert_eq!(nettoyer_nom("../.."), "");
    }
}
