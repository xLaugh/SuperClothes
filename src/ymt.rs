//! Fiche des variations d'un personnage (`.ymt`, structure `CPedVariationInfo`).
//!
//! Le format décrit ses propres structures. Le schéma ci-dessous est celui de
//! tous les packs rencontrés ; un fichier qui en utilise un autre est refusé
//! plutôt que lu de travers.

use crate::catalogue::Emplacement;
use crate::rsc7::{emballer_systeme, Ressource, VERSION_YMT};
use anyhow::{anyhow, ensure, Result};
use std::path::Path;

const BASE: u64 = 0x5000_0000;

type Champ = (u32, u32, u8, u8, u16, u32);

struct Structure {
    nom: u32,
    cle: u32,
    genre: u32,
    taille: u32,
    champs: &'static [Champ],
}

struct Enumeration {
    nom: u32,
    cle: u32,
    valeurs: &'static [(u32, i32)],
}

const TEXTURE: u32 = 0x3DCE_CA65;
const DESSIN: u32 = 0x5B7E_F462;
const COMPOSANT: u32 = 0xD2E9_26F4;
const INFO_COMPOSANT: u32 = 0x6F41_9FC9;
const TEXTURE_ACCESSOIRE: u32 = 0x0F2B_A572;
const ACCESSOIRE: u32 = 0x05A2_B494;
const OCTETS: u32 = 0x0000_0011;
const ANCRE: u32 = 0x815D_6E03;
const RACINE: u32 = 0x1676_0659;

#[rustfmt::skip]
const STRUCTURES: &[Structure] = &[
    Structure { nom: TEXTURE, cle: 0xFEAC7FE2, genre: 0, taille: 3, champs: &[(0x6A6B87C3,0,0x11,0,0,0),(0x36896D17,1,0x11,0,0,0)] },
    Structure { nom: 0x85559CF3, cle: 0x1E55BE07, genre: 0, taille: 24, champs: &[(0xA893A361,0,0x01,0,0,0)] },
    Structure { nom: DESSIN, cle: 0x076536BE, genre: 768, taille: 48, champs: &[(0xAECFE243,0,0x11,0,0,0),(0xA7431FBA,1,0x11,0,0,0),(0x00000100,0,0x05,0,0,0x3DCECA65),(0x4A92222A,8,0x52,0,2,0),(0x92E68DB3,24,0x05,0,0,0x85559CF3)] },
    Structure { nom: COMPOSANT, cle: 0x78A5141F, genre: 768, taille: 24, champs: &[(0xC8F5438B,0,0x11,0,0,0),(0x00000100,0,0x05,0,0,0x5B7EF462),(0x68AC8351,8,0x52,0,1,0)] },
    Structure { nom: INFO_COMPOSANT, cle: 0xDC2BA2D2, genre: 512, taille: 48, champs: &[(0x2FD08CEF,0,0x4A,0,0,0),(0xFC507D28,4,0x4A,0,0,0),(0x00000100,0,0x21,0,0,0),(0x07AE529D,8,0x50,0,2,5),(0x67D26872,28,0x15,0,0,0),(0x817AF4D5,32,0x65,0,32,0),(0x72039CC8,36,0x65,0,32,0),(0x6032815C,40,0x64,0,16,0x34B4A664),(0x7E103C8B,42,0x13,0,0,0),(0xD12F579D,44,0x11,0,0,0),(0xFA1F27BF,45,0x11,0,0,0)] },
    Structure { nom: TEXTURE_ACCESSOIRE, cle: 0xA4F19689, genre: 512, taille: 12, champs: &[(0x817AF4D5,0,0x65,0,32,0),(0x72039CC8,4,0x65,0,32,0),(0x6A6B87C3,8,0x11,0,0,0),(0x7388DDF9,9,0x11,0,0,0),(0xE3A9488A,10,0x11,0,0,0),(0x36896D17,11,0x11,0,0,0)] },
    Structure { nom: ACCESSOIRE, cle: 0x78FB596E, genre: 768, taille: 56, champs: &[(0xBFD63D3B,0,0x4A,0,0,0),(0x00000100,0,0x21,0,0,0),(0x38316765,4,0x50,0,1,5),(0x00000100,0,0x05,0,0,0x0F2BA572),(0xF3B8348A,24,0x52,0,3,0),(0xFCB2E6C0,40,0x63,0,3,0xFB1CEDD7),(0x3F96B72D,44,0x15,0,0,0),(0x67D26872,48,0x13,0,0,0),(0xA2CB2BDC,50,0x11,0,0,0),(0xE384F7EC,51,0x11,0,0,0),(0xAC887A91,52,0x11,0,0,0)] },
    Structure { nom: ANCRE, cle: 0x180E0DA4, genre: 768, taille: 24, champs: &[(0x00000100,0,0x11,0,0,0),(0x8856F65A,0,0x52,0,0,0),(0x7019CA89,16,0x62,0,0,0xA8F3C93D)] },
    Structure { nom: 0xAA681042, cle: 0x6AD7318B, genre: 768, taille: 40, champs: &[(0x9AE1215F,0,0x11,0,0,0),(0x00000100,0,0x05,0,0,0x05A2B494),(0xE8A00D49,8,0x52,0,1,0),(0x00000100,0,0x05,0,0,0x815D6E03),(0x09AD30FA,24,0x52,0,3,0)] },
    Structure { nom: RACINE, cle: 0xF0423679, genre: 768, taille: 112, champs: &[(0x49A0E46C,0,0x01,0,0,0),(0xF3928A70,1,0x01,0,0,0),(0x364F037B,2,0x01,0,0,0),(0x12CAF91F,3,0x01,0,0,0),(0x00000100,0,0x11,0,0,0),(0xB29BE228,4,0x50,0,4,0x0C),(0x00000100,0,0x05,0,0,0xD2E926F4),(0xE2489C4F,16,0x52,0,6,0),(0x00000100,0,0x05,0,0,0x0F1763DF),(0x7F049899,32,0x52,0,8,0),(0x00000100,0,0x05,0,0,0x6F419FC9),(0x23532A3B,48,0x52,0,10,0),(0x8590ADD8,64,0x05,0,0,0xAA681042),(0x8B566EA2,104,0x4A,0,0,0)] },
];

