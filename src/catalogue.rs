//! Lecture d'un dossier de packs : quels vêtements existent, et avec quels fichiers.

use crate::rbf::{self, Noeud};
use crate::rsc7::{joaat, lire_fichier};
use crate::ymt::Variations;
use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Fichier posé à la racine de nos exports, pour ne pas les relire comme des packs source.
pub const MARQUE_EXPORT: &str = "superclothes-export.json";

pub const COMPOSANTS: [(&str, &str); 12] = [
    ("head", "Visages"),
    ("berd", "Masques"),
    ("hair", "Coiffures"),
    ("uppr", "Bras et torses"),
    ("lowr", "Pantalons et jupes"),
    ("hand", "Sacs"),
    ("feet", "Chaussures"),
    ("teef", "Accessoires de cou"),
    ("accs", "Dessous et t-shirts"),
    ("task", "Gilets pare-balles"),
    ("decl", "Logos et décalques"),
    ("jbib", "Hauts et vestes"),
];

pub const ACCESSOIRES: [(&str, &str); 13] = [
    ("p_head", "Chapeaux"),
    ("p_eyes", "Lunettes"),
    ("p_ears", "Boucles d'oreilles"),
    ("p_mouth", "Bouche"),
    ("p_lhand", "Main gauche"),
    ("p_rhand", "Main droite"),
    ("p_lwrist", "Montres"),
    ("p_rwrist", "Bracelets"),
    ("p_hip", "Hanche"),
    ("p_lfoot", "Pied gauche"),
    ("p_rfoot", "Pied droit"),
    ("p_ph_lhand", "Main gauche (objet)"),
    ("p_ph_rhand", "Main droite (objet)"),
];

