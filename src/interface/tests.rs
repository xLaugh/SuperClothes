//! L'interface est pilotée sans écran, avec un petit pack fabriqué pour l'occasion.

use super::*;
use crate::ymt::{dessin_defaut, Variations};

fn pack_factice(nom: &str, hauts: usize) -> PathBuf {
    let racine = std::env::temp_dir().join(format!("superclothes-ui-{nom}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&racine);
    let stream = racine.join("pack/stream");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(racine.join("pack/fxmanifest.lua"), "fx_version 'cerulean'").unwrap();
    let mut v = Variations { dlc: crate::rsc7::joaat("mp_m_essai"), ..Default::default() };
    v.composants[11] = Some((0..hauts).map(|_| dessin_defaut(false, 1)).collect());
    let base = "mp_m_freemode_01_mp_m_essai";
    std::fs::write(stream.join(format!("{base}.ymt")), v.ecrire()).unwrap();
    for i in 0..hauts {
        // Fichiers volontairement abîmés : l'interface doit le dire et continuer.
        std::fs::write(stream.join(format!("{base}^jbib_{i:03}_u.ydd")), b"chiffre ou abime").unwrap();
        std::fs::write(stream.join(format!("{base}^jbib_diff_{i:03}_a_uni.ytd")), b"RSC7").unwrap();
    }
    racine
}

fn image(ctx: &egui::Context, a: &mut Application, touches: &[(Key, egui::Modifiers)]) {
    let events = touches
        .iter()
        .map(|(key, modifiers)| egui::Event::Key {
            key: *key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: *modifiers,
        })
        .collect();
    let entree = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))),
        events,
        ..Default::default()
    };
    let _ = ctx.run_ui(entree, |ui| a.dessiner(ui));
}

/// Avec l'édition, même quand le logiciel la cache : son code reste ainsi vérifié.
fn ouvrir(ctx: &egui::Context, d: &Path) -> Application {
    let mut a = ouvrir_tel_quel(ctx, d);
    if let Some(s) = &mut a.session {
        (s.edition, s.onglet) = (true, super::fiche::Onglet::Couleurs);
    }
    a
}

fn ouvrir_tel_quel(ctx: &egui::Context, d: &Path) -> Application {
    let mut a = Application::new(ctx, None);
    a.ouvrir(ctx, d);
    for _ in 0..200 {
        image(ctx, &mut a, &[]);
        if a.session.is_some() || a.message.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    a
}

const SANS: egui::Modifiers = egui::Modifiers::NONE;

#[test]
fn trier_au_clavier_puis_retrouver_ses_choix() {
    let d = pack_factice("tri", 5);
    let ctx = egui::Context::default();
    let mut a = ouvrir(&ctx, &d);
    assert_eq!(a.session.as_ref().unwrap().liste.len(), 5);
    // Garder 0, retirer 1, garder 2, puis annuler le dernier choix.
    image(&ctx, &mut a, &[(Key::G, SANS)]);
    image(&ctx, &mut a, &[(Key::R, SANS)]);
    image(&ctx, &mut a, &[(Key::G, SANS)]);
    image(&ctx, &mut a, &[(Key::Z, egui::Modifiers::CTRL)]);
    let s = a.session.as_ref().unwrap();
    assert_eq!((s.compter(Decision::Garder), s.compter(Decision::Retirer), s.actif), (1, 1, 2));
    a.enregistrer();

    let b = ouvrir(&egui::Context::default(), &d);
    let s = b.session.as_ref().unwrap();
    let etats: Vec<_> = s.catalogue.vetements.iter().map(|v| s.choix.de(&v.cle)).collect();
    assert_eq!(etats, [Some(Decision::Garder), Some(Decision::Retirer), None, None, None]);
    assert!(!d.join("pack/superclothes-choix.json").exists(), "rien n'est écrit dans le pack");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn un_fichier_abime_est_signale() {
    let d = pack_factice("abime", 2);
    let ctx = egui::Context::default();
    let mut a = ouvrir(&ctx, &d);
    for _ in 0..200 {
        image(&ctx, &mut a, &[]);
        if a.session.as_ref().unwrap().erreur_apercu.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let e = a.session.as_ref().unwrap().erreur_apercu.clone().unwrap();
    assert!(e.contains("chiffré ou abîmé"), "{e}");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn un_dossier_sans_pack_donne_un_message() {
    let d = std::env::temp_dir().join(format!("superclothes-ui-vide-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let a = ouvrir(&egui::Context::default(), &d);
    assert!(a.session.is_none() && a.message.unwrap().contains("aucun pack"));
    std::fs::remove_dir_all(d).unwrap();
}

/// Une image avec ces événements ; renvoie les éléments cliquables vus par un lecteur d'écran.
fn jouer(ctx: &egui::Context, a: &mut Application, events: Vec<egui::Event>) -> Vec<(String, Rect, bool)> {
    let entree = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))),
        events,
        ..Default::default()
    };
    let sortie = ctx.run_ui(entree, |ui| a.dessiner(ui));
    let arbre = sortie.platform_output.accesskit_update.expect("accessibilité active");
    let elements = arbre.nodes.iter().filter_map(|(_, n)| {
        let b = n.bounds()?;
        let r = Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32));
        Some((n.label().or(n.value())?.to_string(), r, !n.is_disabled()))
    });
    elements.collect()
}

