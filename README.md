# SuperClothes

Un logiciel Windows gratuit pour trier les vêtements de packs FiveM. On voit chaque vêtement en 3D, on garde ou on retire, et il exporte un pack propre avec ce qui reste.

![SuperClothes : la liste des hauts, certains gardés, d'autres retirés, et une veste en 3D à droite](docs/capture.png)

- Ouvre plusieurs packs à la fois et montre vêtements, tatouages et maquillages.
- Retire un vêtement entier, ou seulement une de ses variantes.
- Peut garder les mêmes numéros, pour que les tenues enregistrées des joueurs restent justes.
- Repère les textures de plus de 16 Mo que FiveM signale, et les allège si on le demande.
- Lit seulement les packs d'origine. Chaque export va dans un nouveau dossier, puis il est relu et contrôlé.

## Télécharger

Sur la page [Releases](https://github.com/xLaugh/SuperClothes/releases/latest), deux fichiers au choix. Aucun ne s'installe.

| Fichier | Réglages (thème, dernier dossier) |
| --- | --- |
| `superclothes.exe` | rangés dans Windows, `%APPDATA%\SuperClothes` |
| `superclothes-portable.zip` | gardés à côté du programme, pratique sur une clé USB |

Windows peut afficher un avertissement au premier lancement, car le logiciel n'est pas signé : « Informations complémentaires », puis « Exécuter quand même ».

## Commencer

1. « Ouvrir un dossier… » : un pack seul, ou un dossier qui en contient plusieurs. Il faut les décompresser avant, les `.zip` sont ignorés.
2. **G** pour garder, **R** pour retirer. Le vêtement suivant arrive tout seul.
3. « Exporter… », puis essayer le pack sur un serveur de test avant la production.

La lune ou le soleil change de thème. L'engrenage ouvre les paramètres.

## Trier

| Geste | Effet |
| --- | --- |
| G | garder, puis passer au suivant |
| R | retirer, puis passer au suivant |
| Retour arrière | effacer le choix |
| Flèches | changer de vêtement |
| Page haut, Page bas | changer de texture |
| Ctrl + clic, Maj + clic, Ctrl+A | choisir plusieurs vêtements |
| Suppr | retirer la variante affichée, ou la remettre |
| Ctrl+Z | annuler |
| Glisser, molette, clic droit, double-clic | tourner, zoomer, déplacer, recadrer |

Les choix sont enregistrés au fur et à mesure dans `superclothes-choix.json`, dans le dossier ouvert
(ou à côté du pack si un seul pack est ouvert).

## Modifier

Tout se passe à droite, sous le vêtement choisi. Le résultat se voit aussitôt, et « Avant / après », sur la vue, le compare au pack.

- **Variantes** : toutes les textures du vêtement. Les lettres bleues sont celles que vous avez modifiées. Un tatouage ou un maquillage n'a qu'une image.
- **Retirer une variante** : « Retirer la variante » barre celle qui est affichée, « Remettre » la rend. Elle n'est plus exportée, et il en reste toujours au moins une. Avec « Un seul pack » ou « sans trous », les lettres suivantes descendent. Avec « mêmes numéros », la lettre reste et montre la première variante gardée, pour que les tenues enregistrées ne changent pas. C'est aussi le cas d'un vêtement qui remplace celui du jeu quand son pack ne fournit pas toutes ses textures.
- **Fichier** : pack d'origine, poids, effet de l'allègement.

Ctrl+Z annule, « Original » efface tout pour cette texture, le filtre « Modifiés » retrouve ce qui a changé.

Les packs d'origine ne changent pas : les réglages vont dans `superclothes-retouches.json` et les images dans le dossier `superclothes-retouches`, à côté des choix.
Ils sont appliqués à l'export, aux éléments gardés. Une image supprimée de ce dossier arrête l'export avec un message.

## Tatouages et maquillages

Ils ont leur rubrique sous les types de vêtements, et se trient avec les mêmes touches. Le rangement se fait d'après le nom du fichier.

- Une image présente à l'identique dans plusieurs packs n'apparaît qu'une fois.
- Elle est montrée à plat sur une couleur de peau : les packs ne contiennent ni visage ni corps où la poser.
- Elle remplace l'image du jeu qui porte le même nom. Retirée, celle de GTA revient.
- Lèvres, joues, sourcils, barbes et cheveux ont une couleur brute : en jeu, le joueur choisit la teinte.
- À l'export, celles que l'on garde vont dans `stream/images`. Une case ajoute celles sans décision.
- Un pack qui déclare ses propres tatouages (`PED_OVERLAY_FILE`) est signalé : l'export ne reprend pas cette déclaration.

## Numéros des vêtements

Une tenue enregistrée retient un numéro de vêtement. Retirer un vêtement peut donc décaler les suivants.

| Mode d'export | Numéros | Tenues enregistrées |
| --- | --- | --- |
| Un seul pack | tout repart de 0, dans une nouvelle collection | à refaire |
| Un pack par pack d'origine, sans trous | les numéros qui suivent un retrait descendent | fausses après chaque retrait |
| Un pack par pack d'origine, mêmes numéros | inchangés, un modèle invisible occupe la place | restent justes |

Dans tous les cas, `correspondance.csv` donne l'ancien et le nouveau numéro. Au-delà de 128 vêtements
d'un même type, l'export crée plusieurs collections.

Un export « un pack par pack d'origine » contient plusieurs ressources : sur le serveur, nommer son dossier entre crochets, par exemple `[mes_vetements]`, sinon FiveM ne les trouve pas.

Un pack exporté remplace les packs d'origine : ne pas démarrer les deux en même temps avec les mêmes noms de collection.

## Alléger les textures

Facultatif, et seulement dans le pack exporté. FiveM signale dans sa console les fichiers de plus de 16 Mo en mémoire.

- Le filtre « Lourds » montre les vêtements concernés ; la liste de gauche les compte par type.
- Dans l'onglet « Fichier », « Voir l'effet de l'allègement » coupe la vue en deux. « Réduire aussi l'image » montre l'effet d'une limite à 2048 pixels.
- « Ne jamais alléger ce vêtement » l'exclut, quel que soit le choix fait à l'export.

| Choix à l'export | Effet |
| --- | --- |
| Non | copie à l'identique |
| Fichiers lourds | compresse les fichiers de plus de 16 Mo, réduit l'image si cela ne suffit pas |
| Tous les fichiers | compresse aussi les autres, sans réduire leur image |
| Tous, images réduites | en plus, 2048 pixels de côté au plus |

Une texture DXT5 sans transparence passe en DXT1 : moitié moins de mémoire, aucun pixel changé.
Un fichier à la structure inhabituelle est copié tel quel. `allegement.csv` donne le détail.
Un modèle 3D trop lourd (mémoire « virtual ») ne s'allège pas ainsi : mieux vaut le retirer.

## Mises à jour

Au démarrage, le logiciel demande à GitHub s'il existe une version plus récente. Si oui, il la télécharge,
vérifie son empreinte et la met en place. Elle sert au démarrage suivant, ou tout de suite avec le bouton
« Mettre à jour » en haut. Les choix et les modifications ne bougent pas.

- Décocher « Installer les nouvelles versions toutes seules » dans les paramètres : plus rien ne se fait sans un clic.
- Sans réseau, ou si le fichier reçu est abîmé, la version en place reste.
- Le logiciel doit être dans un dossier où l'on peut écrire, donc pas dans `Program Files`.

## Essayé en jeu

Essai des 1er et 2 janvier 2027 sur un petit serveur local (jeu en version 3889), avec trois exports : un seul pack, deux collections, mêmes numéros.
547 vêtements et places ont été portés un par un par un script : tous existent et se chargent, avec le bon nombre de textures, sauf deux. Ces deux-là remplacent un vêtement du jeu, et leur pack d'origine fournit plus de textures que le jeu n'en accepte.

L'aspect a aussi été jugé bon en jeu, sur une sélection de vêtements. Ce n'est qu'un échantillon : essayez toujours un nouvel export sur le serveur de test avant la production.

## Compiler

Avec [Rust](https://rustup.rs) sous Windows : `cargo build --release`. Le programme arrive dans `target\release`. Tests : `cargo test --release`.

L'édition des couleurs et des images, et l'ajout de variantes, sont cachés pour l'instant (`EDITION` dans `src/interface/mod.rs`). Ce qui a déjà été modifié reste appliqué à l'export ; « Original » l'efface.

### Ligne de commande

`target\release\superclothes-outil.exe` sans argument affiche ses commandes. `verifier <pack exporté>` refait le contrôle.

### Publier une version

1. Changer `version` dans `Cargo.toml`, puis lancer `cargo check` pour mettre `Cargo.lock` au même numéro.
2. Envoyer le tout sur GitHub.
3. Pousser l'étiquette du même numéro, par exemple `git tag v0.2.0` puis `git push origin v0.2.0`.

GitHub lance alors les tests, compile le logiciel, prépare la version portable et publie les deux (`.github/workflows/version.yml`).

## Licence

[GPL 3](LICENSE). Fait avec cœur par Laugh. Les vêtements de la capture appartiennent à leurs créateurs et ne sont pas fournis.
