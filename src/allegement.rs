//! Allègement des textures : même vêtement, moins de mémoire chez les joueurs.
//!
//! Trois moyens, du plus fidèle au plus visible : retirer un canal de transparence
//! vide (aucun pixel ne change), compresser ce qui ne l'est pas, réduire l'image.

use crate::rsc7::{taille_depuis_drapeaux, Ressource, VERSION_YDD, VERSION_YTD};
use crate::texture::{est_annexe, Codage, Image};
use anyhow::{bail, ensure, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

/// Au-delà de 16 Mo, FiveM signale le fichier dans sa console.
pub const SEUIL: usize = 16 << 20;
const COTE_REDUIT: usize = 2048;
/// Les petites textures servent souvent de tables de couleurs : on ne les recompresse pas.
const COTE_MIN: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Niveau {
    #[default]
    Aucun,
    /// Seulement les fichiers de plus de 16 Mo, jusqu'à repasser dessous.
    Signales,
    /// Tous les fichiers, sans réduire l'image de ceux qui tiennent dans 16 Mo.
    Tous,
    /// Comme `Tous`, avec 2048 pixels de côté au plus.
    Reduits,
}

/// Ce que l'image a subi, du moins au plus visible.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Perte {
    Aucune,
    Compression,
    Reduction,
}

pub struct Allege {
    pub octets: Vec<u8>,
    /// Mémoire graphique, avant et après.
    pub avant: usize,
    pub apres: usize,
    pub perte: Perte,
}

/// Mémoire occupée en jeu, lue dans l'en-tête seul.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Poids {
    /// Mémoire graphique (« physical ») : les textures.
    pub textures: usize,
    /// Mémoire système (« virtual ») : surtout le modèle 3D.
    pub modele: usize,
}

pub fn peser(chemin: &Path) -> Option<Poids> {
    let mut t = [0u8; 16];
    std::fs::File::open(chemin).ok()?.read_exact(&mut t).ok()?;
    let mot = |i: usize| u32::from_le_bytes(t[i..i + 4].try_into().unwrap());
    (&t[..4] == b"RSC7")
        .then(|| Poids { textures: taille_depuis_drapeaux(mot(12)), modele: taille_depuis_drapeaux(mot(8)) })
}

struct Tex {
    /// Place de la fiche dans le segment système.
    fiche: usize,
    nom: String,
    l: usize,
    h: usize,
    codage: Codage,
    niveaux: usize,
    donnees: Vec<u8>,
}

impl Tex {
    fn lire(r: &Ressource, p: u64) -> Result<Self> {
        ensure!(p >> 28 == 5, "fiche de texture mal placée");
        let (l, h) = (r.u16(p + 0x50)? as usize, r.u16(p + 0x52)? as usize);
        let niveaux = r.u8(p + 0x5D)?.max(1) as usize;
        ensure!(l > 0 && h > 0 && l <= 16384 && h <= 16384 && niveaux <= 15, "dimensions invalides");
        let Some((codage, _)) = Codage::depuis(r.u32(p + 0x58)?) else { bail!("format de texture inconnu") };
        let taille = etages(l, h, niveaux).map(|(l, h)| codage.taille(l, h)).sum();
        Ok(Self {
            fiche: (p & 0xFFF_FFFF) as usize,
            nom: r.chaine(r.u64(p + 0x28)?).unwrap_or_default().to_ascii_lowercase(),
            l,
            h,
            codage,
            niveaux,
            donnees: r.octets(r.u64(p + 0x70)?, taille)?.to_vec(),
        })
    }

    /// Images de chaque niveau, décodées.
    fn images(&self) -> Vec<Image> {
        let mut reste = &self.donnees[..];
        etages(self.l, self.h, self.niveaux)
            .map(|(l, h)| {
                let (d, suite) = reste.split_at(self.codage.taille(l, h));
                reste = suite;
                Image { largeur: l, hauteur: h, rgba: self.codage.decoder(d, l, h) }
            })
            .collect()
    }