#[rustfmt::skip]
const ENUMERATIONS: &[Enumeration] = &[
    Enumeration { nom: 0x34B4A664, cle: 0xCEF3CD96, valeurs: &[(0x1C6C1DF7,-1),(0x451AF524,0),(0x2986AB03,1),(0xADF45CF6,2),(0xDCFD492A,3),(0xC20348D4,4),(0xA67E51A2,5),(0x891EF1D1,6),(0x5AA4D585,7),(0xE01D3A0E,8),(0x3EAF3C2A,9),(0xD870DE38,10),(0x8DA34B66,11),(0x36E4E25A,12)] },
    Enumeration { nom: 0xFB1CEDD7, cle: 0x5C8052A1, valeurs: &[(0xDFFAFA64,0),(0xDEA3391A,1),(0xCA687C03,2)] },
    Enumeration { nom: 0xA8F3C93D, cle: 0x4E0B7113, valeurs: &[(0x8E6C331C,0),(0x431259DE,1),(0x07247343,2),(0x791E381B,3),(0x05F7023A,4),(0xDC2874D4,5),(0x37BF6700,6),(0x436D4A61,7),(0xA5A06FBE,8),(0x419CE7A8,9),(0x69DF2339,10),(0x240CD11C,11),(0x8C95CA76,12),(0x27ACDE7D,13)] },
];

