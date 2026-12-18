fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/arabizer.ico");
        res.set("ProductName", "ArabizerRS");
        res.set("FileDescription", "ArabizerRS v2.0 — Game Localization Studio");
        res.set("CompanyName", "ArabizerRS");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Could not embed Windows icon: {e}");
        }
    }
}
