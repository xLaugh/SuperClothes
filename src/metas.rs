//! Fichiers `.meta` : boutique, variantes alternatives, vue à la première personne.

use crate::catalogue::{Emplacement, Sexe};
use anyhow::{Context, Result};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// (emplacement, numéro, texture) → bloc `<Item>` d'origine.
pub type Articles = HashMap<(Emplacement, u16, u8), String>;

fn enfant<'a, 'b>(n: Node<'a, 'b>, nom: &str) -> Option<Node<'a, 'b>> {
    n.children().find(|c| c.has_tag_name(nom))
}

fn valeur(n: Node, nom: &str) -> Option<u32> {
    enfant(n, nom)?.attribute("value")?.parse().ok()
}

fn texte<'a>(n: Node<'a, '_>, nom: &str) -> &'a str {
    enfant(n, nom).and_then(|t| t.text()).unwrap_or("").trim()
}

const ANCRES: [&str; 13] = [
    "ANCHOR_HEAD",
    "ANCHOR_EYES",
    "ANCHOR_EARS",
    "ANCHOR_MOUTH",
    "ANCHOR_LEFT_HAND",
    "ANCHOR_RIGHT_HAND",
    "ANCHOR_LEFT_WRIST",
    "ANCHOR_RIGHT_WRIST",
    "ANCHOR_HIP",
    "ANCHOR_LEFT_FOOT",
    "ANCHOR_RIGHT_FOOT",
    "ANCHOR_PH_L_HAND",
    "ANCHOR_PH_R_HAND",
];

/// Lit les articles d'un fichier boutique, pour conserver leurs réglages à l'export.
pub fn lire_boutique(chemin: &Path) -> Result<Articles> {
    let contenu = std::fs::read_to_string(chemin)?;
    let doc = Document::parse(&contenu).context("XML invalide")?;
    let mut articles = HashMap::new();
    for groupe in doc.root_element().children() {
        let accessoire = match groupe.tag_name().name() {
            "pedComponents" => false,
            "pedProps" => true,
            _ => continue,
        };
        for item in groupe.children().filter(|n| n.has_tag_name("Item")) {
            let (emplacement, numero) = if accessoire {
                let ancre = texte(item, "eAnchorPoint");
                let i = ANCRES.iter().position(|a| *a == ancre);
                (i.map(|i| Emplacement::Accessoire(i as u8)), valeur(item, "localPropIndex"))
            } else {
                let code = texte(item, "eCompType").trim_start_matches("PV_COMP_").to_ascii_lowercase();
                (Emplacement::depuis_code(&code), valeur(item, "localDrawableIndex"))
            };
            if let (Some(e), Some(n), Some(t)) = (emplacement, numero, valeur(item, "textureIndex")) {
                articles.insert((e, n as u16, t as u8), contenu[item.range()].to_string());
            }
        }
    }
    Ok(articles)
}

/// Produit l'article d'un vêtement exporté, en reprenant l'original s'il existe.
pub fn article(origine: Option<&String>, e: Emplacement, numero: usize, texture: usize, unique: &str) -> String {
    let local = if e.est_accessoire() { "localPropIndex" } else { "localDrawableIndex" };
    if let Some((o, doc)) = origine.and_then(|o| Some((o, Document::parse(o).ok()?))) {
        let mut remplacements = Vec::new();
        for c in doc.root_element().children().filter(Node::is_element) {
            let nouveau = match c.tag_name().name() {
                "uniqueNameHash" => format!("<uniqueNameHash>{unique}</uniqueNameHash>"),
                "textureIndex" => format!("<textureIndex value=\"{texture}\" />"),
                n if n == local => format!("<{local} value=\"{numero}\" />"),
                _ => continue,
            };
            remplacements.push((c.range(), nouveau));
        }
        let mut s = o.clone();
        for (plage, nouveau) in remplacements.into_iter().rev() {
            s.replace_range(plage, &nouveau);
        }
        return s;
    }
    let (forces, variantes, index, genre) = if e.est_accessoire() {
        (
            "\n\t\t\t<forcedProps />",
            "\n\t\t\t<variantProps />",
            "propIndex",
            format!("<eAnchorPoint>{}</eAnchorPoint>", ANCRES[e.numero_jeu() as usize]),
        )
    } else {
        ("", "", "drawableIndex", format!("<eCompType>PV_COMP_{}</eCompType>", e.code().to_ascii_uppercase()))
    };
    format!(
        "<Item>\n\t\t\t<lockHash />\n\t\t\t<cost value=\"0\" />\n\t\t\t<textLabel />\n\t\t\t\
         <uniqueNameHash>{unique}</uniqueNameHash>\n\t\t\t<eShopEnum>CLO_SHOP_NONE</eShopEnum>\n\t\t\t\
         <locate value=\"-99\" />\n\t\t\t<scriptSaveData value=\"0\" />\n\t\t\t<restrictionTags />\n\t\t\t\
         <forcedComponents />{forces}\n\t\t\t<variantComponents />{variantes}\n\t\t\t<{index} value=\"0\" />\n\t\t\t\
         <{local} value=\"{numero}\" />\n\t\t\t{genre}\n\t\t\t<textureIndex value=\"{texture}\" />\n\t\t\t\
         <isInOutfit value=\"false\" />\n\t\t</Item>"
    )
}

