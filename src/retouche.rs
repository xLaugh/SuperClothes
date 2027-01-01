//! Retouches d'apparence : couleurs, image remplacée, variantes ajoutées ou retirées.
//!
//! Rien n'est écrit dans les packs. Les réglages vont dans `superclothes-retouches.json`,
//! les images dans le dossier voisin, et l'export applique le tout sur ses copies.

use crate::allegement::remplacer_image;
use crate::catalogue::Vetement;
use crate::choix;
use crate::texture::{lire_ytd, Image};
use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

/// Le jeu désigne une texture par une lettre.
pub const MAX_TEXTURES: usize = 26;

/// Limite le changement aux pixels proches d'une couleur.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Cible {
    pub couleur: [u8; 3],
    /// De 0 (couleur exacte) à 100.
    pub marge: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Couleurs {
    /// En degrés.
    pub teinte: f32,
    /// De -100 à 100, comme les deux suivants.
    pub saturation: f32,
    pub luminosite: f32,
    pub contraste: f32,
    /// Recolore en gardant les ombres et les plis.
    pub recolorer: Option<[u8; 3]>,
    pub cible: Option<Cible>,
}

fn clarte(c: [f32; 3]) -> f32 {
    c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114
}

impl Couleurs {
    pub fn neutres(&self) -> bool {
        Self { cible: None, ..*self } == Self::default()
    }

    /// Part du changement à appliquer à ce pixel. L'ombre compte moins que la teinte,
    /// pour qu'un pli du tissu suive le reste.
    fn poids(&self, c: [f32; 3]) -> f32 {
        let Some(k) = self.cible else { return 1.0 };
        let v = k.couleur.map(|x| x as f32 / 255.0);
        let (yc, yv) = (clarte(c), clarte(v));
        let ecart = |i: usize| (c[i] - yc) - (v[i] - yv);
        let d = ((yc - yv).powi(2) * 0.3 + (0..3).map(|i| ecart(i).powi(2)).sum::<f32>()).sqrt();
        let marge = k.marge / 100.0 * 0.8 + 0.01;
        ((marge * 1.35 - d) / (marge * 0.35)).clamp(0.0, 1.0)
    }