fn bouton(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: SANS }
}

fn cliquer(ctx: &egui::Context, a: &mut Application, nom: &str) {
    // Une fenêtre centrée prend sa place définitive à la troisième image.
    (0..3).for_each(|_| drop(jouer(ctx, a, vec![])));
    let vus = jouer(ctx, a, vec![]);
    let trouve = vus.iter().find(|e| e.0 == nom).or(vus.iter().find(|e| e.0.starts_with(nom)));
    let (_, r, actif) = trouve.unwrap_or_else(|| panic!("« {nom} » absent : {vus:?}"));
    assert!(actif, "« {nom} » est désactivé");
    let p = r.center();
    jouer(ctx, a, vec![egui::Event::PointerMoved(p)]);
    jouer(ctx, a, vec![bouton(p, true)]);
    jouer(ctx, a, vec![bouton(p, false)]);
}

fn tout_decider(ctx: &egui::Context, a: &mut Application, verbe: &str) {
    cliquer(ctx, a, "Tout décider");
    cliquer(ctx, a, &format!("{verbe} tout ce qui est affiché"));
}

fn exporter_a_la_souris(ctx: &egui::Context, a: &mut Application, parent: &Path) -> (PathBuf, usize) {
    cliquer(ctx, a, "Exporter…");
    exporter_ouvert(ctx, a, parent)
}

fn exporter_ouvert(ctx: &egui::Context, a: &mut Application, parent: &Path) -> (PathBuf, usize) {
    a.export.as_mut().unwrap().destination_essai(parent);
    let fond = jouer(ctx, a, vec![]);
    assert!(fond.iter().any(|e| e.0.starts_with("Tout décider") && !e.2), "le fond est neutralisé");
    cliquer(ctx, a, "Exporter ce pack");
    for _ in 0..3000 {
        jouer(ctx, a, vec![]);
        if let Some(r) = a.export.as_ref().unwrap().resultat_essai() {
            cliquer(ctx, a, "Fermer");
            assert!(a.export.is_none());
            return r;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("export trop long");
}

#[test]
fn tout_cliquer_et_exporter() {
    let d = pack_factice("clics", 4);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &d);
    let compte = |a: &Application| {
        let s = a.session.as_ref().unwrap();
        (s.compter(Decision::Garder), s.compter(Decision::Retirer))
    };
    cliquer(&ctx, &mut a, "Garder  (G)");
    cliquer(&ctx, &mut a, "Retirer  (R)");
    assert_eq!(compte(&a), (1, 1));
    cliquer(&ctx, &mut a, "Annuler");
    assert_eq!(compte(&a), (1, 0));
    for (filtre, attendu) in [("Gardés", 1), ("À décider", 3), ("Retirés", 0), ("Tous", 4)] {
        cliquer(&ctx, &mut a, &format!("{filtre} {attendu}"));
        assert_eq!(a.session.as_ref().unwrap().liste.len(), attendu, "{filtre}");
    }
    for (bouton, noir) in [("Thème noir", true), ("Thème blanc", false)] {
        cliquer(&ctx, &mut a, bouton);
        assert_eq!((a.reglages.theme_noir, ctx.theme() == egui::Theme::Dark), (noir, noir));
        assert_eq!(a.session.as_ref().unwrap().demande.unwrap().fond, teinte().studio);
    }
    cliquer(&ctx, &mut a, "Hauts et vestes 0 de");
    cliquer(&ctx, &mut a, "Effacer");
    assert_eq!(compte(&a), (0, 0));
    tout_decider(&ctx, &mut a, "Retirer");
    tout_decider(&ctx, &mut a, "Garder");
    assert_eq!(compte(&a), (4, 0));
    // Les modèles sont abîmés exprès : le contrôle doit le dire.
    let (pack, erreurs) = exporter_a_la_souris(&ctx, &mut a, &d.join("sortie"));
    assert!(pack.join("fxmanifest.lua").is_file() && erreurs > 0);
    // Échap ferme la fenêtre d'export.
    cliquer(&ctx, &mut a, "Exporter…");
    image(&ctx, &mut a, &[(Key::Escape, SANS)]);
    assert!(a.export.is_none());
    std::fs::remove_dir_all(d).unwrap();
}

/// Forme du pointeur une fois la souris posée sur l'élément.
fn pointeur(ctx: &egui::Context, a: &mut Application, nom: &str) -> egui::CursorIcon {
    (0..3).for_each(|_| drop(jouer(ctx, a, vec![])));
    let vus = jouer(ctx, a, vec![]);
    let p = vus.iter().find(|e| e.0.starts_with(nom)).unwrap_or_else(|| panic!("« {nom} » absent : {vus:?}")).1.center();
    jouer(ctx, a, vec![egui::Event::PointerMoved(p)]);
    let entree =
        egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), ..Default::default() };
    ctx.run_ui(entree, |ui| a.dessiner(ui)).platform_output.cursor_icon
}

