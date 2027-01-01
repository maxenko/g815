fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    embed_resource::compile("icon.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("the icon needs rc.exe from the Windows SDK");
}
