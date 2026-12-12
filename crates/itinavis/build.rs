fn main() {
    // The translation macro reads these files outside rustc's module graph.
    println!("cargo:rerun-if-changed=locales");
}
