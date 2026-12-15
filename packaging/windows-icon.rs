// Only the desktop application uses the full-color icon.
fn main() -> Result<(), embed_resource::CompilationResult> {
    println!("cargo::rerun-if-changed=../../packaging/itinavis.ico");
    println!("cargo::rerun-if-changed=../../packaging/itinavis.rc");
    embed_resource::compile(
        "../../packaging/itinavis.rc",
        embed_resource::ParamsIncludeDirs(["../../packaging"]),
    )
    .manifest_required()
}
