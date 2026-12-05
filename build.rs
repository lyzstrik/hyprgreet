fn main() {
    println!("cargo:rustc-link-lib=gtk4-layer-shell");
    println!("cargo:rustc-link-lib=dbus-1");
    println!("cargo:rustc-link-lib=pam");
}