#[test]
fn trier_et_exporter_des_tatouages() {
    use crate::allegement::tests::{bruit, ytd};
    use crate::texture::Codage;
    let d = pack_factice("images", 1);
    let image_ = ytd(64, 64, Codage::Bgrx, 1, &bruit(64 * 64 * 4));
    // Le même tatouage dans deux packs, et un rouge à lèvres en deux versions.
    std::fs::create_dir_all(d.join("zautre/stream")).unwrap();
    std::fs::write(d.join("zautre/fxmanifest.lua"), "fx_version 'cerulean'").unwrap();
    for p in ["pack", "zautre"] {
        std::fs::write(d.join(p).join("stream/mp_vinewood_tat_000.ytd"), &image_).unwrap();
        std::fs::write(d.join(p).join("stream/mp_fm_faov_lips_000.ytd"), [&image_[..], p.as_bytes()].concat()).unwrap();
    }
    std::fs::write(d.join("zautre/stream/sugarskull_000.ytd"), &image_).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &d);
    let liste = |a: &Application| a.session.as_ref().unwrap().liste.len();
    for nom in ["Thème noir", "Tatouages, ", "Hauts et vestes 0 de", "Tous les packs"] {
        assert_eq!(pointeur(&ctx, &mut a, nom), egui::CursorIcon::PointingHand, "{nom}");
    }
    cliquer(&ctx, &mut a, "Rouges à lèvres, ");
    assert_eq!(liste(&a), 2, "deux versions différentes");
    tout_decider(&ctx, &mut a, "Garder");
    // Le tatouage se trie une seule fois, depuis un personnage comme depuis l'autre.
    cliquer(&ctx, &mut a, "Tatouages, ");
    cliquer(&ctx, &mut a, "Femme");
    assert_eq!(liste(&a), 1);
    for _ in 0..500 {
        jouer(&ctx, &mut a, vec![]);
        if a.session.as_ref().unwrap().apercu.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(a.session.as_ref().unwrap().erreur_apercu.is_none() && a.session.as_ref().unwrap().apercu.is_some());
    cliquer(&ctx, &mut a, "Garder  (G)");
    cliquer(&ctx, &mut a, "Fichier");
    assert_eq!(pointeur(&ctx, &mut a, "Ne jamais alléger cette image"), egui::CursorIcon::PointingHand);
    a.enregistrer();
    let noms = |p: &Path| {
        let mut f: Vec<_> = std::fs::read_dir(p).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        f.sort();
        f
    };
    cliquer(&ctx, &mut a, "Exporter…");
    for nom in ["Un seul pack", "Exporter aussi les tatouages"] {
        assert_eq!(pointeur(&ctx, &mut a, nom), egui::CursorIcon::PointingHand, "{nom}");
    }
    // Sans aucun vêtement gardé, les images seules font un pack valable.
    let (pack, erreurs) = exporter_ouvert(&ctx, &mut a, &d.join("s1"));
    assert_eq!(erreurs, 0);
    assert_eq!(noms(&pack.join("stream/images")), ["mp_fm_faov_lips_000.ytd", "mp_vinewood_tat_000.ytd"]);
    assert_eq!(std::fs::read(pack.join("stream/images/mp_vinewood_tat_000.ytd")).unwrap(), image_);
    cliquer(&ctx, &mut a, "Exporter…");
    cliquer(&ctx, &mut a, "Un pack par pack d'origine, sans trous");
    cliquer(&ctx, &mut a, "Exporter aussi les tatouages");
    let (pack, erreurs) = exporter_ouvert(&ctx, &mut a, &d.join("s2"));
    assert_eq!(erreurs, 0);
    assert_eq!(noms(&pack.join("pack/stream/images")), ["mp_fm_faov_lips_000.ytd", "mp_vinewood_tat_000.ytd"]);
    assert_eq!(noms(&pack.join("zautre/stream/images")), ["sugarskull_000.ytd"]);
    std::fs::remove_dir_all(d).unwrap();
}