    /// BC2 et BC3 sans transparence : le bloc de couleur est gardé tel quel en BC1.
    fn sans_alpha(&mut self) -> bool {
        let opaque = match self.codage {
            Codage::Bc2 => self.donnees.chunks_exact(16).all(|b| b[..8].iter().all(|x| *x == 255)),
            Codage::Bc3 => self.donnees.chunks_exact(16).all(|b| bc3_opaque(b[..8].try_into().unwrap())),
            _ => false,
        };
        if opaque {
            self.donnees = self.donnees.chunks_exact(16).flat_map(|b| bc1_quatre_couleurs(b[8..].try_into().unwrap())).collect();
            self.codage = Codage::Bc1;
        }
        opaque
    }

    fn compresser(&mut self) -> bool {
        let brut = matches!(self.codage, Codage::Bgra | Codage::Bgrx | Codage::Rgba);
        let table = self.l.max(self.h) < COTE_MIN || self.nom.contains("_pal");
        if !brut || table || self.l % 4 != 0 || self.h % 4 != 0 {
            return false;
        }
        let images = self.images();
        let opaque = images.iter().all(|i| i.rgba.chunks_exact(4).all(|p| p[3] == 255));
        self.codage = if opaque { Codage::Bc1 } else { Codage::Bc3 };
        self.donnees = images.iter().flat_map(|i| encoder(i, self.codage)).collect();
        true
    }

    /// Divise les deux côtés par deux.
    fn reduire(&mut self) -> bool {
        let (l, h) = (self.l / 2, self.h / 2);
        if l < 64 || h < 64 || self.nom.contains("_pal") || (self.codage.bloc().is_some() && (l % 4 != 0 || h % 4 != 0)) {
            return false;
        }
        if self.niveaux > 1 {
            self.donnees.drain(..self.codage.taille(self.l, self.h));
            self.niveaux -= 1;
        } else {
            let petite = moitie(&self.images()[0]);
            match self.codage {
                Codage::Bc1 | Codage::Bc3 => self.donnees = encoder(&petite, self.codage),
                Codage::Bgra | Codage::Bgrx | Codage::Rgba => {
                    self.codage = Codage::Rgba;
                    self.donnees = petite.rgba;
                }
                _ => return false,
            }
        }
        (self.l, self.h) = (l, h);
        true
    }
}

fn etages(l: usize, h: usize, n: usize) -> impl Iterator<Item = (usize, usize)> {
    (0..n).map(move |i| ((l >> i).max(1), (h >> i).max(1)))
}

fn bc3_opaque(b: [u8; 8]) -> bool {
    let bits = u64::from_le_bytes(b) >> 16;
    if b[0] == 255 && bits == 0 {
        return true;
    }
    let (a, z) = (b[0], b[1]);
    (0..16).all(|i| match (bits >> (i * 3) & 7, a > z) {
        (0, _) => a == 255,
        (1, _) => z == 255,
        (7, false) => true,
        (6, false) => false,
        _ => a == 255 && z == 255,
    })
}

/// En BC1, l'ordre des deux couleurs choisit entre quatre teintes et trois plus la transparence.
/// BC2 et BC3 en ont toujours quatre : on remet les couleurs dans l'ordre qui convient.
fn bc1_quatre_couleurs(b: [u8; 8]) -> [u8; 8] {
    let c0 = u16::from_le_bytes([b[0], b[1]]);
    let c1 = u16::from_le_bytes([b[2], b[3]]);
    match c0.cmp(&c1) {
        std::cmp::Ordering::Greater => b,
        // Une seule couleur : tous les indices la désignent.
        std::cmp::Ordering::Equal => [b[0], b[1], b[2], b[3], 0, 0, 0, 0],
        // Échange des bornes : 0 et 1 s'échangent, 2 et 3 aussi.
        std::cmp::Ordering::Less => {
            [b[2], b[3], b[0], b[1], b[4] ^ 0x55, b[5] ^ 0x55, b[6] ^ 0x55, b[7] ^ 0x55]
        }
    }
}