/// Un vêtement (composant) : masque, modèles alternatifs et textures.
#[derive(Clone, Debug, PartialEq)]
pub struct Dessin {
    pub masque: u8,
    pub alternatives: u8,
    /// (type de peau, distribution), une entrée par texture.
    pub textures: Vec<(u8, u8)>,
    pub tissu: bool,
    /// Réglages `CComponentInfo` (talons, sons, drapeaux), numéros exclus.
    pub infos: Vec<[u8; 44]>,
}

/// Un accessoire : réglages bruts et textures.
#[derive(Clone, Debug, PartialEq)]
pub struct Accessoire {
    /// Structure d'origine ; le tableau de textures et les numéros sont réécrits.
    pub brut: [u8; 56],
    pub textures: Vec<[u8; 12]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Variations {
    pub drapeaux: [u8; 4],
    /// 12 emplacements ; `None` si le composant est absent.
    pub composants: [Option<Vec<Dessin>>; 12],
    /// Accessoires par point d'ancrage (0 tête, 1 yeux, 2 oreilles...).
    pub accessoires: Vec<(u8, Vec<Accessoire>)>,
    pub dlc: u32,
    /// Nom de la collection en toutes lettres. Sans lui, le jeu la charge mais ne sait pas la nommer
    /// (`GetPedCollectionName` renvoie un texte vide), et les menus par collection l'ignorent.
    pub nom: String,
    /// Incohérences relevées à la lecture.
    pub remarques: Vec<String>,
}

struct Lecteur<'a> {
    r: &'a Ressource,
    blocs: Vec<(u32, usize, u64)>,
}

impl Lecteur<'_> {
    /// Éléments d'un tableau : type attendu, taille d'un élément.
    fn tableau(&self, p: u64, genre: u32, taille: usize) -> Result<Vec<&[u8]>> {
        let reference = self.r.u32(p)?;
        let nombre = self.r.u16(p + 8)? as usize;
        if nombre == 0 {
            return Ok(Vec::new());
        }
        let (bloc, decalage) = ((reference & 0xFFF) as usize, (reference >> 12) as usize);
        let &(nom, longueur, donnees) =
            bloc.checked_sub(1).and_then(|b| self.blocs.get(b)).ok_or_else(|| anyhow!("bloc {bloc} absent"))?;
        ensure!(nom == genre, "bloc de type {nom:#x} au lieu de {genre:#x}");
        ensure!(decalage + nombre * taille <= longueur, "tableau plus long que son bloc");
        Ok(self.r.octets(donnees + decalage as u64, nombre * taille)?.chunks_exact(taille).collect())
    }

    /// Même chose, mais avec l'adresse de chaque élément.
    fn adresses(&self, p: u64, genre: u32, taille: usize) -> Result<Vec<u64>> {
        let n = self.tableau(p, genre, taille)?.len() as u64;
        let reference = self.r.u32(p)?;
        if n == 0 {
            return Ok(Vec::new());
        }
        let debut = self.blocs[(reference & 0xFFF) as usize - 1].2 + (reference >> 12) as u64;
        Ok((0..n).map(|i| debut + i * taille as u64).collect())
    }
}

impl Variations {
    pub fn ouvrir(chemin: &Path) -> Result<Self> {
        Self::lire(&Ressource::ouvrir(chemin, VERSION_YMT)?)
    }