/// Un pack dont le premier haut a une texture brute de plus de 16 Mo.
#[test]
fn comparer_puis_exporter_en_allegeant() {
    use crate::allegement::tests::{bruit, ytd};
    use crate::texture::Codage;
    let d = pack_factice("allege", 2);
    let base = "mp_m_freemode_01_mp_m_essai^jbib_diff";
    let stream = d.join("pack/stream");
    let gros: Vec<u8> = bruit(64).repeat(2048 * 2560 * 4 / 64);
    std::fs::write(stream.join(format!("{base}_000_a_uni.ytd")), ytd(2048, 2560, Codage::Bgrx, 1, &gros)).unwrap();
    std::fs::write(stream.join(format!("{base}_001_a_uni.ytd")), ytd(512, 512, Codage::Bgrx, 1, &gros[..1 << 20])).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &d);
    for _ in 0..500 {
        jouer(&ctx, &mut a, vec![]);
        if !a.session.as_ref().unwrap().poids.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cliquer(&ctx, &mut a, "Lourds");
    assert_eq!(a.session.as_ref().unwrap().liste, [0]);
    assert!(jouer(&ctx, &mut a, vec![]).iter().any(|e| e.0.starts_with("À alléger : 32 Mo")));
    cliquer(&ctx, &mut a, "Tous 2");
    cliquer(&ctx, &mut a, "Fichier");
    cliquer(&ctx, &mut a, "Voir l'effet de l'allègement");
    jouer(&ctx, &mut a, vec![]);
    assert_eq!(a.session.as_ref().unwrap().demande.unwrap().comparer, Some(Niveau::Tous));
    cliquer(&ctx, &mut a, "Réduire aussi l'image");
    jouer(&ctx, &mut a, vec![]);
    assert_eq!(a.session.as_ref().unwrap().demande.unwrap().comparer, Some(Niveau::Reduits));
    cliquer(&ctx, &mut a, "Ne jamais alléger ce vêtement");
    assert_eq!(a.session.as_ref().unwrap().choix.intacts.len(), 1);
    cliquer(&ctx, &mut a, "Ne jamais alléger ce vêtement");
    assert!(a.session.as_ref().unwrap().choix.intacts.is_empty());
    cliquer(&ctx, &mut a, "Voir l'effet de l'allègement");
    jouer(&ctx, &mut a, vec![]);
    assert_eq!(a.session.as_ref().unwrap().demande.unwrap().comparer, None);
    tout_decider(&ctx, &mut a, "Garder");
    for (i, (nom, niveau, attendu)) in
        [("Fichiers lourds", Niveau::Signales, [4, 1]), ("Tous les fichiers", Niveau::Tous, [4, 0]), ("Non", Niveau::Aucun, [32, 1])].into_iter().enumerate()
    {
        cliquer(&ctx, &mut a, "Exporter…");
        cliquer(&ctx, &mut a, "Tous, images réduites");
        cliquer(&ctx, &mut a, nom);
        assert_eq!(a.export.as_ref().unwrap().niveau_essai(), niveau);
        image(&ctx, &mut a, &[(Key::Escape, SANS)]);
        cliquer(&ctx, &mut a, "Exporter…");
        cliquer(&ctx, &mut a, nom);
        let (pack, _) = exporter_ouvert(&ctx, &mut a, &d.join(format!("sortie{i}")));
        let mo = [0, 1].map(|n| {
            let f = pack.join(format!("stream/mp_m_freemode_01_mp_m_mes_vetements/mp_m_freemode_01_mp_m_mes_vetements^jbib_diff_{n:03}_a_uni.ytd"));
            crate::allegement::peser(&f).unwrap().textures >> 20
        });
        assert_eq!(mo, attendu, "{nom}");
        assert_eq!(pack.join("allegement.csv").is_file(), niveau != Niveau::Aucun);
    }
    // Les packs d'origine n'ont pas bougé.
    assert_eq!(crate::allegement::peser(&stream.join(format!("{base}_000_a_uni.ytd"))).unwrap().textures >> 20, 32);
    std::fs::remove_dir_all(d).unwrap();
}

