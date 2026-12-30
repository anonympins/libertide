fn main() {
    #[cfg(windows)]
    {
        let png_path = std::path::Path::new("public/favicon-256x256.png");
        let out_dir = std::env::var("OUT_DIR").unwrap();
        let ico_path = std::path::Path::new(&out_dir).join("libertide.ico");

        if png_path.exists() {
            if let Ok(png_bytes) = std::fs::read(png_path) {
                let mut ico = Vec::with_capacity(22 + png_bytes.len());
                // En-tete ICONDIR
                ico.extend_from_slice(&[0, 0]); // Reserve
                ico.extend_from_slice(&[1, 0]); // Type 1 = ICO
                ico.extend_from_slice(&[1, 0]); // 1 image

                // Entree ICONDIRENTRY
                ico.push(0); // Largeur : 0 = 256px
                ico.push(0); // Hauteur : 0 = 256px
                ico.push(0); // Palette de couleurs (0 si >= 8bpp)
                ico.push(0); // Reserve
                ico.extend_from_slice(&[1, 0]); // Plans de couleur
                ico.extend_from_slice(&[32, 0]); // Bits par pixel
                ico.extend_from_slice(&(png_bytes.len() as u32).to_le_bytes()); // Taille du PNG
                ico.extend_from_slice(&22u32.to_le_bytes()); // Decalage des donnees
                ico.extend_from_slice(&png_bytes);

                if std::fs::write(&ico_path, ico).is_ok() {
                    let mut res = winres::WindowsResource::new();
                    res.set_icon(ico_path.to_str().unwrap());
                    let _ = res.compile();
                }
            }
        }
    }

    println!("cargo:rerun-if-changed=public/favicon-256x256.png");
}