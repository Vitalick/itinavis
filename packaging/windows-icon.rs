// All four executables share the same Windows shell icon. The resource compiler
// checks the target platform, including when cross-compiling from another OS.
fn main() -> Result<(), embed_resource::CompilationResult> {
    println!("cargo::rerun-if-changed=../../packaging/itinavis.ico");
    println!("cargo::rerun-if-changed=../../packaging/itinavis.rc");
    embed_resource::compile(
        "../../packaging/itinavis.rc",
        embed_resource::ParamsIncludeDirs(["../../packaging"]),
    )
    .manifest_required()
}