/// Attend qu'une condition soit vraie en laissant vivre l'interface.
fn attendre(ctx: &egui::Context, a: &mut Application, quoi: &str, f: impl Fn(&Session) -> bool) {
    for _ in 0..800 {
        jouer(ctx, a, vec![]);
        if f(a.session.as_ref().unwrap()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("jamais obtenu : {quoi}");
}

#[test]
fn modifier_puis_exporter() {
    use crate::allegement::tests::ytd;
    use crate::texture::{ouvrir_ytd, Codage};
    let d = pack_factice("retouche", 1);
    let stream = d.join("pack/stream");
    let gris = |v: u8| ytd(64, 64, Codage::Bgra, 1, &[v, v, v, 255].repeat(64 * 64));
    let haut = stream.join("mp_m_freemode_01_mp_m_essai^jbib_diff_000_a_uni.ytd");
    let tatouage = stream.join("mp_vinewood_tat_000.ytd");
    std::fs::write(&haut, gris(40)).unwrap();
    std::fs::write(&tatouage, gris(90)).unwrap();
    let originaux = [&haut, &tatouage].map(|f| std::fs::read(f).unwrap());
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &d);
    let nombre = |a: &Application| a.session.as_ref().unwrap().entrees(0).len();

    cliquer(&ctx, &mut a, "Ajouter une variante");
    assert_eq!((nombre(&a), a.session.as_ref().unwrap().texture), (2, 1));
    cliquer(&ctx, &mut a, "Bleu");
    assert!(a.session.as_ref().unwrap().entrees(0)[0].retouche.is_none(), "l'original reste tel quel");
    cliquer(&ctx, &mut a, "Modifiés 1");
    assert_eq!(a.session.as_ref().unwrap().liste, [0]);
    cliquer(&ctx, &mut a, "Tous 1");
    // Supprimer, puis annuler : la variante revient avec sa couleur.
    a.session.as_mut().unwrap().texture = 1;
    cliquer(&ctx, &mut a, "Supprimer");
    assert_eq!(nombre(&a), 1);
    cliquer(&ctx, &mut a, "Annuler");
    assert_eq!(nombre(&a), 2);
    cliquer(&ctx, &mut a, "Garder  (G)");

    // Le tatouage : pas de variante, mais une image retouchée dans un autre logiciel.
    cliquer(&ctx, &mut a, "Tatouages, ");
    attendre(&ctx, &mut a, "aperçu du tatouage", |s| s.apercu.is_some() && s.erreur_apercu.is_none());
    assert!(!jouer(&ctx, &mut a, vec![]).iter().any(|e| e.0 == "Ajouter une variante"));
    let s = a.session.as_mut().unwrap();
    let i = s.courant().unwrap();
    let e = s.entrees(i).remove(0);
    let nom = s.sortir_image(i, &e).unwrap();
    let png = s.retouches.read().unwrap().dossier.join(nom);
    assert_eq!(image::open(&png).unwrap().into_rgba8().get_pixel(5, 5).0, [90, 90, 90, 255]);
    let avant = a.session.as_ref().unwrap().version((i, 0));
    std::thread::sleep(Duration::from_millis(20));
    // Deux moitiés de couleurs différentes, dans une autre taille que l'original.
    image::RgbaImage::from_fn(128, 128, |x, _| image::Rgba(if x < 64 { [200, 30, 30, 255] } else { [30, 30, 200, 255] })).save(&png).unwrap();
    attendre(&ctx, &mut a, "image relue toute seule", |s| s.version((i, 0)) != avant);

    // Choisir le rouge en cliquant sur la moitié gauche, puis ne recolorer que lui.
    cliquer(&ctx, &mut a, "Une seule couleur");
    assert!(a.session.as_ref().unwrap().pipette);
    jouer(&ctx, &mut a, vec![]);
    a.session.as_mut().unwrap().pointer(Some([200, 30, 30]));
    cliquer(&ctx, &mut a, "Bleu");
    cliquer(&ctx, &mut a, "Garder  (G)");
    a.enregistrer();

    // Tout est retrouvé à la réouverture, puis exporté.
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &d);
    assert_eq!(nombre(&a), 2);
    cliquer(&ctx, &mut a, "Exporter…");
    assert!(jouer(&ctx, &mut a, vec![]).iter().any(|e| e.0.contains("2 avec vos modifications")));
    let (pack, _) = exporter_ouvert(&ctx, &mut a, &d.join("sortie"));
    let base = "mp_m_freemode_01_mp_m_mes_vetements";
    let sortie = pack.join("stream").join(base);
    assert_eq!(std::fs::read(sortie.join(format!("{base}^jbib_diff_000_a_uni.ytd"))).unwrap(), originaux[0]);
    let px = |f: &Path, x: usize| {
        let t = ouvrir_ytd(f, 64).unwrap();
        assert_eq!((t.largeur, t.hauteur), (64, 64));
        let p = &t.image.rgba[(32 * 64 + x) * 4..];
        [p[0], p[1], p[2], p[3]]
    };
    assert_eq!(px(&sortie.join(format!("{base}^jbib_diff_000_b_uni.ytd")), 5), [38, 84, 140, 255]);
    let t = pack.join("stream/images/mp_vinewood_tat_000.ytd");
    let (gauche, droite) = (px(&t, 10), px(&t, 54));
    assert!(gauche[2] > gauche[0], "le rouge est devenu bleu : {gauche:?}");
    assert_eq!(droite, [30, 30, 200, 255], "l'autre couleur ne bouge pas");
    let ymt = crate::ymt::Variations::ouvrir(&sortie.with_extension("ymt")).or_else(|_| crate::ymt::Variations::ouvrir(&pack.join(format!("stream/{base}.ymt")))).unwrap();
    assert_eq!(ymt.composants[11].as_ref().unwrap()[0].textures.len(), 2);
    let meta = std::fs::read_to_string(pack.join(format!("{base}_shop.meta"))).unwrap();
    assert_eq!(meta.matches("<uniqueNameHash>").count(), 2);
    // Rien n'a changé ni n'a été ajouté dans le pack d'origine.
    assert_eq!([&haut, &tatouage].map(|f| std::fs::read(f).unwrap()), originaux);
    assert_eq!(std::fs::read_dir(&stream).unwrap().count(), 4);
    std::fs::remove_dir_all(d).unwrap();
}

/// Un vêtement qui remplace celui du jeu : la variante entre dans la fiche du pack, ou devient un vêtement ajouté.
#[test]
fn variante_sur_un_remplacement() {
    use crate::allegement::tests::ytd;
    use crate::texture::Codage;
    let d = pack_factice("remplacement", 1);
    let stream = d.join("pack/stream");
    let base = "mp_m_freemode_01";
    for f in std::fs::read_dir(&stream).unwrap() {
        std::fs::remove_file(f.unwrap().path()).unwrap();
    }
    // La fiche annonce trois textures, le pack n'en fournit qu'une.
    let mut v = Variations::default();
    v.composants[11] = Some(vec![dessin_defaut(false, 2), dessin_defaut(false, 3)]);
    std::fs::write(stream.join(format!("{base}.ymt")), v.ecrire()).unwrap();
    std::fs::write(stream.join(format!("{base}^jbib_001_u.ydd")), b"abime").unwrap();
    std::fs::write(stream.join(format!("{base}^jbib_diff_001_a_uni.ytd")), ytd(64, 64, Codage::Bgra, 1, &[40, 40, 40, 255].repeat(4096))).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &d);
    assert!(a.session.as_ref().unwrap().catalogue.vetements[0].remplace);
    cliquer(&ctx, &mut a, "Ajouter une variante");
    assert_eq!(a.session.as_ref().unwrap().entrees(0)[1].index, 3, "après celles que la fiche annonce");
    cliquer(&ctx, &mut a, "Rouge");
    cliquer(&ctx, &mut a, "Garder  (G)");
    cliquer(&ctx, &mut a, "Exporter…");
    cliquer(&ctx, &mut a, "Un pack par pack d'origine, mêmes numéros");
    let (pack, _) = exporter_ouvert(&ctx, &mut a, &d.join("s1"));
    let sortie = pack.join("pack/stream");
    let fiche = Variations::ouvrir(&sortie.join(format!("{base}.ymt"))).unwrap();
    let nombres: Vec<_> = fiche.composants[11].as_ref().unwrap().iter().map(|d| d.textures.len()).collect();
    assert_eq!(nombres, [2, 4]);
    let t = crate::texture::ouvrir_ytd(&sortie.join(format!("{base}/{base}^jbib_diff_001_d_uni.ytd")), 64).unwrap();
    assert!(t.image.rgba[0] > 120 && t.image.rgba[1] < 60);
    cliquer(&ctx, &mut a, "Exporter…");
    let (pack, _) = exporter_ouvert(&ctx, &mut a, &d.join("s2"));
    let complet = "mp_m_freemode_01_mp_m_mes_vetements";
    assert!(pack.join(format!("stream/{complet}/{complet}^jbib_diff_000_b_uni.ytd")).is_file());
    std::fs::remove_dir_all(d).unwrap();
}