    pub fn lire(r: &Ressource) -> Result<Self> {
        ensure!(r.u32(BASE + 0x10)? == 0x5052_4430, "ce fichier .ymt n'est pas une fiche META");
        let nb = r.u16(BASE + 0x48)? as u64;
        let p = r.u64(BASE + 0x20)?;
        for i in 0..nb {
            let (nom, cle) = (r.u32(p + i * 32)?, r.u32(p + i * 32 + 4)?);
            ensure!(
                STRUCTURES.iter().any(|s| s.nom == nom && s.cle == cle),
                "structure inconnue {nom:#010x} (clé {cle:#010x})"
            );
        }
        let p = r.u64(BASE + 0x30)?;
        let blocs = (0..r.u16(BASE + 0x4C)? as u64)
            .map(|i| Ok((r.u32(p + i * 16)?, r.u32(p + i * 16 + 4)? as usize, r.u64(p + i * 16 + 8)?)))
            .collect::<Result<Vec<_>>>()?;
        let racine = (r.u32(BASE + 0x1C)? as usize).checked_sub(1).and_then(|i| blocs.get(i));
        let &(nom, longueur, racine) = racine.ok_or_else(|| anyhow!("bloc principal absent"))?;
        ensure!(nom == RACINE && longueur >= 112, "ce fichier .ymt ne décrit pas des vêtements");
        let l = Lecteur { r, blocs };

        let mut v = Variations {
            drapeaux: r.octets(racine, 4)?.try_into()?,
            dlc: r.u32(racine + 104)?,
            nom: match r.u64(BASE + 0x38)? {
                0 => String::new(),
                p => r.chaine(p)?,
            },
            ..Default::default()
        };
        let presents: [u8; 12] = r.octets(racine + 4, 12)?.try_into()?;
        let composants = l.adresses(racine + 16, COMPOSANT, 24)?;
        for (slot, &i) in presents.iter().enumerate() {
            if i == 255 {
                continue;
            }
            let &c = composants.get(i as usize).ok_or_else(|| anyhow!("composant {slot} absent du tableau"))?;
            let mut dessins = Vec::new();
            for d in l.adresses(c + 8, DESSIN, 48)? {
                dessins.push(Dessin {
                    masque: r.u8(d)?,
                    alternatives: r.u8(d + 1)?,
                    textures: l.tableau(d + 8, TEXTURE, 3)?.iter().map(|t| (t[0], t[1])).collect(),
                    tissu: r.u8(d + 24)? != 0,
                    infos: Vec::new(),
                });
            }
            v.composants[slot] = Some(dessins);
        }
        if r.u16(racine + 32 + 8)? > 0 {
            v.remarques.push("ensembles de sélection présents : ils ne sont pas repris à l'export".into());
        }
        for info in l.tableau(racine + 48, INFO_COMPOSANT, 48)? {
            let (slot, numero) = (info[44] as usize, info[45] as usize);
            match v.composants.get_mut(slot).and_then(|c| c.as_mut()?.get_mut(numero)) {
                Some(d) => d.infos.push(info[..44].try_into()?),
                None => v.remarques.push(format!("réglages pour un vêtement absent ({slot}, {numero})")),
            }
        }
        for a in l.adresses(racine + 72, ACCESSOIRE, 56)? {
            let mut brut: [u8; 56] = r.octets(a, 56)?.try_into()?;
            let (ancre, numero) = (brut[50], brut[51] as usize);
            brut[24..40].fill(0);
            brut[50..52].fill(0);
            let textures = l
                .tableau(a + 24, TEXTURE_ACCESSOIRE, 12)?
                .iter()
                .map(|t| <[u8; 12]>::try_from(*t).unwrap())
                .collect();
            let groupe = match v.accessoires.iter().position(|(x, _)| *x == ancre) {
                Some(i) => i,
                None => {
                    v.accessoires.push((ancre, Vec::new()));
                    v.accessoires.len() - 1
                }
            };
            let liste = &mut v.accessoires[groupe].1;
            if liste.len() != numero {
                v.remarques.push(format!("accessoire {numero} de l'ancre {ancre} mal numéroté"));
            }
            liste.push(Accessoire { brut, textures });
        }
        v.accessoires.sort_by_key(|a| a.0);
        Ok(v)
    }