fn encoder(i: &Image, codage: Codage) -> Vec<u8> {
    let format = if codage == Codage::Bc1 { texpresso::Format::Bc1 } else { texpresso::Format::Bc3 };
    const LIGNES: usize = 32;
    i.rgba
        .par_chunks(i.largeur * 4 * LIGNES)
        .flat_map_iter(|bande| {
            let h = bande.len() / (i.largeur * 4);
            let mut s = vec![0; format.compressed_size(i.largeur, h)];
            format.compress(bande, i.largeur, h, texpresso::Params::default(), &mut s);
            s
        })
        .collect()
}

/// Moyenne de quatre pixels, pondérée par la transparence pour ne pas salir les bords.
fn moitie(i: &Image) -> Image {
    let (l, h) = ((i.largeur / 2).max(1), (i.hauteur / 2).max(1));
    // Une image d'un seul pixel de large ou de haut ne se réduit que dans l'autre sens.
    let (droite, bas) = ((i.largeur > 1) as usize * 4, (i.hauteur > 1) as usize * i.largeur * 4);
    let mut rgba = vec![0u8; l * h * 4];
    rgba.par_chunks_mut(l * 4).enumerate().for_each(|(y, ligne)| {
        for (x, p) in ligne.chunks_exact_mut(4).enumerate() {
            let a = (y * 2 * i.largeur + x * 2) * 4;
            let quatre = [a, a + droite, a + bas, a + bas + droite].map(|k| &i.rgba[k..k + 4]);
            let alpha: u32 = quatre.iter().map(|q| q[3] as u32).sum();
            for c in 0..3 {
                p[c] = if alpha == 0 {
                    (quatre.iter().map(|q| q[c] as u32).sum::<u32>() / 4) as u8
                } else {
                    ((quatre.iter().map(|q| q[c] as u32 * q[3] as u32).sum::<u32>() + alpha / 2) / alpha) as u8
                };
            }
            p[3] = ((alpha + 2) / 4) as u8;
        }
    });
    Image { largeur: l, hauteur: h, rgba }
}

/// Rangement des textures dans les pages : chaque texture tient entière dans une page.
struct Pages {
    drapeaux: u32,
    nombre: usize,
    total: usize,
    places: Vec<usize>,
}

fn ranger(tailles: &[usize], max_pages: usize) -> Option<Pages> {
    let mut ordre: Vec<usize> = (0..tailles.len()).collect();
    ordre.sort_by_key(|&i| std::cmp::Reverse(tailles[i]));
    let mut meilleur: Option<Pages> = None;
    // Pages de 16, 32, 64, 128 ou 256 unités ; le jeu limite le nombre de chaque sorte.
    for decalage in (0..16u32).rev() {
        let petite = (0x200usize << decalage) * 16;
        let mut pages: Vec<(usize, usize)> = Vec::new();
        let mut ou = vec![(0, 0); tailles.len()];
        for &i in &ordre {
            let t = tailles[i].next_multiple_of(128);
            let p = match pages.iter().position(|(taille, pris)| pris + t <= *taille) {
                Some(p) => p,
                None => {
                    pages.push((t.next_power_of_two().max(petite), 0));
                    pages.len() - 1
                }
            };
            ou[i] = (p, pages[p].1);
            pages[p].1 += t;
        }
        let mut comptes = [0u32; 5];
        let sortes: Option<Vec<usize>> = pages
            .iter()
            .map(|(t, _)| Some((t / petite).trailing_zeros() as usize).filter(|k| *k < 5))
            .collect();
        let Some(sortes) = sortes else { continue };
        sortes.iter().for_each(|k| comptes[*k] += 1);
        let limites = [127, 63, 15, 3, 1];
        if pages.len() > max_pages || comptes.iter().zip(limites).any(|(n, m)| *n > m) {
            continue;
        }
        // Les pages sont ouvertes de la plus grande à la plus petite, dans l'ordre attendu par le jeu.
        let mut debuts = Vec::new();
        let mut total = 0;
        for (t, _) in &pages {
            debuts.push(total);
            total += t;
        }
        if meilleur.as_ref().is_none_or(|m| total < m.total) {
            let drapeaux =
                decalage | comptes[0] << 17 | comptes[1] << 11 | comptes[2] << 7 | comptes[3] << 5 | comptes[4] << 4;
            debug_assert_eq!(taille_depuis_drapeaux(drapeaux), total);
            let places = ou.iter().map(|(p, d)| debuts[*p] + d).collect();
            meilleur = Some(Pages { drapeaux, nombre: pages.len(), total, places });
        }
    }
    meilleur
}

