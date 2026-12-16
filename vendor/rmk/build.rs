#[path = "./build_common.rs"]
mod common;

fn main() {
    let mut cfgs = common::CfgSet::new();
    common::set_target_cfgs(&mut cfgs);

    // Storage schema identity is independent of the enclosing keyboard repo.
    // Upstream rmk/ at 6c44ea3 last changed in d22e4c1; the R9 USB log
    // peripheral was built from the same schema outside git (empty commit).
    // Preserve both deployed IDs. Bump these if the stored format changes.
    let commit = if std::env::var_os("CARGO_FEATURE_USB_LOG").is_some() {
        ""
    } else {
        "d22e4c1e49e1a6995a94b6e53e6c8490b3c7be2d"
    };
    println!("cargo:rustc-env=RMK_COMMIT={commit}");

    let mut features: Vec<String> = std::env::vars()
        .filter_map(|(key, _)| key.strip_prefix("CARGO_FEATURE_").map(str::to_lowercase))
        .collect();
    features.sort();
    println!("cargo:rustc-env=RMK_FEATURES={}", features.join(","));
}
