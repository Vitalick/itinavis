use super::*;

impl RecycleBin for SystemTrash {
    fn recycle(path: &Path) -> io::Result<()> {
        move_to_trash(path, &home()?.join(".Trash"), |_, _| Ok(None))
    }
}
