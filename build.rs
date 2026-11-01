use embed_manifest::{embed_manifest, manifest::ExecutionLevel, new_manifest};

fn main() {
    if std::env::var("PROFILE").as_deref() == Ok("release")
        && std::env::var_os("CARGO_CFG_WINDOWS").is_some()
    {
        embed_manifest(
            new_manifest("BarracudaSystems.WindowsMaintenanceToolkit")
                .version(3, 0, 0, 0)
                .requested_execution_level(ExecutionLevel::RequireAdministrator),
        )
        .expect("unable to embed Windows administrator manifest");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