/// Images posées sur la peau, rangées d'après leur nom de fichier : (code, titre, morceaux de nom).
/// La première ligne qui correspond l'emporte ; la dernière prend le reste.
pub const IMAGES: [(&str, &str, &[&str]); 11] = [
    ("tatouage", "Tatouages", &["_tat_", "tattoo"]),
    ("visage", "Peintures de visage", &["facepaint", "demonic", "hwskull", "sugarskull"]),
    ("maquillage", "Maquillage", &["makeup"]),
    ("levres", "Rouges à lèvres", &["lips"]),
    ("joues", "Fards à joues", &["blusher", "cheeks"]),
    ("sourcils", "Sourcils", &["eyebrow"]),
    ("barbe", "Barbes et pilosité", &["beard", "body_hair"]),
    ("cheveux", "Racines de cheveux", &["hair"]),
    ("yeux", "Yeux", &["eye_colour", "eye_color"]),
    ("peau", "Peaux et marques", &["skin", "spots"]),
    ("autre", "Autres images", &[]),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Emplacement {
    Composant(u8),
    Accessoire(u8),
    /// Tatouage, maquillage... : une image seule, sans modèle 3D ni numéro en jeu.
    Image(u8),
}

impl Emplacement {
    pub fn code(self) -> &'static str {
        match self {
            Self::Composant(i) => COMPOSANTS[i as usize].0,
            Self::Accessoire(i) => ACCESSOIRES[i as usize].0,
            Self::Image(i) => IMAGES[i as usize].0,
        }
    }
    pub fn nom(self) -> &'static str {
        match self {
            Self::Composant(i) => COMPOSANTS[i as usize].1,
            Self::Accessoire(i) => ACCESSOIRES[i as usize].1,
            Self::Image(i) => IMAGES[i as usize].1,
        }
    }
    pub fn est_accessoire(self) -> bool {
        matches!(self, Self::Accessoire(_))
    }
    pub fn est_image(self) -> bool {
        matches!(self, Self::Image(_))
    }
    /// En jeu, le joueur choisit la couleur : le fichier n'en donne qu'une ébauche.
    pub fn teinte_par_le_joueur(self) -> bool {
        self == Self::Composant(2) || matches!(self, Self::Image(3..=7))
    }
    /// Accroché à la tête : chapeau, lunettes, oreilles, bouche.
    pub fn sur_la_tete(self) -> bool {
        matches!(self, Self::Accessoire(0..=3))
    }
    pub fn numero_jeu(self) -> u8 {
        match self {
            Self::Composant(i) | Self::Accessoire(i) | Self::Image(i) => i,
        }
    }
    pub fn depuis_code(code: &str) -> Option<Self> {
        let cherche = |t: &[(&str, &str)]| t.iter().position(|(c, _)| *c == code).map(|i| i as u8);
        cherche(&COMPOSANTS).map(Self::Composant).or_else(|| cherche(&ACCESSOIRES).map(Self::Accessoire))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Sexe {
    Homme,
    Femme,
}

impl Sexe {
    pub fn lettre(self) -> char {
        if self == Self::Homme { 'm' } else { 'f' }
    }
}

#[derive(Clone, Debug)]
pub struct FichierTexture {
    /// Position dans la liste du jeu : a = 0, b = 1...
    pub index: u8,
    /// `uni`, `whi`, `bla`... vide pour un accessoire.
    pub peau: String,
    pub chemin: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Vetement {
    pub pack: usize,
    pub collection: usize,
    pub sexe: Sexe,
    pub emplacement: Emplacement,
    pub numero: u16,
    /// Remplace un vêtement du jeu au lieu d'en ajouter un.
    pub remplace: bool,
    /// (fin du nom de fichier, chemin) ; le modèle principal est en premier.
    pub modeles: Vec<(String, PathBuf)>,
    pub tissus: Vec<(String, PathBuf)>,
    pub textures: Vec<FichierTexture>,
    pub problemes: Vec<String>,
    /// Clé stable, utilisée pour enregistrer les choix.
    pub cle: String,
    /// Pour une image : les autres packs qui contiennent exactement le même fichier.
    pub autres_packs: Vec<usize>,
}

impl Vetement {
    pub fn modele(&self) -> Option<&Path> {
        self.modeles.first().map(|(_, c)| c.as_path())
    }
    pub fn est_image(&self) -> bool {
        self.emplacement.est_image()
    }
    pub fn dans_pack(&self, p: usize) -> bool {
        self.pack == p || self.autres_packs.contains(&p)
    }
    /// Nom affiché : type et numéro, ou nom du fichier pour une image.
    pub fn titre(&self) -> String {
        match self.textures.first() {
            Some(t) if self.est_image() => radical(&t.chemin),
            _ => format!("{} {:03}", self.emplacement.code(), self.numero),
        }
    }
    /// Vrai si le vêtement laisse voir la peau (`_r`).
    pub fn peau(&self) -> bool {
        self.modeles.first().is_some_and(|(s, _)| s.starts_with("_r"))
    }
}

/// Un jeu de vêtements numéroté à partir de zéro : un `.ymt` et ses fichiers.
pub struct Collection {
    pub ped: String,
    pub sexe: Sexe,
    /// Nom court (`mp_m_monpack`), vide pour les remplacements du jeu de base.
    pub dlc: String,
    pub variations: Option<Variations>,
    pub chemin_ymt: Option<PathBuf>,
    pub boutique: Option<PathBuf>,
    /// Nom du fichier de réglages (talons...) cité par la boutique.
    pub creature: Option<String>,
}

impl Collection {
    pub fn complet(&self) -> String {
        nom_complet(&self.ped, &self.dlc)
    }
}

pub fn nom_complet(ped: &str, dlc: &str) -> String {
    if dlc.is_empty() { ped.to_string() } else { format!("{ped}_{dlc}") }
}

pub struct Pack {
    pub nom: String,
    pub chemin: PathBuf,
    pub collections: Vec<Collection>,
    /// Fichiers de stream qui ne sont ni des vêtements ni des images.
    pub autres: Vec<PathBuf>,
    pub creatures: HashMap<String, Noeud>,
    pub alternatives: Option<PathBuf>,
    pub premiere_personne: Option<PathBuf>,
    pub problemes: Vec<String>,
}

pub struct Catalogue {
    pub racine: PathBuf,
    pub packs: Vec<Pack>,
    pub vetements: Vec<Vetement>,
}

enum Fichier {
    Modele(String),
    Tissu(String),
    Texture(u8, String),
}

struct Reconnu {
    ped: &'static str,
    dlc: String,
    emplacement: Emplacement,
    numero: u16,
    fichier: Fichier,
}

const PEDS: [(&str, Sexe); 2] = [("mp_m_freemode_01", Sexe::Homme), ("mp_f_freemode_01", Sexe::Femme)];

/// `mp_m_freemode_01_mp_m_x` → (ped, dlc). Accepte aussi la forme accessoire `_p_`.
fn separer_prefixe(prefixe: &str) -> Option<(&'static str, String)> {
    let (ped, _) = PEDS.iter().find(|(p, _)| prefixe.starts_with(p))?;
    let reste = &prefixe[ped.len()..];
    let reste = match reste.strip_prefix("_p") {
        Some(r) if r.is_empty() || r.starts_with('_') => r,
        _ => reste,
    };
    match reste.strip_prefix('_') {
        Some(d) if !d.is_empty() => Some((ped, d.to_string())),
        _ if reste.is_empty() => Some((ped, String::new())),
        _ => None,
    }
}

/// Analyse un nom de fichier ; `None` si ce n'est pas un vêtement.
fn reconnaitre(nom: &str) -> Option<Reconnu> {
    let nom = nom.to_ascii_lowercase();
    let (radical, ext) = nom.rsplit_once('.')?;
    let (prefixe, reste) = radical.split_once('^')?;
    let (ped, dlc) = separer_prefixe(prefixe)?;
    let noms = ACCESSOIRES.iter().chain(&COMPOSANTS).map(|(c, _)| *c);
    let (code, suite) = noms
        .filter_map(|c| Some((c, reste.strip_prefix(c)?.strip_prefix('_')?)))
        .max_by_key(|(c, _)| c.len())?;
    let (texture, suite) = match suite.strip_prefix("diff_") {
        Some(s) => (true, s),
        None => (false, suite),
    };
    let chiffres = suite.bytes().take_while(u8::is_ascii_digit).count();
    let numero = suite[..chiffres].parse().ok()?;
    let fin = &suite[chiffres..];
    let fichier = match (ext, texture) {
        ("ytd", true) => {
            let mut parts = fin.strip_prefix('_')?.splitn(2, '_');
            let lettre = parts.next()?;
            if lettre.len() != 1 || !lettre.as_bytes()[0].is_ascii_lowercase() {
                return None;
            }
            Fichier::Texture(lettre.as_bytes()[0] - b'a', parts.next().unwrap_or("").to_string())
        }
        ("ydd", false) => Fichier::Modele(fin.to_string()),
        ("yld", false) => Fichier::Tissu(fin.to_string()),
        _ => return None,
    };
    Some(Reconnu { ped, dlc, emplacement: Emplacement::depuis_code(code)?, numero, fichier })
}

/// Fichiers d'un dossier, sans suivre les liens ni entrer dans les dossiers exclus.
pub fn lister(dossier: &Path, profondeur: usize, sortie: &mut Vec<PathBuf>) {
    let Ok(entrees) = std::fs::read_dir(dossier) else { return };
    for e in entrees.flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() && profondeur > 0 => lister(&e.path(), profondeur - 1, sortie),
            Ok(t) if t.is_file() => sortie.push(e.path()),
            _ => {}
        }
    }
}

