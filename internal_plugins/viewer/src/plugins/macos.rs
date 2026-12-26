use super::ViewerHost;
use std::path::Path;

pub(super) struct Host;

impl ViewerHost for Host {
    fn legacy_directory(app: &Path) -> Option<&Path> {
        app.ends_with("Itinavis.app/Contents/MacOS")
            .then(|| app.ancestors().nth(3))
            .flatten()
    }
}
