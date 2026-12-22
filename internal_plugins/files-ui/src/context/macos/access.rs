use super::*;
use objc2_application_services::{AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::{CFBoolean, CFDictionary};
use objc2_core_services::{
    AEDeterminePermissionToAutomateTarget, errAEEventNotPermitted, typeWildCard,
};
use objc2_foundation::{NSAppleEventDescriptor, NSString};

const PROC_NOT_FOUND: i32 = -600;
const PENDING: &str = "settings.context_menu.pending";

fn ask_automation(bundle: &str) -> i32 {
    let target =
        NSAppleEventDescriptor::descriptorWithBundleIdentifier(&NSString::from_str(bundle));
    // SAFETY: the retained descriptor owns the address for the entire synchronous call.
    unsafe {
        AEDeterminePermissionToAutomateTarget(target.aeDesc(), typeWildCard, typeWildCard, true)
    }
}

fn launch_target(path: &str) -> bool {
    std::process::Command::new("/usr/bin/open")
        .args(["-gj", path])
        .status()
        .is_ok_and(|status| status.success())
}

fn request_automation(mut ask: impl FnMut(&str) -> i32, launch: impl Fn(&str) -> bool) -> [i32; 2] {
    // Request both independently. A denial for Finder must not skip System Events.
    [
        (
            "com.apple.finder",
            "/System/Library/CoreServices/Finder.app",
        ),
        (
            "com.apple.systemevents",
            "/System/Library/CoreServices/System Events.app",
        ),
    ]
    .map(|(bundle, path)| {
        let mut status = ask(bundle);
        if status == PROC_NOT_FOUND && launch(path) {
            // Launch Services may return before the process accepts Apple events.
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(50));
                status = ask(bundle);
                if status != PROC_NOT_FOUND {
                    break;
                }
            }
        }
        status
    })
}

fn request_accessibility() -> bool {
    // SAFETY: the framework supplies the static key. The dictionary retains
    // that key and its CFBoolean value through the call.
    unsafe {
        let options =
            CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)]);
        AXIsProcessTrustedWithOptions(Some(options.as_opaque()))
    }
}

fn result_key(automation: [i32; 2], trusted: bool) -> &'static str {
    if automation
        .iter()
        .any(|&code| code != 0 && code != errAEEventNotPermitted)
    {
        "settings.context_menu.request_failed"
    } else if automation.contains(&errAEEventNotPermitted) {
        "settings.context_menu.denied"
    } else if !trusted {
        "settings.context_menu.enable_accessibility"
    } else {
        "settings.context_menu.ready"
    }
}

#[derive(IntoElement)]
struct FinderAccess;

pub fn finder_access_buttons() -> impl IntoElement {
    FinderAccess
}

impl RenderOnce for FinderAccess {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state("finder-privacy", cx, |_, _| None);
        let status = *state.read(cx);
        let request = Button::new("settings.context_menu.request")
            .small()
            .label(label("settings.context_menu.request"))
            .disabled(status == Some(PENDING))
            .on_click(move |_, win, cx| {
                if *state.read(cx) == Some(PENDING) {
                    return;
                }
                state.update(cx, |value, cx| {
                    *value = Some(PENDING);
                    cx.notify();
                });
                // macOS may block until the user answers each Automation prompt.
                let job = cx.background_executor().spawn(async {
                    objc2::rc::autoreleasepool(|_| {
                        request_automation(ask_automation, launch_target)
                    })
                });
                let state = state.clone();
                win.spawn(cx, async move |cx| {
                    let automation = job.await;
                    let _ = cx.update(|_, cx| {
                        let key = result_key(automation, request_accessibility());
                        state.update(cx, |value, cx| {
                            *value = Some(key);
                            cx.notify();
                        });
                    });
                })
                .detach();
            });
        let mut row = div().flex().flex_wrap().gap_2().child(request);
        for (key, url) in [
            (
                "settings.context_menu.accessibility",
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
            ),
            (
                "settings.context_menu.automation",
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation",
            ),
        ] {
            row = row.child(
                Button::new(key)
                    .small()
                    .label(label(key))
                    .on_click(move |_, _, cx| cx.open_url(url)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(row)
            .when_some(status, |col, key| {
                let message = label(key);
                col.child(
                    div()
                        .id("finder-access-status")
                        .role(Role::Status)
                        .aria_label(message.clone())
                        .child(message),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{PROC_NOT_FOUND, errAEEventNotPermitted, request_automation, result_key};

    #[test]
    fn denial_does_not_skip_the_second_automation_target() {
        let mut asked = Vec::new();
        let codes = request_automation(
            |id| {
                asked.push(id.to_owned());
                errAEEventNotPermitted
            },
            |_| panic!("already running"),
        );
        assert_eq!(asked, ["com.apple.finder", "com.apple.systemevents"]);
        assert_eq!(result_key(codes, false), "settings.context_menu.denied");
    }

    #[test]
    fn retries_missing_system_events_only_after_launch() {
        let mut codes = [0, PROC_NOT_FOUND, 0].into_iter();
        let result = request_automation(
            |_| codes.next().unwrap(),
            |path| {
                assert_eq!(path, "/System/Library/CoreServices/System Events.app");
                true
            },
        );
        assert_eq!(
            result_key(result, false),
            "settings.context_menu.enable_accessibility"
        );
        assert_eq!(result_key(result, true), "settings.context_menu.ready");
        let result = request_automation(|_| PROC_NOT_FOUND, |_| false);
        assert_eq!(
            result_key(result, true),
            "settings.context_menu.request_failed"
        );
    }
}
