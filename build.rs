//! Icône et nom affichés par Windows pour les exécutables.

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/logo.ico").set("ProductName", "SuperClothes").set("FileDescription", "SuperClothes");
        if let Err(e) = r.compile() {
            println!("cargo:warning=icône non intégrée : {e}");
        }
    }
}
