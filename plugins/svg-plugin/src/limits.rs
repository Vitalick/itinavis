//! Preflight the allocations resvg can make outside the output bitmap.
use super::{MAX_NODES, api};
use resvg::{tiny_skia::Transform, usvg};
use std::io::{self, ErrorKind};

pub(super) fn check(root: &usvg::Group, scale: f32) -> io::Result<()> {
    let mut budget = Budget {
        nodes: MAX_NODES,
        pixels: api::MAX_PIXELS,
    };
    budget.group(
        root,
        Transform::from_scale(scale, scale),
        24. * 1024. * 1024.,
        0,
    )
}

// Each use of a paint server can allocate a new tile and decode its images
// again. Count that work across the document, including referenced subtrees.
struct Budget {
    nodes: u32,
    pixels: u64,
}

impl Budget {
    fn bitmap(&mut self, width: u32, height: u32) -> io::Result<()> {
        if width > api::MAX_SIDE || height > api::MAX_SIDE {
            return Err(ErrorKind::FileTooLarge.into());
        }
        self.pixels = self
            .pixels
            .checked_sub(u64::from(width) * u64::from(height))
            .ok_or(ErrorKind::FileTooLarge)?;
        Ok(())
    }

    fn group(
        &mut self,
        group: &usvg::Group,
        transform: Transform,
        mut layers: f32,
        depth: u32,
    ) -> io::Result<()> {
        if depth > 64 {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let transform = transform.pre_concat(group.transform());
        // resvg renders filtered groups without the rotation or skew, then
        // maps the finished layer back to the parent.
        let transform = if group.filters().is_empty() {
            transform
        } else {
            Transform::from_scale(
                transform.sx.hypot(transform.ky),
                transform.kx.hypot(transform.sy),
            )
        };
        if group.should_isolate() {
            let bbox = group
                .layer_bounding_box()
                .transform(transform)
                .ok_or(ErrorKind::FileTooLarge)?;
            let extra = group
                .filters()
                .iter()
                .map(|f| f.primitives().len() + 3)
                .sum::<usize>();
            layers -= (bbox.width() + 6.) * (bbox.height() + 6.) * (1 + extra) as f32;
            if !layers.is_finite() || layers < 0. {
                return Err(ErrorKind::FileTooLarge.into());
            }
        }
        for mask in std::iter::successors(group.mask(), |m| m.mask()) {
            self.group(mask.root(), transform, layers, depth + 1)?;
        }
        for filter in group.filters() {
            for primitive in filter.primitives() {
                if let usvg::filter::Kind::Image(image) = primitive.kind() {
                    self.group(image.root(), transform, layers, depth + 1)?;
                }
            }
        }
        for node in group.children() {
            self.nodes = self.nodes.checked_sub(1).ok_or(ErrorKind::FileTooLarge)?;
            match node {
                usvg::Node::Group(child) => self.group(child, transform, layers, depth + 1)?,
                usvg::Node::Text(text) => {
                    self.group(text.flattened(), transform, layers, depth + 1)?
                }
                usvg::Node::Image(image) => {
                    // Intrinsic dimensions come from the encoded bitmap, not the SVG viewport.
                    let size = image.size();
                    self.bitmap(size.width() as u32, size.height() as u32)?;
                }
                usvg::Node::Path(path) => {
                    for paint in [
                        path.fill().map(|f| f.paint()),
                        path.stroke().map(|s| s.paint()),
                    ] {
                        if let Some(usvg::Paint::Pattern(tile)) = paint {
                            self.pattern(tile, transform, layers, depth + 1)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn pattern(
        &mut self,
        tile: &usvg::Pattern,
        transform: Transform,
        layers: f32,
        depth: u32,
    ) -> io::Result<()> {
        // Match resvg's tile dimensions after both the path and pattern transforms.
        let (sx, sy) = transform.pre_concat(tile.transform()).get_scale();
        let width = (tile.rect().width() * sx).round();
        let height = (tile.rect().height() * sy).round();
        if !width.is_finite() || !height.is_finite() || width.max(height) > api::MAX_SIDE as f32 {
            return Err(ErrorKind::Unsupported.into());
        }
        if width * height > layers {
            return Err(ErrorKind::FileTooLarge.into());
        }
        self.bitmap(width as u32, height as u32)?;
        self.group(
            tile.root(),
            Transform::from_scale(sx, sy),
            layers - width * height,
            depth,
        )
    }
}