fn nombre_de_pages(d: u32) -> usize {
    (((d >> 27) & 1)
        + ((d >> 26) & 1)
        + ((d >> 25) & 1)
        + ((d >> 24) & 1)
        + ((d >> 17) & 0x7F)
        + ((d >> 11) & 0x3F)
        + ((d >> 7) & 0xF)
        + ((d >> 5) & 3)
        + ((d >> 4) & 1)) as usize
}

fn fiches(r: &Ressource) -> Result<Vec<u64>> {
    const RACINE: u64 = 0x5000_0000;
    let mut dictionnaires = Vec::new();
    match r.version {
        VERSION_YTD => dictionnaires.push(RACINE),
        VERSION_YDD => {
            for d in r.pointeurs(r.u64(RACINE + 0x30)?, r.u16(RACINE + 0x38)? as usize)? {
                let groupe = r.u64(d + 0x10)?;
                if groupe != 0 {
                    dictionnaires.extend(Some(r.u64(groupe + 8)?).filter(|p| *p != 0));
                }
            }
        }
        v => bail!("version {v} inattendue"),
    }
    let mut vues = HashSet::new();
    let mut liste = Vec::new();
    for d in dictionnaires {
        let n = r.u16(d + 0x38)? as usize;
        if n > 0 {
            liste.extend(r.pointeurs(r.u64(d + 0x30)?, n)?.into_iter().filter(|p| vues.insert(*p)));
        }
    }
    Ok(liste)
}

/// Toutes les textures d'un fichier, ou une erreur si autre chose occupe la mémoire graphique.
fn textures_connues(r: &Ressource) -> Result<Vec<Tex>> {
    let fiches = fiches(r)?;
    let mut connus = HashSet::new();
    for f in &fiches {
        ensure!(connus.insert(r.u64(f + 0x70)?), "deux textures partagent les mêmes données");
    }
    // Tout ce qui pointe vers la mémoire graphique doit être une texture connue.
    for m in r.systeme.chunks_exact(8) {
        let p = u64::from_le_bytes(m.try_into().unwrap());
        let vers_graphique = (0x6000_0000..0x6000_0000 + r.graphique.len() as u64).contains(&p);
        ensure!(!vers_graphique || connus.contains(&p), "données graphiques non reconnues");
    }
    fiches.iter().map(|f| Tex::lire(r, *f)).collect()
}

/// Vrai si `remplacer_image` saura traiter ce fichier.
pub fn verifier_modifiable(octets: &[u8]) -> Result<()> {
    let r = Ressource::lire(octets)?;
    ensure!(r.version == VERSION_YTD && !textures_connues(&r)?.is_empty(), "aucune texture à modifier");
    Ok(())
}

