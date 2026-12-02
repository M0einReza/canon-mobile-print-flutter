fn main() {
    println!("cargo:rerun-if-changed=native/capt_lbp1120.c");
    println!("cargo:rerun-if-changed=native/capt_lbp1120.h");
    println!("cargo:rerun-if-changed=native/canon_huffman_tables.h");
    println!("cargo:rerun-if-changed=native/ufrii_mf4120.c");
    println!("cargo:rerun-if-changed=native/ufrii_mf4120.h");
    println!("cargo:rerun-if-changed=native/ccitt_g4.h");

    cc::Build::new()
        .file("native/capt_lbp1120.c")
        .file("native/ufrii_mf4120.c")
        .include("native")
        .opt_level(3)
        .compile("canon_drivers");
}