pub fn est_pack(dossier: &Path) -> bool {
    dossier.join("fxmanifest.lua").is_file() || dossier.join("__resource.lua").is_file()
}

fn trouver_packs(dossier: &Path, profondeur: usize, sortie: &mut Vec<PathBuf>) {
    if est_pack(dossier) {
        sortie.push(dossier.to_path_buf());
        return;
    }
    if profondeur == 0 {
        return;
    }
    let Ok(entrees) = std::fs::read_dir(dossier) else { return };
    for e in entrees.flatten() {
        let p = e.path();
        // Un export « un pack par origine » porte sa marque dans le dossier parent.
        if e.file_type().is_ok_and(|t| t.is_dir()) && !p.join(MARQUE_EXPORT).exists() {
            trouver_packs(&p, profondeur - 1, sortie);
        }
    }
}

fn nom_fichier(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn radical(p: &Path) -> String {
    p.file_stem().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

impl Catalogue {
    pub fn ouvrir(racine: &Path) -> Result<Self> {
        ensure!(racine.is_dir(), "le dossier {} n'existe pas", racine.display());
        let mut dossiers = Vec::new();
        trouver_packs(racine, 4, &mut dossiers);
        ensure!(
            !dossiers.is_empty(),
            "aucun pack trouvé ici : il faut un dossier qui contient un fxmanifest.lua, ou un dossier parent"
        );
        dossiers.sort();
        let lus: Vec<_> = dossiers
            .par_iter()
            .enumerate()
            .map(|(i, d)| lire_pack(i, d, racine).with_context(|| nom_fichier(d)))
            .collect::<Result<_>>()?;
        let mut c = Catalogue { racine: racine.to_path_buf(), packs: Vec::new(), vetements: Vec::new() };
        for (p, v) in lus {
            c.packs.push(p);
            c.vetements.extend(v);
        }
        c.ajouter_images();
        Ok(c)
    }

    /// Collection d'un vêtement ; une image n'en a pas.
    pub fn collection(&self, v: &Vetement) -> &Collection {
        &self.packs[v.pack].collections[v.collection]
    }

    /// D'où vient l'élément, pour l'affichage.
    pub fn origine(&self, v: &Vetement) -> String {
        if !v.est_image() {
            return format!("{}, {}", self.packs[v.pack].nom, self.collection(v).complet());
        }
        let noms: Vec<_> = std::iter::once(&v.pack).chain(&v.autres_packs).map(|p| self.packs[*p].nom.as_str()).collect();
        noms.join(", ")
    }

    /// Tatouages et maquillages, à la suite des vêtements. Un fichier identique
    /// dans plusieurs packs n'apparaît qu'une fois : une seule décision suffit.
    fn ajouter_images(&mut self) {
        let mut fichiers = Vec::new();
        for (p, pack) in self.packs.iter_mut().enumerate() {
            let (images, reste) = std::mem::take(&mut pack.autres)
                .into_iter()
                .partition::<Vec<_>, _>(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("ytd")));
            pack.autres = reste;
            fichiers.extend(images.into_iter().map(|f| (p, f)));
        }
        let empreintes: Vec<u64> =
            fichiers.par_iter().map(|(_, f)| std::fs::read(f).map_or(0, |o| empreinte(&o))).collect();
        let mut uniques: BTreeMap<(u8, String, u64), (Vec<usize>, PathBuf)> = BTreeMap::new();
        for ((p, f), e) in fichiers.into_iter().zip(empreintes) {
            let nom = radical(&f);
            let (packs, _) = uniques.entry((genre_image(&nom), nom, e)).or_insert_with(|| (Vec::new(), f));
            if !packs.contains(&p) {
                packs.push(p);
            }
        }
        let mut rangs = [0u16; IMAGES.len()];
        for ((genre, nom, e), (mut packs, chemin)) in uniques {
            let mut v = vetement_vide(packs.remove(0), Emplacement::Image(genre), rangs[genre as usize]);
            rangs[genre as usize] += 1;
            v.collection = usize::MAX;
            v.autres_packs = packs;
            v.textures.push(FichierTexture { index: 0, peau: String::new(), chemin });
            v.cle = format!("image|{nom}|{e:016x}");
            self.vetements.push(v);
        }
    }
}

fn genre_image(nom: &str) -> u8 {
    IMAGES.iter().position(|(_, _, m)| m.iter().any(|x| nom.contains(x))).unwrap_or(IMAGES.len() - 1) as u8
}

/// FNV-1a : stable d'une version à l'autre, car l'empreinte entre dans la clé des choix.
fn empreinte(octets: &[u8]) -> u64 {
    octets.iter().fold(0xcbf2_9ce4_8422_2325, |h, o| (h ^ *o as u64).wrapping_mul(0x100_0000_01b3))
}

fn lire_pack(index: usize, dossier: &Path, racine: &Path) -> Result<(Pack, Vec<Vetement>)> {
    let mut fichiers = Vec::new();
    lister(dossier, 12, &mut fichiers);
    fichiers.sort();
    let nom = match dossier.strip_prefix(racine) {
        Ok(r) if !r.as_os_str().is_empty() => r.to_string_lossy().replace('\\', "/"),
        _ => nom_fichier(dossier),
    };
    let mut pack = Pack {
        nom,
        chemin: dossier.to_path_buf(),
        collections: Vec::new(),
        autres: Vec::new(),
        creatures: HashMap::new(),
        alternatives: None,
        premiere_personne: None,
        problemes: Vec::new(),
    };
    let mut groupes: BTreeMap<(String, String), BTreeMap<(Emplacement, u16), Vetement>> = BTreeMap::new();
    let mut fiches: HashMap<(String, String), (PathBuf, Option<Variations>)> = HashMap::new();
    let mut boutiques = HashMap::new();
    for m in ["fxmanifest.lua", "__resource.lua"] {
        if std::fs::read_to_string(dossier.join(m)).is_ok_and(|t| t.contains("PED_OVERLAY_FILE")) {
            pack.problemes.push(format!(
                "{m} : ce pack déclare ses propres tatouages. Leurs images se trient ici, mais l'export ne reprend pas cette déclaration"
            ));
        }
    }

    for f in fichiers {
        let nom = nom_fichier(&f);
        let ext = f.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "ydd" | "ytd" | "yld" => match reconnaitre(&nom) {
                Some(r) => ranger(index, &mut groupes, r, f, &mut pack.problemes),
                None => pack.autres.push(f),
            },
            "ymt" => {
                let octets = match lire_fichier(&f) {
                    Ok(o) => o,
                    Err(e) => {
                        pack.problemes.push(format!("{nom} : {e:#}"));
                        continue;
                    }
                };
                if octets.starts_with(b"RBF0") {
                    match rbf::lire(&octets) {
                        Ok(n) => {
                            pack.creatures.insert(radical(&f), n);
                        }
                        Err(e) => pack.problemes.push(format!("{nom} : {e:#}")),
                    }
                } else if let Some((ped, dlc)) = separer_prefixe(&radical(&f)) {
                    let v = match Variations::ouvrir(&f) {
                        Ok(v) => {
                            pack.problemes.extend(v.remarques.iter().map(|r| format!("{nom} : {r}")));
                            if !dlc.is_empty() && v.dlc != joaat(&dlc) {
                                pack.problemes.push(format!("{nom} : le nom interne ne correspond pas à « {dlc} »"));
                            }
                            Some(v)
                        }
                        Err(e) => {
                            pack.problemes.push(format!("{nom} : {e:#}"));
                            None
                        }
                    };
                    fiches.insert((ped.to_string(), dlc), (f, v));
                } else {
                    pack.autres.push(f);
                }
            }
            "meta" => {
                let Ok(texte) = std::fs::read_to_string(&f) else {
                    pack.problemes.push(format!("{nom} : texte illisible"));
                    continue;
                };
                if texte.contains("<ShopPedApparel") {
                    let champ = |c: &str| {
                        let d = texte.find(&format!("<{c}>"))? + c.len() + 2;
                        Some(texte[d..d + texte[d..].find('<')?].trim().to_ascii_lowercase())
                    };
                    if let Some(complet) = champ("fullDlcName") {
                        boutiques.insert(complet, (f, champ("creatureMetaData")));
                    }
                } else if texte.contains("<CAlternateVariations") {
                    pack.alternatives = Some(f);
                } else if texte.contains("<FirstPersonAlternateData") {
                    pack.premiere_personne = Some(f);
                }
            }
            _ => {}
        }
    }

    for cle in fiches.keys() {
        groupes.entry(cle.clone()).or_default();
    }
    let mut vetements = Vec::new();
    for ((ped, dlc), mut groupe) in groupes {
        let sexe = PEDS.iter().find(|(p, _)| *p == ped).unwrap().1;
        let (chemin_ymt, variations) = match fiches.remove(&(ped.clone(), dlc.clone())) {
            Some((c, v)) => (Some(c), v),
            None => (None, None),
        };
        let complet = nom_complet(&ped, &dlc);
        if chemin_ymt.is_none() {
            pack.problemes.push(format!("{complet} : pas de fichier .ymt, le jeu ne verra pas ces vêtements"));
        }
        let (boutique, creature) = match boutiques.remove(&complet) {
            Some((f, c)) => (Some(f), c),
            None => (None, None),
        };
        if let Some(v) = &variations {
            completer(v, &mut groupe, dlc.is_empty(), &complet, &mut pack.problemes);
        }
        let collection = pack.collections.len();
        for v in groupe.values_mut() {
            v.collection = collection;
            v.sexe = sexe;
            v.remplace = dlc.is_empty();
            v.cle = format!("{}|{}|{}|{:03}", pack.nom, complet, v.emplacement.code(), v.numero);
            v.modeles.sort_by_key(|(s, _)| s.len());
            v.textures.sort_by_key(|t| t.index);
            if v.modeles.is_empty() {
                v.problemes.push("modèle 3D (.ydd) absent".into());
            }
            if v.textures.is_empty() {
                v.problemes.push("aucune texture (.ytd)".into());
            }
        }
        vetements.extend(groupe.into_values());
        pack.collections.push(Collection { ped, sexe, dlc, variations, chemin_ymt, boutique, creature });
    }
    Ok((pack, vetements))
}

