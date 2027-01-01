//! Contrôle d'un pack exporté : il est relu depuis le disque, comme un pack inconnu.

use crate::allegement::{peser, SEUIL};
use crate::catalogue::{lister, Catalogue, Emplacement, MARQUE_EXPORT};
use crate::export::{Avancement, Marque};
use crate::metas;
use crate::modele::{ouvrir_ydd, SANS_GEOMETRIE};
use crate::rsc7::joaat;
use crate::texture::ouvrir_ytd;
use anyhow::Result;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

#[derive(Default, Clone)]
pub struct Rapport {
    pub ressources: usize,
    pub vetements: usize,
    /// Tatouages et maquillages.
    pub images: usize,
    pub textures: usize,
    pub fichiers: usize,
    pub erreurs: Vec<String>,
    pub avertissements: Vec<String>,
}

pub fn verifier(dossier: &Path, a: &Avancement) -> Result<Rapport> {
    let c = Catalogue::ouvrir(dossier)?;
    let mut r = Rapport { ressources: c.packs.len(), ..Default::default() };
    let marque: Option<Marque> =
        std::fs::read(dossier.join(MARQUE_EXPORT)).ok().and_then(|o| serde_json::from_slice(&o).ok());
    let vides: HashSet<_> = marque.iter().flat_map(|m| m.places_vides.iter().cloned()).collect();

    for (p, pack) in c.packs.iter().enumerate() {
        r.erreurs.extend(pack.problemes.iter().map(|x| format!("{} : {x}", pack.nom)));
        verifier_manifeste(&pack.chemin, &mut r);
        for (k, col) in pack.collections.iter().enumerate() {
            let complet = col.complet();
            let siens: Vec<_> = c.vetements.iter().filter(|v| v.pack == p && v.collection == k).collect();
            if col.dlc.is_empty() {
                continue;
            }
            // Numérotation continue à partir de zéro pour chaque type.
            let types: HashSet<_> = siens.iter().map(|v| v.emplacement).collect();
            for e in types {
                let mut n: Vec<_> = siens.iter().filter(|v| v.emplacement == e).map(|v| v.numero as usize).collect();
                n.sort_unstable();
                if n.iter().enumerate().any(|(i, x)| i != *x) {
                    r.erreurs.push(format!("{complet} : trous dans la numérotation de {}", e.code()));
                }
            }
            let Some(fiche) = &col.variations else { continue };
            if joaat(&fiche.nom) != fiche.dlc {
                r.erreurs.push(format!("{complet} : la fiche .ymt ne porte pas le nom de la collection"));
            }
            for v in &siens {
                if let Emplacement::Composant(s) = v.emplacement {
                    let d = fiche.composants[s as usize].as_ref().and_then(|l| l.get(v.numero as usize));
                    if let Some(d) = d {
                        if (d.masque & 16 != 0) != v.peau() {
                            r.erreurs.push(format!("{} : fichier _u ou _r en désaccord avec le .ymt", v.cle));
                        }
                        // Le modèle alternatif existe parfois sans être annoncé, jamais l'inverse.
                        if d.alternatives as usize > v.modeles.len().saturating_sub(1) {
                            r.erreurs.push(format!("{} : modèle alternatif annoncé mais absent", v.cle));
                        }
                    }
                }
            }
            let Some(boutique) = &col.boutique else {
                r.erreurs.push(format!("{complet} : fichier boutique absent"));
                continue;
            };
            match metas::lire_boutique(boutique) {
                Err(e) => r.erreurs.push(format!("{} : {e:#}", boutique.display())),
                Ok(mut articles) => {
                    for v in &siens {
                        if vides.contains(&(complet.clone(), v.emplacement.code().to_string(), v.numero)) {
                            continue;
                        }
                        for t in &v.textures {
                            if articles.remove(&(v.emplacement, v.numero, t.index)).is_none() {
                                r.erreurs.push(format!("{} : texture {} absente de la boutique", v.cle, t.index));
                            }
                        }
                    }
                    if !articles.is_empty() {
                        r.erreurs.push(format!("{complet} : {} article(s) de boutique sans vêtement", articles.len()));
                    }
                }
            }
            if let Some(nom) = col.creature.as_ref().filter(|n| !n.is_empty()) {
                match pack.creatures.get(nom) {
                    None => r.erreurs.push(format!("{complet} : {nom}.ymt cité mais absent")),
                    Some(arbre) => {
                        for item in arbre.enfants().iter().flat_map(|g| g.enfants()) {
                            let cle = match (item.entier("pedCompID"), item.entier("pedPropID")) {
                                (Some(x), _) => (Emplacement::Composant(x as u8), item.entier("pedCompVarIndex")),
                                (_, Some(x)) => (Emplacement::Accessoire(x as u8), item.entier("pedPropVarIndex")),
                                _ => continue,
                            };
                            if !siens.iter().any(|v| (v.emplacement, Some(v.numero as u32)) == cle) {
                                r.erreurs.push(format!("{nom} : réglage pour un vêtement absent ({cle:?})"));
                            }
                        }
                    }
                }
            }
        }
        if let Some(f) = &pack.alternatives {
            match metas::lire_alternatives(f) {
                Err(e) => r.erreurs.push(format!("{} : {e:#}", f.display())),
                Ok(alt) => {
                    for (ped, liste) in &alt {
                        for x in liste.iter().flat_map(|((cible, _), s)| std::iter::once(cible).chain(s)) {
                            let Some(k) = pack.collections.iter().position(|k| k.dlc == x.dlc.to_ascii_lowercase() && k.ped == *ped)
                            else {
                                continue;
                            };
                            let present = c.vetements.iter().any(|v| {
                                v.pack == p
                                    && v.collection == k
                                    && v.emplacement == Emplacement::Composant(x.composant as u8)
                                    && v.numero as u32 == x.index
                            });
                            if !present {
                                r.erreurs.push(format!("{} : variante d'un vêtement absent ({x:?})", pack.nom));
                            }
                        }
                    }
                }
            }
        }
    }
    for v in &c.vetements {
        // Un remplacement est copié tel quel : ses défauts viennent du pack d'origine.
        let liste = if v.remplace { &mut r.avertissements } else { &mut r.erreurs };
        liste.extend(v.problemes.iter().map(|x| format!("{} : {x}", v.cle)));
    }
    let (images, vetements): (Vec<_>, Vec<_>) = c.vetements.iter().partition(|v| v.est_image());
    if let Some(m) = &marque {
        let attendu = m.correspondances.len() + m.places_vides.len();
        if attendu != vetements.len() {
            r.erreurs.push(format!("{} vêtements trouvés, {attendu} attendus", vetements.len()));
        }
        let noms: HashSet<_> = images.iter().map(|v| v.titre()).collect();
        for x in &m.images {
            if !noms.contains(x.to_ascii_lowercase().trim_end_matches(".ytd")) {
                r.erreurs.push(format!("{x} : tatouage ou maquillage absent"));
            }
        }
        let presents: HashSet<_> = vetements
            .iter()
            .map(|v| (c.collection(v).complet(), v.emplacement.code().to_string(), v.numero, v.textures.len()))
            .collect();
        for x in &m.correspondances {
            if !presents.contains(&(x.nouvelle_collection.clone(), x.emplacement.clone(), x.nouveau_numero, x.textures)) {
                r.erreurs.push(format!("{} {} {} : incomplet", x.nouvelle_collection, x.emplacement, x.nouveau_numero));
            }
        }
    }

    // Lecture complète de chaque modèle et de chaque texture.
    let modeles: Vec<(&PathBuf, bool)> = c
        .vetements
        .iter()
        .flat_map(|v| v.modeles.iter().map(|m| (&m.1, true)).chain(v.textures.iter().map(|t| (&t.chemin, false))))
        .collect();
    a.fait.store(0, Ordering::Relaxed);
    a.total.store(modeles.len(), Ordering::Relaxed);
    let illisibles: Vec<(bool, String)> = modeles
        .par_iter()
        .map(|(p, modele)| {
            a.un_de_plus()?;
            let e = if *modele { ouvrir_ydd(p, 64).err() } else { ouvrir_ytd(p, 64).err() };
            Ok(e.map(|e| {
                let texte = format!("{e:#}");
                (texte.contains(SANS_GEOMETRIE), format!("{} : {texte}", p.file_name().unwrap().to_string_lossy()))
            }))
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect();
    for (vide, texte) in illisibles {
        if vide {
            r.avertissements.push(format!("{texte}, comme dans le pack d'origine : rien ne s'affichera"));
        } else {
            r.erreurs.push(texte);
        }
    }
    for (quoi, conseil) in [
        ("texture", "l'allègement à l'export peut les corriger"),
        ("modèle 3D", "l'allègement n'y change rien, mieux vaut retirer ces vêtements"),
    ] {
        let noms: Vec<_> = modeles
            .iter()
            .filter(|(p, _)| peser(p).is_some_and(|x| if quoi == "texture" { x.textures } else { x.modele } > SEUIL))
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy())
            .collect();
        if let Some(exemple) = noms.first() {
            r.avertissements.push(format!(
                "{} fichier(s) de plus de 16 Mo de {quoi}, que FiveM signalera (par exemple {exemple}) : {conseil}",
                noms.len()
            ));
        }
    }
    r.vetements = vetements.len();
    r.images = images.len();
    r.textures = vetements.iter().map(|v| v.textures.len()).sum();
    let mut tous = Vec::new();
    lister(dossier, 16, &mut tous);
    r.fichiers = tous.len();

    // FiveM cherche les fichiers de stream par leur nom seul : deux noms identiques se masquent.
    let mut noms = HashSet::new();
    let mut doubles = Vec::new();
    for f in tous.iter().filter(|f| f.components().any(|x| x.as_os_str() == "stream")) {
        let nom = f.file_name().unwrap().to_string_lossy().to_ascii_lowercase();
        if !noms.insert(nom.clone()) {
            doubles.push(nom);
        }
    }
    if let Some(exemple) = doubles.first() {
        r.avertissements.push(format!(
            "{} fichier(s) hors vêtements fournis par plusieurs ressources (par exemple {exemple}) : \
             le jeu n'en chargera qu'un, comme avec les packs d'origine",
            doubles.len()
        ));
    }
    // Deux collections de même empreinte se confondraient en jeu.
    let mut dlc = HashSet::new();
    for col in c.packs.iter().flat_map(|p| &p.collections).filter(|k| !k.dlc.is_empty()) {
        if !dlc.insert(joaat(&col.dlc)) {
            r.erreurs.push(format!("{} : nom de collection déjà pris", col.dlc));
        }
    }
    Ok(r)
}

/// Chaque fichier cité par le manifeste existe, et chaque `.meta` est cité.
fn verifier_manifeste(pack: &Path, r: &mut Rapport) {
    let Ok(texte) = std::fs::read_to_string(pack.join("fxmanifest.lua")) else {
        r.erreurs.push(format!("{} : fxmanifest.lua illisible", pack.display()));
        return;
    };
    let cites: HashSet<&str> = texte.split('\'').filter(|m| m.ends_with(".meta")).collect();
    for m in &cites {
        if !pack.join(m).is_file() {
            r.erreurs.push(format!("fxmanifest.lua cite {m}, qui n'existe pas"));
        }
    }
    for e in std::fs::read_dir(pack).into_iter().flatten().flatten() {
        let nom = e.file_name().to_string_lossy().into_owned();
        if nom.ends_with(".meta") && !cites.contains(nom.as_str()) {
            r.erreurs.push(format!("{nom} n'est pas cité par fxmanifest.lua"));
        }
    }
}