/// Retirer la variante b d'un vêtement qui en a trois, puis exporter dans chaque mode.
#[test]
fn retirer_une_variante_du_pack() {
    use crate::allegement::tests::ytd;
    use crate::texture::{ouvrir_ytd, Codage};
    for remplace in [false, true] {
        let d = pack_factice(if remplace { "retrait-base" } else { "retrait" }, 1);
        let stream = d.join("pack/stream");
        for f in std::fs::read_dir(&stream).unwrap() {
            std::fs::remove_file(f.unwrap().path()).unwrap();
        }
        let (base, dlc) = match remplace {
            true => ("mp_m_freemode_01", 0),
            false => ("mp_m_freemode_01_mp_m_essai", crate::rsc7::joaat("mp_m_essai")),
        };
        let mut v = Variations { dlc, ..Default::default() };
        v.composants[11] = Some(vec![dessin_defaut(false, 3)]);
        std::fs::write(stream.join(format!("{base}.ymt")), v.ecrire()).unwrap();
        std::fs::write(stream.join(format!("{base}^jbib_000_u.ydd")), b"abime").unwrap();
        for (l, g) in [("a", 40), ("b", 120), ("c", 200)] {
            let octets = ytd(64, 64, Codage::Bgra, 1, &[g, g, g, 255].repeat(4096));
            std::fs::write(stream.join(format!("{base}^jbib_diff_000_{l}_uni.ytd")), octets).unwrap();
        }
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut a = ouvrir(&ctx, &d);
        let retirees = |a: &Application| a.session.as_ref().unwrap().entrees(0).iter().map(|e| e.retiree).collect::<Vec<_>>();

        // La première retirée : une autre représente le vêtement. La dernière ne se retire pas.
        cliquer(&ctx, &mut a, "Retirer la variante");
        cliquer(&ctx, &mut a, "Variante b");
        cliquer(&ctx, &mut a, "Retirer la variante");
        assert_eq!((retirees(&a), a.session.as_ref().unwrap().premiere(0)), (vec![true, true, false], 2));
        cliquer(&ctx, &mut a, "Variante c");
        assert!(jouer(&ctx, &mut a, vec![]).iter().any(|e| e.0 == "Retirer la variante" && !e.2));
        a.session.as_mut().unwrap().basculer_variante();
        assert_eq!(retirees(&a), [true, true, false]);
        cliquer(&ctx, &mut a, "Variante a");
        cliquer(&ctx, &mut a, "Remettre");
        assert_eq!(retirees(&a), [false, true, false]);
        // Recolorer une variante retirée ne la remet pas ; remise, elle garde sa couleur.
        cliquer(&ctx, &mut a, "Variante b");
        cliquer(&ctx, &mut a, "Rouge");
        assert_eq!(retirees(&a), [false, true, false]);
        cliquer(&ctx, &mut a, "Remettre");
        assert!(a.session.as_ref().unwrap().entrees(0)[1].retouche.is_some());
        cliquer(&ctx, &mut a, "Annuler");
        cliquer(&ctx, &mut a, "Original");
        assert_eq!(retirees(&a), [false, true, false]);
        cliquer(&ctx, &mut a, "Garder  (G)");
        a.enregistrer();

        // Retrouvé à la réouverture.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut a = ouvrir(&ctx, &d);
        assert_eq!(retirees(&a), [false, true, false]);
        let complet = "mp_m_freemode_01_mp_m_mes_vetements";
        for (k, (mode, attendu)) in [
            ("Un seul pack", vec![40, 200]),
            ("Un pack par pack d'origine, sans trous", vec![40, 200]),
            // Ici la lettre b reste, avec l'image de a : les tenues enregistrées en c ne bougent pas.
            ("Un pack par pack d'origine, mêmes numéros", vec![40, 40, 200]),
        ]
        .into_iter()
        .enumerate()
        {
            cliquer(&ctx, &mut a, "Exporter…");
            cliquer(&ctx, &mut a, mode);
            let (pack, _) = exporter_ouvert(&ctx, &mut a, &d.join(format!("s{k}")));
            let (sortie, nom) = if k == 0 { (pack.join("stream"), complet) } else { (pack.join("pack/stream"), base) };
            let fiche = Variations::ouvrir(&sortie.join(format!("{nom}.ymt"))).unwrap();
            assert_eq!(fiche.composants[11].as_ref().unwrap()[0].textures.len(), attendu.len(), "{mode}");
            let gris: Vec<u8> = ["a", "b", "c", "d"]
                .iter()
                .map(|l| sortie.join(format!("{nom}/{nom}^jbib_diff_000_{l}_uni.ytd")))
                .filter(|f| f.is_file())
                .map(|f| ouvrir_ytd(&f, 64).unwrap().image.rgba[0])
                .collect();
            assert_eq!(gris, attendu, "{mode}, remplacement : {remplace}");
        }
        // Une quatrième image, que la fiche n'annonce pas : seule gardée, elle ne donnerait rien en jeu.
        std::fs::copy(stream.join(format!("{base}^jbib_diff_000_a_uni.ytd")), stream.join(format!("{base}^jbib_diff_000_d_uni.ytd"))).unwrap();
        let a = ouvrir(&ctx, &d.join("pack"));
        let s = a.session.as_ref().unwrap();
        let cle = &s.catalogue.vetements[0].cle;
        (0..3).for_each(|k| s.retouches.write().unwrap().ecarter(cle, k, true));
        let o = crate::export::Options {
            parent: d.join("s"),
            nom: "essai".into(),
            mode: crate::export::Mode::Fusion,
            inclure_indecis: true,
            autres_fichiers: false,
            allegement: Niveau::Aucun,
        };
        let plan = crate::export::preparer(&s.catalogue, &s.choix, &s.retouches.read().unwrap(), &o).unwrap();
        assert_eq!(plan.gardes, 0);
        assert!(plan.avertissements.iter().any(|x| x.contains("aucune variante gardée")));
        std::fs::remove_dir_all(d).unwrap();
    }
}