fn vetement_vide(pack: usize, emplacement: Emplacement, numero: u16) -> Vetement {
    Vetement {
        pack,
        collection: 0,
        sexe: Sexe::Homme,
        emplacement,
        numero,
        remplace: false,
        modeles: Vec::new(),
        tissus: Vec::new(),
        textures: Vec::new(),
        problemes: Vec::new(),
        cle: String::new(),
        autres_packs: Vec::new(),
    }
}

fn ranger(
    pack: usize,
    groupes: &mut BTreeMap<(String, String), BTreeMap<(Emplacement, u16), Vetement>>,
    r: Reconnu,
    chemin: PathBuf,
    problemes: &mut Vec<String>,
) {
    let v = groupes
        .entry((r.ped.to_string(), r.dlc))
        .or_default()
        .entry((r.emplacement, r.numero))
        .or_insert_with(|| vetement_vide(pack, r.emplacement, r.numero));
    let double = match r.fichier {
        Fichier::Modele(s) => {
            let d = v.modeles.iter().any(|(x, _)| *x == s);
            if !d {
                v.modeles.push((s, chemin.clone()));
            }
            d
        }
        Fichier::Tissu(s) => {
            v.tissus.push((s, chemin.clone()));
            false
        }
        Fichier::Texture(index, peau) => {
            let d = v.textures.iter().any(|t| t.index == index);
            if !d {
                v.textures.push(FichierTexture { index, peau, chemin: chemin.clone() });
            }
            d
        }
    };
    if double {
        problemes.push(format!("{} : fichier en double, seul le premier est utilisé", nom_fichier(&chemin)));
    }
}