    pub fn appliquer(&self, i: &mut Image) {
        if self.neutres() {
            return;
        }
        let lire = |p: &[u8]| [0, 1, 2].map(|k| p[k] as f32 / 255.0);
        // La couleur choisie tombe sur la clarté moyenne de ce que l'on recolore.
        let moyenne = self.recolorer.map_or(1.0, |_| {
            let (somme, n) = i
                .rgba
                .par_chunks_exact(4)
                .map(|p| {
                    let c = lire(p);
                    // Le noir ou le blanc pur autour du patron n'est pas du tissu : il fausserait la moyenne.
                    let fond = p[..3].iter().all(|v| *v <= 4) || p[..3].iter().all(|v| *v >= 251);
                    let w = if fond { 0.0 } else { self.poids(c) as f64 * p[3] as f64 };
                    (clarte(c) as f64 * w, w)
                })
                .reduce(|| (0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            if n > 0.0 { ((somme / n) as f32).max(0.04) } else { 1.0 }
        });
        let (s, c) = (-self.teinte).to_radians().sin_cos();
        // Rotation de teinte à clarté constante.
        let m = [
            [0.299 + 0.701 * c + 0.168 * s, 0.587 - 0.587 * c + 0.330 * s, 0.114 - 0.114 * c - 0.497 * s],
            [0.299 - 0.299 * c - 0.328 * s, 0.587 + 0.413 * c + 0.035 * s, 0.114 - 0.114 * c + 0.292 * s],
            [0.299 - 0.300 * c + 1.250 * s, 0.587 - 0.588 * c - 1.050 * s, 0.114 + 0.886 * c - 0.203 * s],
        ];
        let sature = if self.saturation > 0.0 { 1.0 + self.saturation / 50.0 } else { 1.0 + self.saturation / 100.0 };
        let contraste = if self.contraste > 0.0 { 1.0 + self.contraste / 50.0 } else { 1.0 + self.contraste / 100.0 };
        let lum = self.luminosite / 100.0;
        i.rgba.par_chunks_exact_mut(4).for_each(|p| {
            let avant = lire(p);
            let w = self.poids(avant);
            if w == 0.0 {
                return;
            }
            let mut x = avant;
            if let Some(k) = self.recolorer {
                let mut f = clarte(x) / moyenne;
                if f > 1.0 {
                    // Les zones claires s'éclaircissent de moins en moins, sans changer de teinte.
                    let reste = (255.0 / k.into_iter().max().unwrap().max(1) as f32 - 1.0).min(0.6);
                    f = if reste > 0.0 { 1.0 + reste * (1.0 - (-(f - 1.0) / reste).exp()) } else { 1.0 };
                }
                x = k.map(|k| (k as f32 / 255.0 * f).min(1.0));
            }
            if self.teinte != 0.0 {
                x = m.map(|l| (l[0] * x[0] + l[1] * x[1] + l[2] * x[2]).clamp(0.0, 1.0));
            }
            let y = clarte(x);
            x = x.map(|v| ((y + (v - y) * sature - 0.5) * contraste + 0.5).clamp(0.0, 1.0));
            x = x.map(|v| if lum > 0.0 { v + (1.0 - v) * lum } else { v * (1.0 + lum) });
            for k in 0..3 {
                p[k] = ((avant[k] + (x[k] - avant[k]) * w) * 255.0 + 0.5) as u8;
            }
        });
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Retouche {
    /// Lettre de la texture du pack dont on part (0 = a).
    pub base: u8,
    /// Image qui remplace celle du pack, dans le dossier des retouches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default)]
    pub couleurs: Couleurs,
    /// Variante du pack dont on ne veut pas à l'export.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retiree: bool,
    /// Change à chaque modification, pour savoir quel aperçu refaire.
    #[serde(skip)]
    pub version: u64,
    /// Change quand l'image seule est à relire.
    #[serde(skip)]
    pub revision: u64,
}

impl Retouche {
    /// Change-t-elle quelque chose à l'image de la texture `index` du pack ?
    fn visible(&self, index: u8) -> bool {
        self.base != index || self.image.is_some() || self.couleurs != Couleurs::default()
    }

    /// Image de départ : celle de l'utilisateur, ramenée à la taille de celle du pack.
    pub fn depart(&self, dossier: &Path, source: Image) -> Result<Image> {
        let Some(nom) = &self.image else { return Ok(source) };
        let i = lire_image(&dossier.join(nom))?;
        let (l, h) = (source.largeur as u32, source.hauteur as u32);
        let i = if i.dimensions() == (l, h) { i } else { image::imageops::resize(&i, l, h, image::imageops::FilterType::CatmullRom) };
        Ok(Image { rgba: i.into_raw(), ..source })
    }

    /// Le fichier `.ytd` du pack, une fois retouché.
    pub fn appliquer(&self, dossier: &Path, ytd: &[u8]) -> Result<Vec<u8>> {
        if self.image.is_none() && self.couleurs.neutres() {
            return Ok(ytd.to_vec());
        }
        remplacer_image(ytd, |source| {
            let mut i = self.depart(dossier, source)?;
            self.couleurs.appliquer(&mut i);
            Ok(i)
        })
    }
}

pub fn lire_image(chemin: &Path) -> Result<image::RgbaImage> {
    let nom = || chemin.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let octets = std::fs::read(chemin).with_context(|| format!("image {} introuvable", nom()))?;
    Ok(image::load_from_memory(&octets).with_context(|| format!("{} n'est pas une image lisible", nom()))?.into_rgba8())
}

/// Une texture à montrer ou à exporter : celle du pack, retouchée ou non, ou une variante.
#[derive(Clone, PartialEq, Debug)]
pub struct Entree {
    pub index: u8,
    /// Rang, dans le vêtement, de la texture du pack dont elle part.
    pub base: usize,
    pub variante: bool,
    pub retiree: bool,
    pub retouche: Option<Retouche>,
}

/// Ce qui part à l'export. Retirer une variante décale les lettres suivantes ; avec `combler`,
/// sa lettre reste et reçoit l'image de la première variante gardée.
pub fn exportees(liste: Vec<Entree>, combler: bool) -> Vec<Entree> {
    let Some(premiere) = liste.iter().find(|e| !e.retiree).cloned() else { return Vec::new() };
    liste
        .into_iter()
        .filter(|e| combler || !e.retiree)
        .map(|e| if e.retiree { Entree { index: e.index, ..premiere.clone() } } else { e })
        .collect()
}

pub type ParTexture = BTreeMap<u8, Retouche>;

#[derive(Serialize, Deserialize)]
struct Fichier {
    version: u32,
    retouches: BTreeMap<String, ParTexture>,
}

#[derive(Clone, Default)]
pub struct Retouches {
    chemin: PathBuf,
    pub dossier: PathBuf,
    table: BTreeMap<String, ParTexture>,
    pub avertissement: Option<String>,
}

fn numero() -> u64 {
    static SUIVANT: AtomicU64 = AtomicU64::new(1);
    SUIVANT.fetch_add(1, Ordering::Relaxed)
}

impl Retouches {
    pub fn charger(racine: &Path) -> Self {
        let choix = choix::emplacement(racine);
        let nom = choix.file_name().unwrap().to_string_lossy().replacen("choix", "retouches", 1);
        let chemin = choix.with_file_name(nom);
        let mut r = Self { dossier: chemin.with_extension(""), chemin, ..Default::default() };
        let Ok(texte) = std::fs::read_to_string(&r.chemin) else { return r };
        match serde_json::from_str::<Fichier>(&texte) {
            Ok(f) => f.retouches.into_iter().for_each(|(cle, t)| r.fixer(&cle, Some(t))),
            Err(e) => {
                let secours = r.chemin.with_extension("illisible.json");
                let _ = std::fs::rename(&r.chemin, &secours);
                r.avertissement =
                    Some(format!("Retouches précédentes illisibles ({e}). Ancien fichier mis de côté : {}", secours.display()));
            }
        }
        r
    }

    pub fn enregistrer(&self) -> Result<()> {
        if self.table.is_empty() && !self.chemin.exists() {
            return Ok(());
        }
        let f = Fichier { version: 1, retouches: self.table.clone() };
        let provisoire = self.chemin.with_extension("json.tmp");
        std::fs::write(&provisoire, serde_json::to_string_pretty(&f)?)
            .and_then(|_| std::fs::rename(&provisoire, &self.chemin))
            .with_context(|| format!("impossible d'enregistrer {}", self.chemin.display()))
    }

    pub fn est_modifie(&self, cle: &str) -> bool {
        self.table.contains_key(cle)
    }

    pub fn a_variantes(&self, v: &Vetement) -> bool {
        self.table.contains_key(&v.cle) && self.liste(v).iter().any(|e| e.variante)
    }

    pub fn a_retirees(&self, v: &Vetement) -> bool {
        self.table.contains_key(&v.cle) && self.liste(v).iter().any(|e| e.retiree)
    }

    pub fn table(&self, cle: &str) -> Option<&ParTexture> {
        self.table.get(cle)
    }

    /// Remplace toutes les retouches d'un vêtement, par exemple pour annuler.
    pub fn fixer(&mut self, cle: &str, t: Option<ParTexture>) {
        match t.filter(|t| !t.is_empty()) {
            Some(mut t) => {
                t.values_mut().for_each(|r| (r.version, r.revision) = (numero(), numero()));
                self.table.insert(cle.into(), t);
            }
            None => drop(self.table.remove(cle)),
        }
    }

    /// Enregistre la retouche d'une texture. Une retouche sans effet disparaît, sauf pour une variante.
    pub fn poser(&mut self, cle: &str, index: u8, mut r: Retouche) {
        let t = self.table.entry(cle.into()).or_default();
        let avant = t.get(&index);
        r.revision = match avant {
            Some(a) if a.image == r.image => a.revision,
            _ => numero(),
        };
        r.version = numero();
        // Changer une couleur ne remet pas une variante retirée, et sa copie n'est pas retirée.
        r.retiree = avant.is_some_and(|a| a.retiree);
        if !r.visible(index) && !r.retiree {
            t.remove(&index);
        } else {
            t.insert(index, r);
        }
        if t.is_empty() {
            self.table.remove(cle);
        }
    }

    /// Oublie les changements d'image ; une variante ajoutée disparaît.
    pub fn retirer(&mut self, cle: &str, index: u8) {
        let t = self.table.get(cle).cloned().map(|mut t| {
            if t.remove(&index).is_some_and(|r| r.retiree) {
                t.insert(index, Retouche { base: index, retiree: true, ..Default::default() });
            }
            t
        });
        self.fixer(cle, t);
    }

    /// Retire une variante du pack, ou la remet. Ses couleurs sont gardées.
    pub fn ecarter(&mut self, cle: &str, index: u8, retiree: bool) {
        let t = self.table.entry(cle.into()).or_default();
        let r = t.entry(index).or_insert(Retouche { base: index, ..Default::default() });
        r.retiree = retiree;
        if !r.visible(index) && !retiree {
            t.remove(&index);
        }
        if t.is_empty() {
            self.table.remove(cle);
        }
    }

    /// Redemande la lecture d'une image modifiée sur le disque.
    pub fn relire(&mut self, cle: &str, index: u8) {
        if let Some(r) = self.table.get_mut(cle).and_then(|t| t.get_mut(&index)) {
            (r.version, r.revision) = (numero(), numero());
        }
    }

    /// Textures du vêtement dans l'ordre du jeu : celles du pack, puis les variantes.
    pub fn liste(&self, v: &Vetement) -> Vec<Entree> {
        let table = self.table.get(&v.cle);
        let mut l: Vec<Entree> = v
            .textures
            .iter()
            .enumerate()
            .map(|(base, t)| {
                let r = table.and_then(|x| x.get(&t.index));
                Entree {
                    index: t.index,
                    base,
                    variante: false,
                    retiree: r.is_some_and(|r| r.retiree) && !v.est_image(),
                    retouche: r.filter(|r| r.visible(t.index)).cloned(),
                }
            })
            .collect();
        for (index, r) in table.into_iter().flatten().filter(|(i, _)| v.textures.iter().all(|t| t.index != **i)) {
            if let Some(base) = v.textures.iter().position(|t| t.index == r.base) {
                l.push(Entree { index: *index, base, variante: true, retiree: false, retouche: Some(r.clone()) });
            }
        }
        l
    }

    /// Écrit l'image d'une texture en PNG, pour la retoucher ailleurs. Aucun fichier n'est écrasé.
    pub fn sortir_image(&self, v: &Vetement, e: &Entree) -> Result<String> {
        let t = lire_ytd(&crate::rsc7::lire_fichier(&v.textures[e.base].chemin)?, usize::MAX)?.image;
        let i = image::RgbaImage::from_raw(t.largeur as u32, t.hauteur as u32, t.rgba).context("image incomplète")?;
        self.ecrire_image(v, e.index, &i)
    }

    pub fn ecrire_image(&self, v: &Vetement, index: u8, i: &image::RgbaImage) -> Result<String> {
        ensure!(index < MAX_TEXTURES as u8, "trop de textures");
        std::fs::create_dir_all(&self.dossier).with_context(|| self.dossier.display().to_string())?;
        // L'empreinte distingue deux packs qui utilisent les mêmes noms.
        let debut = format!("{}_{}_{:08x}", v.titre().replace(' ', "_"), (b'a' + index) as char, crate::rsc7::joaat(&v.cle));
        let nom = (1..)
            .map(|n| if n == 1 { format!("{debut}.png") } else { format!("{debut}_{n}.png") })
            .find(|n| !self.dossier.join(n).exists())
            .unwrap();
        i.save(self.dossier.join(&nom)).with_context(|| format!("impossible d'écrire {nom}"))?;
        Ok(nom)
    }

    pub fn date_image(&self, r: &Retouche) -> Option<SystemTime> {
        std::fs::metadata(self.dossier.join(r.image.as_ref()?)).ok()?.modified().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apres(c: Couleurs, px: [u8; 4]) -> [u8; 4] {
        let mut i = Image { largeur: 2, hauteur: 1, rgba: [px, px].concat() };
        c.appliquer(&mut i);
        i.rgba[..4].try_into().unwrap()
    }

    fn proche(a: [u8; 4], b: [u8; 4]) {
        assert!(a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3), "{a:?} au lieu de {b:?}");
    }

    #[test]
    fn couleurs() {
        let n = Couleurs::default();
        proche(apres(Couleurs { saturation: -100.0, ..n }, [200, 0, 0, 90]), [60, 60, 60, 90]);
        proche(apres(Couleurs { luminosite: -100.0, ..n }, [200, 10, 40, 255]), [0, 0, 0, 255]);
        proche(apres(Couleurs { luminosite: 100.0, ..n }, [200, 10, 40, 255]), [255, 255, 255, 255]);
        proche(apres(Couleurs { teinte: 360.0, ..n }, [200, 90, 40, 255]), [200, 90, 40, 255]);
        let vert = apres(Couleurs { teinte: 120.0, ..n }, [160, 60, 60, 255]);
        assert!(vert[1] > vert[0] && vert[1] > vert[2], "{vert:?}");
        // Un vêtement noir prend la couleur demandée.
        proche(apres(Couleurs { recolorer: Some([180, 20, 30]), ..n }, [25, 25, 25, 255]), [180, 20, 30, 255]);
    }

    #[test]
    fn recolorer_ignore_le_fond_et_garde_la_teinte() {
        // Un patron sombre à moitié, avec une étiquette blanche, entouré de beaucoup de noir.
        for fond in [0u8, 255] {
            let mut rgba = [fond, fond, fond, 255].repeat(900);
            rgba.extend([170, 30, 35, 255].repeat(60));
            rgba.extend([235, 235, 235, 255].repeat(4));
            let mut i = Image { largeur: 1, hauteur: 964, rgba, ..Default::default() };
            Couleurs { recolorer: Some([30, 160, 60]), ..Default::default() }.appliquer(&mut i);
            proche(i.rgba[900 * 4..][..4].try_into().unwrap(), [26, 138, 52, 255]);
            let clair = &i.rgba[960 * 4..][..3];
            assert!(clair[1] > 200 && clair[0] < 60 && clair[2] < 110, "{clair:?}");
        }
    }

    #[test]
    fn une_seule_couleur_change() {
        let c = Couleurs {
            recolorer: Some([0, 0, 200]),
            cible: Some(Cible { couleur: [200, 20, 20], marge: 25.0 }),
            ..Default::default()
        };
        let mut i = Image { largeur: 3, hauteur: 1, rgba: vec![200, 20, 20, 255, 150, 15, 15, 255, 230, 230, 230, 255] };
        c.appliquer(&mut i);
        assert!(i.rgba[2] > 150 && i.rgba[0] < 40, "{:?}", i.rgba);
        assert!(i.rgba[6] > 100 && i.rgba[4] < 40, "le pli suit : {:?}", i.rgba);
        assert_eq!(&i.rgba[8..], [230, 230, 230, 255]);
    }
}