/// La barre du logiciel remplace celle de Windows : ses boutons doivent marcher, même pendant un export.
#[test]
fn commandes_de_la_fenetre() {
    let d = pack_factice("fenetre", 1);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &d);
    let commandes = |a: &mut Application, p: egui::Pos2, clics: &[bool]| {
        let mut vues = Vec::new();
        let suite = std::iter::once(egui::Event::PointerMoved(p)).chain(clics.iter().map(|c| bouton(p, *c)));
        for e in suite {
            let entree = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))),
                events: vec![e],
                ..Default::default()
            };
            let s = ctx.run_ui(entree, |ui| a.dessiner(ui));
            vues.extend(s.viewport_output.into_values().flat_map(|v| v.commands));
        }
        vues
    };
    use egui::ViewportCommand as V;
    for export in [false, true] {
        if export {
            cliquer(&ctx, &mut a, "Exporter…");
        }
        for (nom, attendu) in [("Réduire la fenêtre", V::Minimized(true)), ("Agrandir la fenêtre", V::Maximized(true)), ("Fermer SuperClothes", V::Close)] {
            (0..3).for_each(|_| drop(jouer(&ctx, &mut a, vec![])));
            let p = jouer(&ctx, &mut a, vec![]).iter().find(|e| e.0 == nom).unwrap().1.center();
            assert!(commandes(&mut a, p, &[true, false]).contains(&attendu), "{nom}, export : {export}");
        }
        // Double-clic dans le vide de la barre.
        let vide = pos2(720.0, 40.0);
        (0..60).for_each(|_| drop(jouer(&ctx, &mut a, vec![])));
        assert!(commandes(&mut a, vide, &[true, false, true, false]).contains(&V::Maximized(true)), "export : {export}");
    }
    assert!(commandes(&mut a, pos2(1.0, 450.0), &[true, false]).contains(&V::BeginResize(egui::ResizeDirection::West)));
    let coin = commandes(&mut a, pos2(1398.0, 2.0), &[true]);
    assert!(!coin.iter().any(|c| matches!(c, V::BeginResize(_))), "le coin appartient au bouton Fermer");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn parametres_et_mise_a_jour_prete() {
    use super::parametres::EtatMaj;
    let d = pack_factice("parametres", 2);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &d);
    let vu = |a: &mut Application, nom: &str| jouer(&ctx, a, vec![]).iter().any(|e| e.0.contains(nom));
    assert!(!vu(&mut a, "Mettre à jour"));
    cliquer(&ctx, &mut a, "Paramètres");
    for nom in [crate::maj::VERSION, "Fait avec", "Laugh", "github.com/xLaugh/SuperClothes", "Licence GPL 3"] {
        assert!(vu(&mut a, nom), "{nom}");
    }
    // Le fond ne répond plus : G ne garde rien.
    image(&ctx, &mut a, &[(Key::G, SANS)]);
    assert_eq!(a.session.as_ref().unwrap().compter(Decision::Garder), 0);
    cliquer(&ctx, &mut a, "Noir");
    assert!(a.reglages.theme_noir);
    cliquer(&ctx, &mut a, "Installer les nouvelles versions toutes seules");
    assert!(a.reglages.maj_manuelle);
    a.maj.etat = EtatMaj::Echec("pas de réseau".into());
    assert!(vu(&mut a, "pas de réseau"));
    cliquer(&ctx, &mut a, "Fermer");
    assert!(!a.parametres && !vu(&mut a, "Fait avec"));
    a.maj.etat = EtatMaj::Prete("9.9.9".into());
    assert!(vu(&mut a, "Mettre à jour"));
    std::fs::remove_dir_all(d).unwrap();
}