/// Remplace l'image principale d'un `.ytd`, à taille égale. Ses annexes ne bougent pas.
pub fn remplacer_image(octets: &[u8], f: impl FnOnce(Image) -> Result<Image>) -> Result<Vec<u8>> {
    let r = Ressource::lire(octets)?;
    ensure!(r.version == VERSION_YTD, "version {} inattendue", r.version);
    let mut textures = textures_connues(&r)?;
    let rang = textures.iter().position(|t| !est_annexe(&t.nom)).unwrap_or(0);
    let Some(t) = textures.get_mut(rang) else { bail!("aucune texture à modifier") };
    let source = Image { largeur: t.l, hauteur: t.h, rgba: t.codage.decoder(&t.donnees[..t.codage.taille(t.l, t.h)], t.l, t.h) };
    let image = f(source)?;
    ensure!((image.largeur, image.hauteur) == (t.l, t.h), "l'image a changé de taille");
    let opaque = image.rgba.chunks_exact(4).all(|p| p[3] == 255);
    t.codage = match t.codage {
        Codage::Bc1 if opaque => Codage::Bc1,
        c if c.bloc().is_some() => Codage::Bc3,
        _ => Codage::Bgra,
    };
    let mut niveaux = vec![image];
    while niveaux.len() < t.niveaux {
        niveaux.push(moitie(niveaux.last().unwrap()));
    }
    t.donnees = match t.codage {
        Codage::Bgra => niveaux.iter().flat_map(|i| i.rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]])).collect(),
        c => niveaux.iter().flat_map(|i| encoder(i, c)).collect(),
    };
    let tailles: Vec<usize> = textures.iter().map(|t| t.donnees.len()).collect();
    let drapeaux = u32::from_le_bytes(octets[12..16].try_into().unwrap());
    let Some(pages) = ranger(&tailles, nombre_de_pages(drapeaux)) else { bail!("la nouvelle image ne tient pas dans ce fichier") };
    reecrire(octets, r, &textures, &pages)
}

/// Allège un `.ytd` ou un `.ydd`. `None` : rien à gagner, le fichier d'origine convient.
///
/// Au moindre doute sur la structure, une erreur est renvoyée et l'original doit être gardé.
pub fn alleger(octets: &[u8], niveau: Niveau) -> Result<Option<Allege>> {
    let r = Ressource::lire(octets)?;
    let avant = r.graphique.len();
    if niveau == Niveau::Aucun || avant == 0 || (niveau == Niveau::Signales && avant <= SEUIL) {
        return Ok(None);
    }
    let mut textures = textures_connues(&r)?;
    let drapeaux_avant = u32::from_le_bytes(octets[12..16].try_into().unwrap());
    let max_pages = nombre_de_pages(drapeaux_avant);

    let mut perte = Perte::Aucune;
    let mut touche = false;
    for t in &mut textures {
        while niveau == Niveau::Reduits && t.l.max(t.h) > COTE_REDUIT && t.reduire() {
            (perte, touche) = (Perte::Reduction, true);
        }
        touche |= t.sans_alpha();
        if t.compresser() {
            (perte, touche) = (perte.max(Perte::Compression), true);
        }
    }
    let pages = loop {
        let tailles: Vec<usize> = textures.iter().map(|t| t.donnees.len()).collect();
        let pages = ranger(&tailles, max_pages);
        if pages.as_ref().is_some_and(|p| p.total <= SEUIL) {
            break pages;
        }
        let plus_lourde = (0..textures.len()).max_by_key(|&i| tailles[i]);
        if !plus_lourde.is_some_and(|i| textures[i].reduire()) {
            break pages;
        }
        (perte, touche) = (Perte::Reduction, true);
    };
    let Some(pages) = pages.filter(|p| touche && p.total < avant) else { return Ok(None) };
    let sortie = reecrire(octets, r, &textures, &pages)?;
    Ok(Some(Allege { octets: sortie, avant, apres: pages.total, perte }))
}

