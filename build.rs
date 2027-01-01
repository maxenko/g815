fn main() {
    println!("cargo:rerun-if-changed=designer/icon.ico");
    embed_resource::compile("designer/icon.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("the icon needs rc.exe from the Windows SDK");
}