    /// Ne garde que les textures citées, dans cet ordre. Faux si le vêtement n'est pas décrit ici.
    pub fn garder_textures(&mut self, e: Emplacement, numero: u16, bases: &[u8]) -> bool {
        match e {
            Emplacement::Composant(s) => {
                let Some(d) = self.composants[s as usize].as_mut().and_then(|l| l.get_mut(numero as usize)) else { return false };
                let avant = std::mem::take(&mut d.textures);
                d.textures = bases.iter().filter_map(|b| avant.get(*b as usize)).copied().collect();
                d.textures.len() == bases.len()
            }
            Emplacement::Accessoire(a) => {
                let groupe = self.accessoires.iter_mut().find(|x| x.0 == a);
                let Some(d) = groupe.and_then(|g| g.1.get_mut(numero as usize)) else { return false };
                let avant = std::mem::take(&mut d.textures);
                d.textures = bases.iter().filter_map(|b| avant.get(*b as usize)).copied().collect();
                d.textures.iter_mut().enumerate().for_each(|(t, o)| o[8] = t as u8);
                d.textures.len() == bases.len()
            }
            Emplacement::Image(_) => false,
        }
    }

    /// Fait une place à la texture `index`, sur le modèle de la texture `base`. Faux si le vêtement n'est pas décrit ici.
    pub fn ajouter_texture(&mut self, e: Emplacement, numero: u16, index: u8, base: u8) -> bool {
        let (numero, taille) = (numero as usize, index as usize + 1);
        match e {
            Emplacement::Composant(s) => {
                let Some(d) = self.composants[s as usize].as_mut().and_then(|l| l.get_mut(numero)) else { return false };
                let modele = d.textures.get(base as usize).or(d.textures.first()).copied().unwrap_or((d.masque >> 4 & 1, 255));
                d.textures.resize(taille.max(d.textures.len()), modele);
            }
            Emplacement::Accessoire(a) => {
                let groupe = self.accessoires.iter_mut().find(|x| x.0 == a);
                let Some(d) = groupe.and_then(|g| g.1.get_mut(numero)) else { return false };
                for t in d.textures.len()..taille {
                    let mut o = d.textures.get(base as usize).copied().unwrap_or(texture_accessoire(t));
                    o[8] = t as u8;
                    d.textures.push(o);
                }
            }
            Emplacement::Image(_) => return false,
        }
        true
    }

    pub fn ecrire(&self) -> Vec<u8> {
        let mut e = Ecrivain::default();
        // Le bloc principal doit porter le numéro 1.
        e.blocs.push((RACINE, vec![0; 112]));
        let mut racine = vec![0u8; 112];
        racine[..4].copy_from_slice(&self.drapeaux);

        let mut composants = Vec::new();
        let mut infos = Vec::new();
        racine[4..16].fill(255);
        for (slot, dessins) in self.composants.iter().enumerate() {
            let Some(dessins) = dessins else { continue };
            racine[4 + slot] = (composants.len() / 24) as u8;
            let mut liste = Vec::new();
            for (numero, d) in dessins.iter().enumerate() {
                let textures: Vec<u8> = d.textures.iter().flat_map(|t| [t.0, t.1, 0]).collect();
                let mut o = [0u8; 48];
                o[0] = d.masque;
                o[1] = d.alternatives;
                o[8..24].copy_from_slice(&e.ajouter(TEXTURE, 3, &textures));
                o[24] = d.tissu as u8;
                liste.extend(o);
                for i in &d.infos {
                    infos.extend(i);
                    infos.extend([slot as u8, numero as u8, 0, 0]);
                }
            }
            let mut o = [0u8; 24];
            o[0] = dessins.iter().map(|d| d.textures.len()).sum::<usize>() as u8;
            o[8..24].copy_from_slice(&e.ajouter(DESSIN, 48, &liste));
            composants.extend(o);
        }
        racine[16..32].copy_from_slice(&e.ajouter(COMPOSANT, 24, &composants));
        racine[48..64].copy_from_slice(&e.ajouter(INFO_COMPOSANT, 48, &infos));

        let mut accessoires = Vec::new();
        let mut ancres = Vec::new();
        for (ancre, liste) in &self.accessoires {
            for (numero, a) in liste.iter().enumerate() {
                let mut o = a.brut;
                let textures: Vec<u8> = a.textures.iter().flatten().copied().collect();
                o[24..40].copy_from_slice(&e.ajouter(TEXTURE_ACCESSOIRE, 12, &textures));
                o[50] = *ancre;
                o[51] = numero as u8;
                accessoires.extend(o);
            }
            let comptes: Vec<u8> = liste.iter().map(|a| a.textures.len() as u8).collect();
            let mut o = [0u8; 24];
            o[..16].copy_from_slice(&e.ajouter(OCTETS, 1, &comptes));
            o[16] = *ancre;
            ancres.extend(o);
        }
        racine[64] = (accessoires.len() / 56) as u8;
        racine[72..88].copy_from_slice(&e.ajouter(ACCESSOIRE, 56, &accessoires));
        racine[88..104].copy_from_slice(&e.ajouter(ANCRE, 24, &ancres));
        racine[104..108].copy_from_slice(&self.dlc.to_le_bytes());
        e.blocs[0].1 = racine;
        emballer_systeme(VERSION_YMT, e.assembler(&self.nom))
    }
}