pub fn boutique(ped: &str, sexe: Sexe, dlc: &str, creature: Option<&str>, composants: &[String], accessoires: &[String]) -> String {
    let personnage = if sexe == Sexe::Homme { "SCR_CHAR_MULTIPLAYER" } else { "SCR_CHAR_MULTIPLAYER_F" };
    let creature = match creature {
        Some(c) => format!("<creatureMetaData>{c}</creatureMetaData>"),
        None => "<creatureMetaData />".into(),
    };
    let bloc = |nom: &str, a: &[String]| {
        let mut s = format!("\t<{nom}>\n");
        for x in a {
            s += "\t\t";
            s += x;
            s += "\n";
        }
        s + &format!("\t</{nom}>\n")
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ShopPedApparel>\n\t<pedName>{ped}</pedName>\n\t\
         <dlcName>{dlc}</dlcName>\n\t<fullDlcName>{ped}_{dlc}</fullDlcName>\n\t<eCharacter>{personnage}</eCharacter>\n\t\
         {creature}\n\t<pedOutfits>\n\t</pedOutfits>\n{}{}</ShopPedApparel>\n",
        bloc("pedComponents", composants),
        bloc("pedProps", accessoires)
    )
}

/// Référence à un vêtement dans `pedalternatevariations.meta`.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Reference {
    pub dlc: String,
    pub composant: u32,
    pub index: u32,
}

/// personnage → (vêtement, variante) → vêtements qui déclenchent la variante.
pub type Alternatives = BTreeMap<String, BTreeMap<(Reference, u32), Vec<Reference>>>;

fn reference(n: Node) -> Option<Reference> {
    Some(Reference {
        dlc: texte(n, "dlcNameHash").to_string(),
        composant: valeur(n, "component")?,
        index: valeur(n, "index")?,
    })
}

pub fn lire_alternatives(chemin: &Path) -> Result<Alternatives> {
    let contenu = std::fs::read_to_string(chemin)?;
    let doc = Document::parse(&contenu).context("XML invalide")?;
    let mut a = Alternatives::new();
    let items = |n: Option<Node<'_, '_>>| -> Vec<roxmltree::NodeId> {
        n.into_iter().flat_map(|n| n.children()).filter(|c| c.has_tag_name("Item")).map(|c| c.id()).collect()
    };
    for ped in items(enfant(doc.root_element(), "peds")) {
        let ped = doc.get_node(ped).unwrap();
        let liste = a.entry(texte(ped, "name").to_ascii_lowercase()).or_default();
        for s in items(enfant(ped, "switches")) {
            let s = doc.get_node(s).unwrap();
            let (Some(r), Some(alt)) = (reference(s), valeur(s, "alt")) else { continue };
            let sources = liste.entry((r, alt)).or_default();
            for x in items(enfant(s, "sourceAssets")) {
                sources.extend(reference(doc.get_node(x).unwrap()));
            }
        }
    }
    Ok(a)
}

pub fn ecrire_alternatives(a: &Alternatives) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<CAlternateVariations>\n  <peds>\n");
    for (ped, liste) in a {
        s += &format!("    <Item>\n      <name>{ped}</name>\n      <switches>\n");
        for ((r, alt), sources) in liste {
            s += &format!(
                "        <Item>\n          <dlcNameHash>{}</dlcNameHash>\n          <component value=\"{}\" />\n          \
                 <index value=\"{}\" />\n          <alt value=\"{alt}\" />\n          <sourceAssets>\n",
                r.dlc, r.composant, r.index
            );
            for x in sources {
                s += &format!(
                    "            <Item>\n              <dlcNameHash>{}</dlcNameHash>\n              \
                     <component value=\"{}\" />\n              <index value=\"{}\" />\n            </Item>\n",
                    x.dlc, x.composant, x.index
                );
            }
            s += "          </sourceAssets>\n        </Item>\n";
        }
        s += "      </switches>\n    </Item>\n";
    }
    s + "  </peds>\n</CAlternateVariations>\n"
}

/// (`collection/vetement`, variante), tel qu'écrit dans le fichier.
pub fn lire_premiere_personne(chemin: &Path) -> Result<Vec<(String, u32)>> {
    let contenu = std::fs::read_to_string(chemin)?;
    let doc = Document::parse(&contenu).context("XML invalide")?;
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name("Item"))
        .filter_map(|n| Some((texte(n, "assetName").to_string(), valeur(n, "alternate")?)))
        .collect())
}

pub fn ecrire_premiere_personne(liste: &[(String, u32)]) -> String {
    let mut s = String::from("<FirstPersonAlternateData>\n  <alternates>\n");
    for (nom, v) in liste {
        s += &format!("    <Item>\n      <assetName>{nom}</assetName>\n      <alternate value=\"{v}\" />\n    </Item>\n");
    }
    s + "  </alternates>\n</FirstPersonAlternateData>\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn article_reprend_les_reglages() {
        let e = Emplacement::Composant(11);
        let o = article(None, e, 3, 1, "CLO_A").replace("<restrictionTags />", "<restrictionTags><Item>TAG</Item></restrictionTags>");
        let n = article(Some(&o), e, 7, 0, "CLO_B");
        assert!(n.contains("TAG") && n.contains("localDrawableIndex value=\"7\"") && n.contains(">CLO_B<"));
        assert!(n.contains("<textureIndex value=\"0\" />") && !n.contains("CLO_A"));
    }
}
