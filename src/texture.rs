//! Dictionnaires de textures (`.ytd`, et textures incluses dans les `.ydd`).

use crate::rsc7::{lire_fichier, Ressource, VERSION_YTD};
use anyhow::{bail, ensure, Result};
use std::path::Path;

/// Image RGBA 8 bits.
#[derive(Clone, Default)]
pub struct Image {
    pub largeur: usize,
    pub hauteur: usize,
    pub rgba: Vec<u8>,
}

pub struct Texture {
    pub nom: String,
    pub largeur: usize,
    pub hauteur: usize,
    pub format: &'static str,
    pub image: Image,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Codage {
    Bc1,
    Bc2,
    Bc3,
    Bc4,
    Bc5,
    Bc7,
    Bgra,
    Bgrx,
    Rgba,
    Bgra5551,
    Gris,
    Alpha,
}

impl Codage {
    pub(crate) fn depuis(code: u32) -> Option<(Self, &'static str)> {
        Some(match code {
            0x3154_5844 => (Self::Bc1, "DXT1"),
            0x3354_5844 => (Self::Bc2, "DXT3"),
            0x3554_5844 => (Self::Bc3, "DXT5"),
            0x3149_5441 => (Self::Bc4, "ATI1"),
            0x3249_5441 => (Self::Bc5, "ATI2"),
            0x2037_4342 => (Self::Bc7, "BC7"),
            21 => (Self::Bgra, "A8R8G8B8"),
            22 => (Self::Bgrx, "X8R8G8B8"),
            32 => (Self::Rgba, "A8B8G8R8"),
            25 => (Self::Bgra5551, "A1R5G5B5"),
            50 => (Self::Gris, "L8"),
            28 => (Self::Alpha, "A8"),
            _ => return None,
        })
    }

    pub(crate) fn code(self) -> u32 {
        match self {
            Self::Bc1 => 0x3154_5844,
            Self::Bc2 => 0x3354_5844,
            Self::Bc3 => 0x3554_5844,
            Self::Bc4 => 0x3149_5441,
            Self::Bc5 => 0x3249_5441,
            Self::Bc7 => 0x2037_4342,
            Self::Bgra => 21,
            Self::Bgrx => 22,
            Self::Rgba => 32,
            Self::Bgra5551 => 25,
            Self::Gris => 50,
            Self::Alpha => 28,
        }
    }

    pub(crate) fn bloc(self) -> Option<usize> {
        match self {
            Self::Bc1 | Self::Bc4 => Some(8),
            Self::Bc2 | Self::Bc3 | Self::Bc5 | Self::Bc7 => Some(16),
            _ => None,
        }
    }

    pub(crate) fn taille(self, l: usize, h: usize) -> usize {
        match self.bloc() {
            Some(b) => l.div_ceil(4) * h.div_ceil(4) * b,
            None => {
                l * h
                    * match self {
                        Self::Gris | Self::Alpha => 1,
                        Self::Bgra5551 => 2,
                        _ => 4,
                    }
            }
        }
    }

