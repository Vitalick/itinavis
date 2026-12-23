use super::*;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_app_kit::{NSFontManager, NSFontTraitMask};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};

define_class!(
    // SAFETY: Font actions and AppKit objects stay on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Sender<Choice>]
    struct ItinavisFontTarget;

    unsafe impl NSObjectProtocol for ItinavisFontTarget {}
    impl ItinavisFontTarget {
        #[unsafe(method(changeFont:))]
        fn change_font(&self, manager: &NSFontManager) {
            let Some(font) = manager.selectedFont() else { return };
            let font = manager.convertFont(&font);
            let Some(family) = font.familyName() else { return };
            let weight = match manager.weightOfFont(&font) {
                ..=2 => 200, 3..=4 => 300, 5 => 400, 6 => 500, 7..=8 => 600,
                9 => 700, 10..=11 => 800, _ => 900,
            };
            let _ = self.ivars().try_send(Choice {
                family: family.to_string(),
                size: (font.pointSize().round() as u16).clamp(8, 96),
                weight,
                italic: manager.traitsOfFont(&font).contains(NSFontTraitMask::ItalicFontMask),
            });
        }
    }
);

pub(crate) struct Platform {
    manager: Retained<NSFontManager>,
    target: Retained<ItinavisFontTarget>,
}

impl FontPanel for Platform {
    const AVAILABLE: bool = true;

    fn show(d: &Design, changes: Sender<Choice>) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let manager = NSFontManager::sharedFontManager(mtm);
        let face = d.style.face;
        let mut traits = NSFontTraitMask::empty();
        traits.set(NSFontTraitMask::ItalicFontMask, face.italic);
        traits.set(NSFontTraitMask::BoldFontMask, face.weight >= 700);
        let weight = match face.weight {
            ..=249 => 2,
            250..=349 => 3,
            350..=449 => 5,
            450..=549 => 6,
            550..=649 => 8,
            650..=749 => 9,
            750..=849 => 10,
            _ => 12,
        };
        let family = d.family.as_deref().unwrap_or(crate::terminal::FONT);
        let font = manager.fontWithFamily_traits_weight_size(
            &NSString::from_str(family),
            traits,
            weight,
            f64::from(d.size),
        )?;
        let target = ItinavisFontTarget::alloc(mtm).set_ivars(changes);
        // SAFETY: Initialise NSObject once, then retain the action target until drop.
        let target: Retained<ItinavisFontTarget> = unsafe { msg_send![super(target), init] };
        manager.setSelectedFont_isMultiple(&font, false);
        // SAFETY: The target implements changeFont: and sender is optional.
        unsafe {
            manager.setTarget(Some(&target));
            manager.orderFrontFontPanel(None);
        }
        Some(Self { manager, target })
    }
}

impl Drop for Platform {
    fn drop(&mut self) {
        if let Some(target) = self.manager.target()
            && std::ptr::eq(&*target, &*self.target as &objc2::runtime::AnyObject)
        {
            // SAFETY: This editor still owns the weak target and clears it before release.
            unsafe { self.manager.setTarget(None) }
            if let Some(panel) = self.manager.fontPanel(false) {
                panel.orderOut(None);
            }
        }
    }
}