#[derive(Default)]
struct Ecrivain {
    blocs: Vec<(u32, Vec<u8>)>,
}

impl Ecrivain {
    /// Ajoute un tableau et renvoie sa référence de 16 octets.
    fn ajouter(&mut self, genre: u32, taille: usize, octets: &[u8]) -> [u8; 16] {
        let mut reference = [0u8; 16];
        if octets.is_empty() {
            return reference;
        }
        let place = self
            .blocs
            .iter()
            .rposition(|(g, b)| *g == genre && b.len() + octets.len() <= 0x4000)
            .unwrap_or_else(|| {
                self.blocs.push((genre, Vec::new()));
                self.blocs.len() - 1
            });
        let bloc = &mut self.blocs[place].1;
        let r = ((bloc.len() as u32) << 12) | (place as u32 + 1);
        bloc.extend(octets);
        bloc.resize(bloc.len().next_multiple_of(16), 0);
        let nombre = (octets.len() / taille) as u16;
        reference[..4].copy_from_slice(&r.to_le_bytes());
        reference[8..10].copy_from_slice(&nombre.to_le_bytes());
        reference[10..12].copy_from_slice(&nombre.to_le_bytes());
        reference
    }

    fn assembler(self, nom: &str) -> Vec<u8> {
        // Seules les structures réellement utilisées sont décrites, comme à l'origine.
        let avec_accessoires = self.blocs.iter().any(|(g, _)| *g == ACCESSOIRE);
        let structures: Vec<_> = STRUCTURES
            .iter()
            .filter(|s| avec_accessoires || ![TEXTURE_ACCESSOIRE, ACCESSOIRE, ANCRE].contains(&s.nom))
            .collect();
        let enums = &ENUMERATIONS[..if avec_accessoires { 3 } else { 1 }];

        let mut s = vec![0u8; 0x1090];
        let p32 = |s: &mut Vec<u8>, i: usize, v: u32| s[i..i + 4].copy_from_slice(&v.to_le_bytes());
        let p64 = |s: &mut Vec<u8>, i: usize, v: usize| {
            s[i..i + 8].copy_from_slice(&(BASE + v as u64).to_le_bytes())
        };
        p32(&mut s, 0x00, 0x405B_C808);
        p32(&mut s, 0x04, 1);
        p64(&mut s, 0x08, 0x70);
        p32(&mut s, 0x10, 0x5052_4430);
        p32(&mut s, 0x14, 0x79);
        p32(&mut s, 0x1C, 1);
        s[0x78] = 1; // une page système

        let table_structures = s.len();
        s.resize(table_structures + structures.len() * 32, 0);
        for (i, st) in structures.iter().enumerate() {
            let e = table_structures + i * 32;
            p32(&mut s, e, st.nom);
            p32(&mut s, e + 4, st.cle);
            p32(&mut s, e + 8, st.genre);
            let champs = s.len();
            p64(&mut s, e + 16, champs);
            p32(&mut s, e + 24, st.taille);
            p32(&mut s, e + 28, (st.champs.len() as u32) << 16);
            for &(nom, decalage, genre, u, index, cle) in st.champs {
                s.extend(nom.to_le_bytes());
                s.extend(decalage.to_le_bytes());
                s.extend([genre, u]);
                s.extend(index.to_le_bytes());
                s.extend(cle.to_le_bytes());
            }
        }
        let table_enums = s.len();
        s.resize(table_enums + enums.len() * 24, 0);
        for (i, en) in enums.iter().enumerate() {
            let e = table_enums + i * 24;
            p32(&mut s, e, en.nom);
            p32(&mut s, e + 4, en.cle);
            let valeurs = s.len();
            p64(&mut s, e + 8, valeurs);
            p32(&mut s, e + 16, en.valeurs.len() as u32);
            for &(nom, v) in en.valeurs {
                s.extend(nom.to_le_bytes());
                s.extend(v.to_le_bytes());
            }
            s.resize(s.len().next_multiple_of(16), 0);
        }
        s.resize(s.len().next_multiple_of(16), 0);
        let table_blocs = s.len();
        s.resize(table_blocs + self.blocs.len() * 16, 0);
        for (i, (genre, octets)) in self.blocs.iter().enumerate() {
            let e = table_blocs + i * 16;
            p32(&mut s, e, *genre);
            p32(&mut s, e + 4, octets.len() as u32);
            let donnees = s.len();
            p64(&mut s, e + 8, donnees);
            s.extend(octets);
            s.resize(s.len().next_multiple_of(16), 0);
        }
        if !nom.is_empty() {
            let place = s.len();
            p64(&mut s, 0x38, place);
            s.extend(nom.as_bytes());
            s.push(0);
        }
        p64(&mut s, 0x20, table_structures);
        p64(&mut s, 0x28, table_enums);
        p64(&mut s, 0x30, table_blocs);
        p32(&mut s, 0x48, structures.len() as u32 | (enums.len() as u32) << 16);
        p32(&mut s, 0x4C, self.blocs.len() as u32);
        s
    }
}

