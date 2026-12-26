use objc2::runtime::AnyObject;
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSNumber, NSPropertyListReadOptions,
    NSPropertyListSerialization, NSString, NSUserDefaults, ns_string,
};

pub(super) struct Platform;

impl super::TerminalFont for Platform {
    const FAMILY: &'static str = "Menlo";

    fn default_size(&self) -> Option<f64> {
        let domain = NSUserDefaults::standardUserDefaults()
            .persistentDomainForName(ns_string!("com.apple.Terminal"))?;
        let name = domain.objectForKey(ns_string!("Default Window Settings"))?;
        let profiles = domain.objectForKey(ns_string!("Window Settings"))?;
        let profile = profiles
            .downcast_ref::<NSDictionary>()?
            .objectForKey(name.downcast_ref::<NSString>()?)?;
        let font = profile
            .downcast_ref::<NSDictionary>()?
            .objectForKey(ns_string!("Font"))?;
        read_size(font.downcast_ref::<NSData>()?)
    }
}

// Read the keyed archive as data only. Do not instantiate archived classes.
fn read_size(data: &NSData) -> Option<f64> {
    // SAFETY: null requests no output format, as allowed by Foundation.
    let archive = unsafe {
        NSPropertyListSerialization::propertyListWithData_options_format_error(
            data,
            NSPropertyListReadOptions::Immutable,
            std::ptr::null_mut(),
        )
        .ok()?
    };
    let objects = archive
        .downcast_ref::<NSDictionary>()?
        .objectForKey(ns_string!("$objects"))?;
    let objects = objects.downcast_ref::<NSArray<AnyObject>>()?;
    (0..objects.count()).find_map(|i| {
        let item = objects.objectAtIndex(i);
        let size = item
            .downcast_ref::<NSDictionary>()?
            .objectForKey(ns_string!("NSSize"))?;
        Some(size.downcast_ref::<NSNumber>()?.doubleValue())
    })
}

#[cfg(test)]
#[gpui_kit::test]
fn missing_terminal_font_falls_back_to_fixed_pitch_menlo(cx: &mut gpui_kit::TestAppContext) {
    use crate::terminal::{Appearance, FontSize};
    use objc2_app_kit::NSFont;

    cx.update(|cx| {
        let appearance = Appearance::new(
            Some("Itinavis Missing Font"),
            FontSize::default(),
            None,
            Default::default(),
            cx,
        );
        let family = appearance.font().family;
        assert_eq!(family.as_ref(), "Menlo");
        let font = NSFont::fontWithName_size(
            &NSString::from_str(&family),
            f64::from(FontSize::system_default()),
        )
        .unwrap();
        assert!(font.isFixedPitch());
    });
}