/// Cliquer dans la vue donne la couleur du pack sous la souris.
#[test]
fn reglages_a_cote_du_programme_portable() {
    let d = std::env::temp_dir().join(format!("superclothes-portable-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let exe = d.join("superclothes.exe");
    assert_eq!(super::reglages_portables(&exe), None);
    std::fs::write(d.join("portable.txt"), "").unwrap();
    assert_eq!(super::reglages_portables(&exe), Some(d.join("reglages.json")));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn edition_cachee() {
    let d = pack_factice("edition-cachee", 1);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir_tel_quel(&ctx, &d);
    (0..3).for_each(|_| drop(jouer(&ctx, &mut a, vec![])));
    let vus = jouer(&ctx, &mut a, vec![]);
    let present = |nom: &str| vus.iter().any(|e| e.0 == nom);
    for nom in ["Couleurs", "Ajouter une variante", "Rouge"] {
        assert!(!present(nom), "{nom}");
    }
    // « Image » reste une ligne d'informations, mais n'est plus un onglet à côté de « Fichier ».
    let onglets = vus.iter().find(|e| e.0 == "Fichier").unwrap().1;
    assert!(!vus.iter().any(|e| e.0 == "Image" && e.1.y_range().intersects(onglets.y_range())));
    assert!(present("Fichier") && present("Retirer la variante"), "{vus:?}");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn pipette_dans_la_vue() {
    use crate::allegement::tests::ytd;
    use crate::texture::Codage;
    let d = pack_factice("pipette", 1);
    std::fs::write(d.join("pack/stream/mp_vinewood_tat_000.ytd"), ytd(64, 64, Codage::Bgra, 1, &[10, 20, 220, 255].repeat(4096))).unwrap();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &d);
    cliquer(&ctx, &mut a, "Tatouages, ");
    attendre(&ctx, &mut a, "aperçu", |s| s.apercu.is_some());
    cliquer(&ctx, &mut a, "Une seule couleur");
    let p = pos2(1180.0, 260.0);
    jouer(&ctx, &mut a, vec![egui::Event::PointerMoved(p)]);
    jouer(&ctx, &mut a, vec![bouton(p, true)]);
    jouer(&ctx, &mut a, vec![bouton(p, false)]);
    attendre(&ctx, &mut a, "couleur pointée", |s| !s.pipette);
    let s = a.session.as_ref().unwrap();
    let r = s.entrees(s.courant().unwrap())[0].retouche.clone().unwrap();
    assert_eq!(r.couleurs.cible.unwrap().couleur, [220, 20, 10]);
    std::fs::remove_dir_all(d).unwrap();
}

/// Sur de vrais packs : `SUPERCLOTHES_PACKS` (lu) et `SUPERCLOTHES_SORTIE` (dossier d'essai).
#[test]
#[ignore = "demande de vrais packs"]
fn vrais_packs() {
    let [packs, sortie] = ["SUPERCLOTHES_PACKS", "SUPERCLOTHES_SORTIE"].map(|v| PathBuf::from(std::env::var_os(v).unwrap()));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut a = ouvrir(&ctx, &packs);
    // Choix en mémoire seulement, pour ne pas toucher au tri en cours.
    let s = a.session.as_mut().unwrap();
    s.choix = Choix::charger(&sortie);
    s.recompter();
    cliquer(&ctx, &mut a, "Chapeaux, ");
    for _ in 0..500 {
        jouer(&ctx, &mut a, vec![]);
        if a.session.as_ref().unwrap().vue.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let avant = a.session.as_ref().unwrap().vue.expect("modèle affiché");
    let p = pos2(1150.0, 400.0);
    jouer(&ctx, &mut a, vec![egui::Event::PointerMoved(p), bouton(p, true)]);
    jouer(&ctx, &mut a, vec![egui::Event::PointerMoved(p + vec2(80.0, 30.0))]);
    jouer(&ctx, &mut a, vec![bouton(p + vec2(80.0, 30.0), false)]);
    let apres = a.session.as_ref().unwrap().vue.unwrap();
    assert!(avant.lacet != apres.lacet && avant.tangage != apres.tangage, "glisser fait tourner");
    // Agrandir la fenêtre : ce que l'on a réglé reste, le cadrage automatique suit.
    let a_la_taille = |a: &mut Application, l: f32, h: f32| {
        let ecran = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(l, h)));
        for _ in 0..40 {
            let _ = ctx.run_ui(egui::RawInput { screen_rect: ecran, ..Default::default() }, |ui| a.dessiner(ui));
            std::thread::sleep(Duration::from_millis(10));
        }
        a.session.as_ref().unwrap().vue
    };
    assert_eq!(a_la_taille(&mut a, 1100.0, 700.0), Some(apres));
    cliquer(&ctx, &mut a, "Recadrer");
    let grand = a_la_taille(&mut a, 1400.0, 900.0);
    let petit = a_la_taille(&mut a, 1100.0, 640.0);
    assert!(grand.is_some() && petit.is_some() && grand != petit);
    cliquer(&ctx, &mut a, "Variante b");
    assert_eq!(a.session.as_ref().unwrap().texture, 1);
    tout_decider(&ctx, &mut a, "Garder");
    let n = a.session.as_ref().unwrap().compter(Decision::Garder);
    let (pack, erreurs) = exporter_a_la_souris(&ctx, &mut a, &sortie);
    println!("{n} gardés, {}", pack.display());
    assert!(n > 0 && erreurs == 0);
}
