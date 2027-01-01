//! Modèles 3D (`.ydd`, dictionnaires de « drawables »).

use crate::rsc7::{joaat, lire_fichier, Ressource, VERSION_YDD};
use crate::texture::{self, Image};
use anyhow::{bail, ensure, Result};
use std::path::Path;

/// Fichier valide mais vide : le vêtement ne montre rien, en jeu comme ici.
pub const SANS_GEOMETRIE: &str = "modèle sans géométrie";

#[derive(Default)]
pub struct Maillage {
    pub positions: Vec<[f32; 3]>,
    pub normales: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Texture incluse dans le modèle ; sinon c'est celle du `.ytd`.
    pub texture_incluse: Option<usize>,
    /// Vrai si la matière se sert de la transparence de la texture.
    pub transparent: bool,
}

pub struct Modele {
    pub maillages: Vec<Maillage>,
    pub textures: Vec<(String, Image)>,
    pub empreintes: Vec<u32>,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Modele {
    pub fn triangles(&self) -> usize {
        self.maillages.iter().map(|m| m.indices.len() / 3).sum()
    }
}

struct Matiere {
    diffuse: Option<String>,
    transparent: bool,
}

const TAILLES: [usize; 16] = [0, 4, 4, 8, 0, 8, 12, 16, 4, 4, 4, 0, 0, 0, 0, 0];

fn demi(v: u16) -> f32 {
    let signe = if v >> 15 == 1 { -1.0 } else { 1.0 };
    let (e, m) = (((v >> 10) & 31) as i32, (v & 1023) as f32 / 1024.0);
    signe
        * match e {
            0 => m * 2f32.powi(-14),
            31 => 0.0,
            _ => (1.0 + m) * 2f32.powi(e - 15),
        }
}

fn f32_a(o: &[u8], i: usize) -> f32 {
    let v = f32::from_le_bytes(o[i..i + 4].try_into().unwrap());
    if v.is_finite() { v } else { 0.0 }
}

pub fn ouvrir_ydd(chemin: &Path, cote_max: usize) -> Result<Modele> {
    lire_ydd(&lire_fichier(chemin)?, cote_max)
}

pub fn lire_ydd(octets: &[u8], cote_max: usize) -> Result<Modele> {
    let r = Ressource::lire(octets)?;
    ensure!(r.version == VERSION_YDD, "version {} inattendue (attendu {VERSION_YDD})", r.version);
    lire(&r, cote_max)
}

fn lire(r: &Ressource, cote_max: usize) -> Result<Modele> {
    const RACINE: u64 = 0x5000_0000;
    let nb_empreintes = r.u16(RACINE + 0x28)? as usize;
    let empreintes = match nb_empreintes {
        0 => Vec::new(),
        n => r
            .octets(r.u64(RACINE + 0x20)?, n * 4)?
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect(),
    };
    let nombre = r.u16(RACINE + 0x38)? as usize;
    ensure!(nombre > 0, "aucun modèle dans le fichier");
    let mut m = Modele {
        maillages: Vec::new(),
        textures: Vec::new(),
        empreintes,
        min: [f32::MAX; 3],
        max: [f32::MIN; 3],
    };
    for d in r.pointeurs(r.u64(RACINE + 0x30)?, nombre)? {
        lire_drawable(r, d, cote_max, &mut m)?;
    }
    for p in m.maillages.iter().flat_map(|g| &g.positions) {
        for i in 0..3 {
            m.min[i] = m.min[i].min(p[i]);
            m.max[i] = m.max[i].max(p[i]);
        }
    }
    ensure!(m.triangles() > 0, "modèle sans triangle");
    Ok(m)
}

fn lire_drawable(r: &Ressource, d: u64, cote_max: usize, m: &mut Modele) -> Result<()> {
    let base_textures = m.textures.len();
    let groupe = r.u64(d + 0x10)?;
    let mut matieres = Vec::new();
    if groupe != 0 {
        let dictionnaire = r.u64(groupe + 0x08)?;
        if dictionnaire != 0 {
            for t in texture::lire_dictionnaire(r, dictionnaire, cote_max)?.into_iter().flatten() {
                m.textures.push((t.nom.to_ascii_lowercase(), t.image));
            }
        }
        let nombre = r.u16(groupe + 0x18)? as usize;
        if nombre > 0 {
            for s in r.pointeurs(r.u64(groupe + 0x10)?, nombre)? {
                matieres.push(lire_matiere(r, s)?);
            }
        }
    }

    // Niveau de détail le plus fin disponible.
    let mut liste = 0;
    for decalage in [0x50, 0x58, 0x60, 0x68] {
        liste = r.u64(d + decalage)?;
        if liste != 0 {
            break;
        }
    }
    ensure!(liste != 0, SANS_GEOMETRIE);
    let nombre = r.u16(liste + 8)? as usize;
    for modele in r.pointeurs(r.u64(liste)?, nombre)? {
        let nb = r.u16(modele + 0x10)? as usize;
        let geometries = r.pointeurs(r.u64(modele + 0x08)?, nb)?;
        let correspondance = r.u64(modele + 0x20)?;
        for (i, g) in geometries.into_iter().enumerate() {
            let matiere = match correspondance {
                0 => 0,
                p => r.u16(p + i as u64 * 2)? as usize,
            };
            let mut maille = lire_geometrie(r, g)?;
            if let Some(mat) = matieres.get(matiere) {
                maille.transparent = mat.transparent;
                maille.texture_incluse = mat.diffuse.as_ref().and_then(|nom| {
                    m.textures[base_textures..]
                        .iter()
                        .position(|(n, _)| n == nom)
                        .map(|i| i + base_textures)
                });
            }
            m.maillages.push(maille);
        }
    }
    Ok(())
}

fn lire_matiere(r: &Ressource, s: u64) -> Result<Matiere> {
    let parametres = r.u64(s)?;
    let nombre = r.u8(s + 0x10)? as usize;
    let seau = r.u8(s + 0x11)?;
    let mut mat = Matiere { diffuse: None, transparent: seau != 0 };
    if parametres == 0 || nombre == 0 {
        return Ok(mat);
    }
    // Les empreintes des noms suivent les paramètres et leurs vecteurs.
    let mut decalage = nombre as u64 * 16;
    for i in 0..nombre as u64 {
        decalage += r.u8(parametres + i * 16)? as u64 * 16;
    }
    let attendu = joaat("DiffuseSampler");
    for i in 0..nombre as u64 {
        if r.u32(parametres + decalage + i * 4)? == attendu {
            let t = r.u64(parametres + i * 16 + 8)?;
            if t != 0 && r.u8(parametres + i * 16)? == 0 {
                mat.diffuse = r.chaine(r.u64(t + 0x28)?).ok().map(|n| n.to_ascii_lowercase());
            }
        }
    }
    Ok(mat)
}

fn lire_geometrie(r: &Ressource, g: u64) -> Result<Maillage> {
    let vb = r.u64(g + 0x18)?;
    let ib = r.u64(g + 0x38)?;
    let pas = r.u16(vb + 0x08)? as usize;
    let nombre = r.u32(vb + 0x18)? as usize;
    let declaration = r.u64(vb + 0x30)?;
    let drapeaux = r.u32(declaration)?;
    let types = r.u64(declaration + 8)?;
    ensure!(pas > 0 && nombre <= 2_000_000, "tampon de sommets invalide");

    let mut decalages = [None; 16];
    let mut position = 0;
    for i in 0..16 {
        if drapeaux >> i & 1 == 1 {
            let t = (types >> (i * 4) & 15) as usize;
            if TAILLES[t] == 0 {
                bail!("format de sommet inconnu (type {t})");
            }
            decalages[i] = Some((position, t));
            position += TAILLES[t];
        }
    }
    ensure!(position <= pas, "sommets plus courts que leur description");
    let Some((p0, 6 | 7)) = decalages[0] else { bail!("sommets sans position") };

    let mut donnees = r.u64(vb + 0x10)?;
    if donnees == 0 {
        donnees = r.u64(vb + 0x20)?;
    }
    let brut = r.octets(donnees, nombre * pas)?;
    let mut m = Maillage::default();
    for s in brut.chunks_exact(pas) {
        m.positions.push([f32_a(s, p0), f32_a(s, p0 + 4), f32_a(s, p0 + 8)]);
        m.normales.push(match decalages[3] {
            Some((o, 6 | 7)) => [f32_a(s, o), f32_a(s, o + 4), f32_a(s, o + 8)],
            Some((o, 10)) => {
                let v = u32::from_le_bytes(s[o..o + 4].try_into().unwrap());
                [0, 10, 20].map(|d| ((v << (22 - d)) as i32 >> 22) as f32 / 511.0)
            }
            Some((o, 3)) => [0, 2, 4].map(|k| demi(u16::from_le_bytes([s[o + k], s[o + k + 1]]))),
            _ => [0.0; 3],
        });
        m.uv.push(match decalages[6] {
            Some((o, 5..=7)) => [f32_a(s, o), f32_a(s, o + 4)],
            Some((o, 1 | 3)) => [0, 2].map(|k| demi(u16::from_le_bytes([s[o + k], s[o + k + 1]]))),
            _ => [0.0; 2],
        });
    }
    let nb_indices = r.u32(ib + 0x08)? as usize;
    ensure!(nb_indices <= 6_000_000, "trop d'indices");
    for t in r.octets(r.u64(ib + 0x10)?, nb_indices * 2)?.chunks_exact(6) {
        let t = [0, 2, 4].map(|k| u16::from_le_bytes([t[k], t[k + 1]]) as u32);
        ensure!(t.iter().all(|&i| (i as usize) < nombre), "indice hors du tampon");
        m.indices.extend(t);
    }
    Ok(m)
}

/// Copie d'un `.ydd` dont tous les triangles sont réduits à un point : le fichier
/// reste valide pour le jeu mais n'affiche rien.
pub fn rendre_invisible(octets: &[u8]) -> Result<Vec<u8>> {
    let r = Ressource::lire(octets)?;
    let mut plages = Vec::new();
    for d in r.pointeurs(r.u64(0x5000_0030)?, r.u16(0x5000_0038)? as usize)? {
        for decalage in [0x50, 0x58, 0x60, 0x68] {
            let liste = r.u64(d + decalage)?;
            if liste == 0 {
                continue;
            }
            for modele in r.pointeurs(r.u64(liste)?, r.u16(liste + 8)? as usize)? {
                for g in r.pointeurs(r.u64(modele + 8)?, r.u16(modele + 0x10)? as usize)? {
                    let ib = r.u64(g + 0x38)?;
                    let taille = r.u32(ib + 8)? as usize * 2;
                    let p = r.u64(ib + 0x10)?;
                    r.octets(p, taille)?;
                    plages.push((p, taille));
                }
            }
        }
    }
    crate::rsc7::modifier(octets, |tout, limite| {
        for (p, taille) in plages {
            let debut = (p & 0xFFF_FFFF) as usize + if p >> 28 == 6 { limite } else { 0 };
            tout[debut..debut + taille].fill(0);
        }
        Ok(())
    })
}