/// Recompose le fichier autour des textures rangées dans `pages`.
fn reecrire(octets: &[u8], r: Ressource, textures: &[Tex], pages: &Pages) -> Result<Vec<u8>> {
    let drapeaux_avant = u32::from_le_bytes(octets[12..16].try_into().unwrap());
    let mut systeme = r.systeme;
    let mut graphique = vec![0u8; pages.total];
    for (t, place) in textures.iter().zip(&pages.places) {
        graphique[*place..place + t.donnees.len()].copy_from_slice(&t.donnees);
        let pas = match t.codage.bloc() {
            Some(b) => t.l.div_ceil(4) * b / 4,
            None => t.codage.taille(t.l, 1),
        };
        let mut poser = |o: usize, v: &[u8]| systeme[t.fiche + o..t.fiche + o + v.len()].copy_from_slice(v);
        poser(0x50, &(t.l as u16).to_le_bytes());
        poser(0x52, &(t.h as u16).to_le_bytes());
        poser(0x56, &(pas as u16).to_le_bytes());
        poser(0x58, &t.codage.code().to_le_bytes());
        poser(0x5D, &[t.niveaux as u8]);
        poser(0x70, &(0x6000_0000u64 + *place as u64).to_le_bytes());
    }
    // Le fichier annonce aussi son nombre de pages graphiques.
    let infos = u64::from_le_bytes(systeme[8..16].try_into().unwrap());
    if infos >> 28 == 5 {
        if let Some(n) = systeme.get_mut((infos & 0xFFF_FFFF) as usize + 9) {
            *n = pages.nombre as u8;
        }
    }

    let mut sortie = octets[..12].to_vec();
    sortie.extend((pages.drapeaux | drapeaux_avant & 0xF000_0000).to_le_bytes());
    let mut z = flate2::write::DeflateEncoder::new(sortie, flate2::Compression::new(6));
    std::io::Write::write_all(&mut z, &systeme)?;
    std::io::Write::write_all(&mut z, &graphique)?;
    let sortie = z.finish()?;
    let relu = Ressource::lire(&sortie)?;
    ensure!(relu.systeme == systeme && relu.graphique == graphique, "relecture différente de l'écriture");
    Ok(sortie)
}

