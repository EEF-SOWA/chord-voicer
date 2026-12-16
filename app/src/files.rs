//! Native file dialogs. Failures are logged and leave the editor state unchanged.

pub fn save(name: &str, label: &str, ext: &str, bytes: &[u8]) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter(label, &[ext])
        .set_file_name(name)
        .save_file()
    else {
        return;
    };
    if let Err(err) = std::fs::write(&path, bytes) {
        eprintln!("save {}: {err}", path.display());
    }
}

pub fn pick(label: &str, exts: &[&str]) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().add_filter(label, exts).pick_file()
}

pub fn open(label: &str, exts: &[&str]) -> Option<Vec<u8>> {
    let path = pick(label, exts)?;
    match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(err) => {
            eprintln!("open {}: {err}", path.display());
            None
        }
    }
}
