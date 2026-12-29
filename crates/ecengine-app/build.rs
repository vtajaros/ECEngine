fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=../../resources/ecengine_icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../resources/ecengine_icon.ico");
        res.set("ProductName", "ECEngine");
        res.set(
            "FileDescription",
            "ECEngine — Offline-first ECE & ECT Licensure Exam Study Command Center",
        );
        let version = env!("CARGO_PKG_VERSION");
        res.set("OriginalFilename", &format!("ECEngine-v{version}.exe"));
        res.set("LegalCopyright", "Copyright (c) vtajaros — MIT License");
        res.compile()
            .expect("Failed to compile Windows icon & version resource");
    }
}