/// Compare les fichiers à ce qu'annonce le `.ymt`.
fn completer(
    v: &Variations,
    groupe: &mut BTreeMap<(Emplacement, u16), Vetement>,
    base: bool,
    complet: &str,
    problemes: &mut Vec<String>,
) {
    let mut annonces: BTreeMap<(Emplacement, u16), usize> = BTreeMap::new();
    for (slot, dessins) in v.composants.iter().enumerate() {
        for (i, d) in dessins.iter().flatten().enumerate() {
            annonces.insert((Emplacement::Composant(slot as u8), i as u16), d.textures.len());
        }
    }
    for (ancre, liste) in &v.accessoires {
        if *ancre as usize >= ACCESSOIRES.len() {
            problemes.push(format!("{complet} : point d'ancrage {ancre} inconnu"));
            continue;
        }
        for (i, a) in liste.iter().enumerate() {
            annonces.insert((Emplacement::Accessoire(*ancre), i as u16), a.textures.len());
        }
    }
    for (cle, v) in groupe.iter_mut() {
        match annonces.remove(cle) {
            None => v.problemes.push("absent du .ymt : invisible en jeu".into()),
            Some(n) => {
                let presentes = v.textures.iter().filter(|t| (t.index as usize) < n).count();
                // Un pack de remplacement ne fournit souvent qu'une partie des fichiers.
                if presentes < n && !base {
                    v.problemes.push(format!("{} texture(s) annoncée(s) mais absente(s)", n - presentes));
                }
                if presentes < v.textures.len() {
                    v.problemes
                        .push(format!("{} texture(s) en trop, ignorée(s) par le jeu", v.textures.len() - presentes));
                }
            }
        }
    }
    if !base && !annonces.is_empty() {
        let exemples: Vec<_> = annonces.keys().take(4).map(|(e, n)| format!("{} {n}", e.code())).collect();
        problemes.push(format!(
            "{complet} : {} vêtement(s) annoncé(s) sans fichiers ({}...)",
            annonces.len(),
            exemples.join(", ")
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(n: &str) -> (String, String, u16) {
        let r = reconnaitre(n).unwrap();
        (r.dlc, r.emplacement.code().to_string(), r.numero)
    }

    #[test]
    fn noms_de_fichiers() {
        assert_eq!(r("mp_m_freemode_01_mp_m_x^jbib_012_u.ydd"), ("mp_m_x".into(), "jbib".into(), 12));
        assert_eq!(r("mp_f_freemode_01_p_mp_f_x^p_head_diff_003_b.ytd"), ("mp_f_x".into(), "p_head".into(), 3));
        assert_eq!(r("mp_f_freemode_01^berd_diff_001_a_uni.ytd"), ("".into(), "berd".into(), 1));
        assert!(matches!(reconnaitre("mp_m_freemode_01^jbib_003_u_1.ydd").unwrap().fichier,
            Fichier::Modele(s) if s == "_u_1"));
        assert!(reconnaitre("mp_m_freemode_01^mp_fm_faov_blusher_000.ytd").is_none());
        assert!(reconnaitre("demonic_001.ytd").is_none());
        assert!(reconnaitre("../../x^jbib_1.ydd").is_none());
        for (nom, genre) in [
            ("mp_vinewood_tat_012", "tatouage"),
            ("mp_gunrunning_tattoo_001", "tatouage"),
            ("mp_fm_body_hair_003", "barbe"),
            ("mp_biker_hair_004", "cheveux"),
            ("mp_fm_faov_eyebrowf_003", "sourcils"),
            ("mp_eye_colour", "yeux"),
            ("decor", "autre"),
        ] {
            assert_eq!(IMAGES[genre_image(nom) as usize].0, genre, "{nom}");
        }
        // Un pack dont le nom commence par « p » n'est pas un accessoire.
        assert_eq!(r("mp_m_freemode_01_police^jbib_000_u.ydd").0, "police");
    }
}