/// Dessin par défaut, pour un vêtement présent en fichiers mais absent du `.ymt`.
pub fn dessin_defaut(peau: bool, textures: usize) -> Dessin {
    Dessin {
        masque: if peau { 17 } else { 1 },
        alternatives: 0,
        textures: vec![(peau as u8, 255); textures],
        tissu: false,
        infos: vec![infos_defaut()],
    }
}

/// Accessoire par défaut, pour un accessoire présent en fichiers mais absent du `.ymt`.
pub fn accessoire_defaut(textures: usize) -> Accessoire {
    let mut brut = [0u8; 56];
    brut[..4].copy_from_slice(&crate::rsc7::joaat("none").to_le_bytes());
    Accessoire { brut, textures: (0..textures).map(texture_accessoire).collect() }
}

pub fn texture_accessoire(i: usize) -> [u8; 12] {
    [0, 0, 0, 0, 0, 0, 0, 0, i as u8, 0, 0, 255]
}

fn infos_defaut() -> [u8; 44] {
    let mut i = [0u8; 44];
    let aucun = crate::rsc7::joaat("none").to_le_bytes();
    i[..4].copy_from_slice(&aucun);
    i[4..8].copy_from_slice(&aucun);
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sans ce nom, FiveM charge les vêtements mais les scripts ne trouvent pas la collection.
    #[test]
    fn la_fiche_porte_le_nom_de_sa_collection() {
        for nom in ["mp_m_essai", ""] {
            let mut v = Variations { dlc: crate::rsc7::joaat(nom), nom: nom.into(), ..Default::default() };
            v.composants[11] = Some(vec![dessin_defaut(false, 3)]);
            let relu = Variations::lire(&Ressource::lire(&v.ecrire()).unwrap()).unwrap();
            assert_eq!(relu.nom, nom);
            assert!(relu == v);
        }
    }
}