    pub(crate) fn decoder(self, d: &[u8], l: usize, h: usize) -> Vec<u8> {
        let mut s = vec![255u8; l * h * 4];
        if let Some(taille) = self.bloc() {
            for (i, bloc) in d.chunks_exact(taille).enumerate() {
                let (bx, by) = (i % l.div_ceil(4) * 4, i / l.div_ceil(4) * 4);
                let mut px = [255u8; 64];
                match self {
                    Self::Bc1 => bcdec_rs::bc1(bloc, &mut px, 16),
                    Self::Bc2 => bcdec_rs::bc2(bloc, &mut px, 16),
                    Self::Bc3 => bcdec_rs::bc3(bloc, &mut px, 16),
                    Self::Bc7 => bcdec_rs::bc7(bloc, &mut px, 16),
                    Self::Bc4 => {
                        let mut r = [0u8; 16];
                        bcdec_rs::bc4(bloc, &mut r, 4, false);
                        for (p, v) in px.chunks_exact_mut(4).zip(r) {
                            p[..3].fill(v);
                        }
                    }
                    _ => {
                        let mut rg = [0u8; 32];
                        bcdec_rs::bc5(bloc, &mut rg, 8, false);
                        for (p, v) in px.chunks_exact_mut(4).zip(rg.chunks_exact(2)) {
                            p[0] = v[0];
                            p[1] = v[1];
                        }
                    }
                }
                let n = 4.min(l - bx) * 4;
                for y in 0..4.min(h - by) {
                    let c = ((by + y) * l + bx) * 4;
                    s[c..c + n].copy_from_slice(&px[y * 16..y * 16 + n]);
                }
            }
            return s;
        }
        for (i, p) in s.chunks_exact_mut(4).enumerate() {
            match self {
                Self::Gris => p[..3].fill(d[i]),
                Self::Alpha => p[3] = d[i],
                Self::Rgba => p.copy_from_slice(&d[i * 4..i * 4 + 4]),
                Self::Bgra5551 => {
                    let v = u16::from_le_bytes([d[i * 2], d[i * 2 + 1]]);
                    for (c, dec) in [(0, 10), (1, 5), (2, 0)] {
                        let x = ((v >> dec) & 31) as u8;
                        p[c] = (x << 3) | (x >> 2);
                    }
                    p[3] = if v >> 15 == 1 { 255 } else { 0 };
                }
                _ => {
                    let c = &d[i * 4..i * 4 + 4];
                    *<&mut [u8; 4]>::try_from(p).unwrap() =
                        [c[2], c[1], c[0], if self == Self::Bgrx { 255 } else { c[3] }];
                }
            }
        }
        s
    }
}

/// Lit une texture en prenant le premier niveau dont le grand côté tient dans `cote_max`.
fn lire_texture(r: &Ressource, p: u64, cote_max: usize) -> Result<Texture> {
    let nom = r.chaine(r.u64(p + 0x28)?).unwrap_or_default();
    let largeur = r.u16(p + 0x50)? as usize;
    let hauteur = r.u16(p + 0x52)? as usize;
    let code = r.u32(p + 0x58)?;
    let niveaux = r.u8(p + 0x5D)?.max(1);
    let mut donnees = r.u64(p + 0x70)?;
    ensure!(
        (1..=16384).contains(&largeur) && (1..=16384).contains(&hauteur),
        "dimensions invalides ({largeur} x {hauteur})"
    );
    let Some((codage, format)) = Codage::depuis(code) else {
        bail!("format de texture inconnu ({code:#x})");
    };
    let (mut l, mut h) = (largeur, hauteur);
    for _ in 1..niveaux {
        if l.max(h) <= cote_max {
            break;
        }
        donnees += codage.taille(l, h) as u64;
        l = (l / 2).max(1);
        h = (h / 2).max(1);
    }
    let brut = r.octets(donnees, codage.taille(l, h))?;
    Ok(Texture {
        nom,
        largeur,
        hauteur,
        format,
        image: Image { largeur: l, hauteur: h, rgba: codage.decoder(brut, l, h) },
    })
}

/// Lit un dictionnaire de textures placé à `p`.
pub fn lire_dictionnaire(r: &Ressource, p: u64, cote_max: usize) -> Result<Vec<Result<Texture>>> {
    let nombre = r.u16(p + 0x38)? as usize;
    if nombre == 0 {
        return Ok(Vec::new());
    }
    Ok(r.pointeurs(r.u64(p + 0x30)?, nombre)?
        .into_iter()
        .map(|t| lire_texture(r, t, cote_max))
        .collect())
}

/// Relief (_n) et brillance (_s), qui accompagnent parfois l'image.
pub(crate) fn est_annexe(nom: &str) -> bool {
    let nom = nom.to_ascii_lowercase();
    ["_n", "_s", " s"].iter().any(|f| nom.ends_with(f))
}

/// Ouvre un `.ytd` et renvoie sa première texture lisible.
pub fn ouvrir_ytd(chemin: &Path, cote_max: usize) -> Result<Texture> {
    lire_ytd(&lire_fichier(chemin)?, cote_max)
}

pub fn lire_ytd(octets: &[u8], cote_max: usize) -> Result<Texture> {
    let r = Ressource::lire(octets)?;
    ensure!(r.version == VERSION_YTD, "version {} inattendue (attendu {VERSION_YTD})", r.version);
    let (mut secours, mut derniere) = (None, None);
    for t in lire_dictionnaire(&r, 0x5000_0000, cote_max)? {
        match t {
            Ok(t) if !est_annexe(&t.nom) => return Ok(t),
            Ok(t) => secours = secours.or(Some(t)),
            Err(e) => derniere = Some(e),
        }
    }
    match (secours, derniere) {
        (Some(t), _) => Ok(t),
        (_, Some(e)) => Err(e),
        _ => bail!("aucune texture dans le fichier"),
    }
}