/// Écart entre deux versions d'un fichier : pixels différents sur les niveaux communs,
/// et fidélité de la plus grande image commune (PSNR, en décibels).
pub fn comparer(avant: &[u8], apres: &[u8]) -> Result<(usize, f64)> {
    let (a, b) = (Ressource::lire(avant)?, Ressource::lire(apres)?);
    let (fa, fb) = (fiches(&a)?, fiches(&b)?);
    ensure!(fa == fb, "fiches différentes");
    let (mut differents, mut pire) = (0, f64::INFINITY);
    for f in fa {
        let (x, y) = (Tex::lire(&a, f)?, Tex::lire(&b, f)?);
        let mut ix = x.images();
        while ix[0].largeur > y.l {
            if ix.len() > 1 {
                ix.remove(0);
            } else {
                ix[0] = moitie(&ix[0]);
            }
        }
        let iy = y.images();
        ensure!(ix.len() == iy.len() && ix[0].hauteur == iy[0].hauteur, "niveaux différents");
        for (k, (p, q)) in ix.iter().zip(&iy).enumerate() {
            differents += p.rgba.chunks_exact(4).zip(q.rgba.chunks_exact(4)).filter(|(p, q)| p != q).count();
            if k == 0 {
                // Une couleur sous un pixel transparent ne se voit pas.
                let erreur: f64 = p
                    .rgba
                    .chunks_exact(4)
                    .zip(q.rgba.chunks_exact(4))
                    .map(|(p, q)| (0..3).map(|c| (p[c] as f64 - q[c] as f64).powi(2)).sum::<f64>() * p[3] as f64 / 255.0)
                    .sum();
                let poids: f64 = p.rgba.chunks_exact(4).map(|p| p[3] as f64 / 255.0 * 3.0).sum();
                if erreur > 0.0 {
                    pire = pire.min(10.0 * (255.0 * 255.0 * poids / erreur).log10());
                }
            }
        }
    }
    Ok((differents, pire))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::texture::lire_ytd;

    /// Un `.ytd` d'une texture, rangé comme ceux des packs.
    pub fn ytd(l: usize, h: usize, codage: Codage, niveaux: usize, donnees: &[u8]) -> Vec<u8> {
        let p = ranger(&[donnees.len()], 1).unwrap();
        let mut s = vec![0u8; 8192];
        let mut poser = |o: usize, v: &[u8]| s[o..o + v.len()].copy_from_slice(v);
        poser(0x08, &0x5000_0040u64.to_le_bytes());
        poser(0x48, &[1, 1]);
        poser(0x30, &0x5000_0100u64.to_le_bytes());
        poser(0x38, &1u16.to_le_bytes());
        poser(0x100, &0x5000_0200u64.to_le_bytes());
        poser(0x228, &0x5000_0300u64.to_le_bytes());
        poser(0x250, &(l as u16).to_le_bytes());
        poser(0x252, &(h as u16).to_le_bytes());
        poser(0x258, &codage.code().to_le_bytes());
        poser(0x25D, &[niveaux as u8]);
        poser(0x270, &0x6000_0000u64.to_le_bytes());
        poser(0x300, b"essai");
        s.extend_from_slice(donnees);
        s.resize(8192 + p.total, 0);
        let mut f = b"RSC7".to_vec();
        for v in [VERSION_YTD, 0x20000, p.drapeaux | 0xD000_0000] {
            f.extend(v.to_le_bytes());
        }
        let mut z = flate2::write::DeflateEncoder::new(f, flate2::Compression::fast());
        std::io::Write::write_all(&mut z, &s).unwrap();
        z.finish().unwrap()
    }

    /// Octets reproductibles et variés.
    pub fn bruit(n: usize) -> Vec<u8> {
        let mut x = 0x9E37_79B9u32;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect()
    }

    fn total(l: usize, h: usize, n: usize, c: Codage) -> usize {
        etages(l, h, n).map(|(l, h)| c.taille(l, h)).sum()
    }

    #[test]
    fn dxt5_opaque_devient_dxt1_sans_changer_un_pixel() {
        let mut d = bruit(total(256, 512, 8, Codage::Bc3));
        for (i, b) in d.chunks_exact_mut(16).enumerate() {
            // Plusieurs façons d'écrire « opaque », et deux couleurs égales de temps en temps.
            b[0] = 255;
            b[1] = if i % 2 == 0 { 255 } else { 0 };
            if i % 2 == 1 {
                b[2..8].fill(0);
            } else {
                b[2..8].fill(0b0100_1001);
            }
            if i % 5 == 0 {
                b[10] = b[8];
                b[11] = b[9];
            }
        }
        let f = ytd(256, 512, Codage::Bc3, 8, &d);
        let a = alleger(&f, Niveau::Tous).unwrap().unwrap();
        assert_eq!((a.perte, a.apres * 2), (Perte::Aucune, a.avant));
        assert_eq!(comparer(&f, &a.octets).unwrap().0, 0);
        assert_eq!(lire_ytd(&a.octets, 4096).unwrap().format, "DXT1");
        // Sous 16 Mo, « signalés » n'y touche pas.
        assert!(alleger(&f, Niveau::Signales).unwrap().is_none());
    }

    #[test]
    fn la_transparence_est_gardee() {
        let mut d = bruit(total(256, 256, 1, Codage::Bc3));
        let f = ytd(256, 256, Codage::Bc3, 1, &d);
        assert!(alleger(&f, Niveau::Tous).unwrap().is_none());
        d = [[200, 100, 50, 255]; 512 * 512].concat();
        d[3] = 0;
        let f = ytd(512, 512, Codage::Bgra, 1, &d);
        let a = alleger(&f, Niveau::Tous).unwrap().unwrap();
        let t = lire_ytd(&a.octets, 4096).unwrap();
        assert_eq!((t.format, t.image.rgba[3], t.image.rgba[403]), ("DXT5", 0, 255));
        let p = &t.image.rgba[400..403];
        assert!(p[0].abs_diff(50) < 8 && p[1].abs_diff(100) < 8 && p[2].abs_diff(200) < 8, "{p:?}");
    }

    #[test]
    fn un_fichier_signale_repasse_sous_la_limite() {
        let d = vec![120u8; total(4096, 4096, 1, Codage::Bc7)];
        // BC7 sans niveaux ne se réduit pas : le fichier reste tel quel, et il tient.
        assert!(alleger(&ytd(4096, 4096, Codage::Bc7, 1, &d), Niveau::Signales).unwrap().is_none());
        let d = vec![120u8; total(4096, 4096, 13, Codage::Bc7)];
        let f = ytd(4096, 4096, Codage::Bc7, 13, &d);
        let a = alleger(&f, Niveau::Signales).unwrap().unwrap();
        assert_eq!((a.avant >> 20, a.apres >> 20, a.perte), (32, 8, Perte::Reduction));
        let t = lire_ytd(&a.octets, 4096).unwrap();
        assert_eq!((t.largeur, t.hauteur, t.format), (2048, 2048, "BC7"));
    }

    #[test]
    fn remplacer_une_image() {
        for (codage, attendu) in [(Codage::Bc1, "DXT1"), (Codage::Bc3, "DXT5"), (Codage::Bc7, "DXT5"), (Codage::Gris, "A8R8G8B8"), (Codage::Bgrx, "A8R8G8B8")] {
            // Trois formes, dont une bande qui finit en niveaux d'un pixel de large.
            for (l, h, n) in [(64, 64, 7), (16, 256, 9), (128, 32, 1)] {
                let f = ytd(l, h, codage, n, &vec![120u8; total(l, h, n, codage)]);
                let g = remplacer_image(&f, |mut i| {
                    i.rgba.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[200, 40, 80, 255]));
                    Ok(i)
                })
                .unwrap();
                let t = lire_ytd(&g, 4096).unwrap();
                assert_eq!((t.largeur, t.hauteur, t.format), (l, h, attendu));
                let r = Ressource::lire(&g).unwrap();
                let images = textures_connues(&r).unwrap()[0].images();
                assert_eq!(images.len(), n);
                for i in images {
                    assert!(i.rgba.chunks_exact(4).all(|p| p[0].abs_diff(200) < 8 && p[1].abs_diff(40) < 8 && p[3] == 255));
                }
            }
        }
        let f = ytd(64, 64, Codage::Bc1, 1, &vec![0u8; total(64, 64, 1, Codage::Bc1)]);
        // De la transparence apparaît : le format change pour la garder.
        let g = remplacer_image(&f, |mut i| { i.rgba[3] = 0; Ok(i) }).unwrap();
        assert_eq!(lire_ytd(&g, 64).unwrap().format, "DXT5");
        assert!(remplacer_image(&f, |i| Ok(moitie(&i))).is_err());
    }

    #[test]
    fn rangement_des_pages() {
        for t in [vec![11 << 20, 11 << 20], vec![5 << 20, 100, 3000, 70_000], vec![8], vec![43 << 20], vec![1 << 20, 32, 16]] {
            let p = ranger(&t, 4).unwrap();
            assert_eq!(taille_depuis_drapeaux(p.drapeaux), p.total);
            assert_eq!(nombre_de_pages(p.drapeaux), p.nombre);
            let mut z: Vec<_> = p.places.iter().zip(&t).map(|(a, n)| (*a, a + n)).collect();
            z.sort_unstable();
            assert!(z.windows(2).all(|w| w[0].1 <= w[1].0) && z.last().unwrap().1 <= p.total);
        }
        assert_eq!(ranger(&[11 << 20, 11 << 20], 2).unwrap().total, 32 << 20);
    }

    #[test]
    fn un_fichier_douteux_est_refuse() {
        let d = bruit(total(256, 256, 1, Codage::Bgra));
        let f = ytd(256, 256, Codage::Bgra, 1, &d);
        // Un pointeur graphique qu'aucune texture n'explique.
        let f = crate::rsc7::modifier(&f, |s, _| {
            s[0x800..0x808].copy_from_slice(&0x6000_0100u64.to_le_bytes());
            Ok(())
        })
        .unwrap();
        assert!(alleger(&f, Niveau::Tous).is_err());
        assert!(alleger(b"RSC7", Niveau::Tous).is_err());
    }
}
