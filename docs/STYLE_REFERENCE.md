English | [Русский](STYLE_REFERENCE.ru.md) | [简体中文](STYLE_REFERENCE.zh.md)

# Itinavis UI style reference

[Roadmap](../ROADMAP.md) · [User guide](USER_GUIDE.md)

**Functionality takes priority over visual similarity.** Use the mockups as a guide to grouping, hierarchy and interaction. Pixel-perfect reproduction is unnecessary. Adapt sizes, spacing and placement to fit the full set of actions and settings, the platform and the language.

All language editions use the same Russian mockups. They show selected parts of the interface. For the current application, use the screenshots and instructions in the user guide.

## Before changing a screen

1. List its actions and settings, including context menus, shortcuts, platform controls and options that appear only in certain states.
2. Give each one a place in the new layout. If a mockup leaves one out, fit it into the most relevant group. Handle any intentional change in behavior as a separate, explicit requirement.
3. Try the layout with real content in a narrow pane and a wide one. Check long labels, empty results and several selected items before settling on a design.

## Sidebars and trees

![Design example with a multiline command preview on the left and nested server groups on the right](images/roadmap/sidebar-trees.webp)

The two panels appear side by side here for comparison. When both lists are open in the sidebar, keep saved commands below the server list.

- Align the title and pin button, then the search field and add button. Keep the primary action within reach while the list scrolls. Leave the sidebar buttons available when a list closes.
- Use the same indentation step, disclosure arrows, folder icons and branch lines in both trees. End each line at its last visible child. Keep selection checkboxes in one column. Indent the content beside them.
- Show one command per row. Put its multiline text, parameter prompt and edit action below the tree. Preserve indentation and blank lines. **Insert into draft** leaves the user in control of sending.
- Keep server details, selection, context menus and connection choices accessible. A single highlighted row in the illustration does not limit selection to one server.

## Settings in light and dark themes

| Light theme | Dark theme |
| --- | --- |
| [![Settings with grouped navigation, font samples and style buttons](images/roadmap/terminal-font-light.webp)](images/roadmap/terminal-font-light.webp) | [![Dark settings with distinct headings and checked controls](images/roadmap/terminal-font-dark.webp)](images/roadmap/terminal-font-dark.webp) |

Use the [application palette](../crates/itinavis-ui/src/settings/palette.rs) for surfaces, text, selection and focus. Keep the strongest text contrast for headings and primary content. Reserve muted text for supporting details. Leave more space between groups than between related rows.

- Make **Application** a group heading. Indent pages such as **Terminal** and pair names with recognizable icons. Mark the current page with a filled row and keyboard focus with a separate outline.
- Keep settings search distinct from filters inside a page. In the font picker, align family names and render the same sample in each installed font. The samples in these sketches are illustrative. Check actual glyphs in the running application.
- Group family, weight, size and reset controls under **Terminal font**. Keep **System fonts…** on macOS. Pair style icons with labels and show a checkmark for each enabled style. Keep **Smooth text** as an independent checkbox below them. Retain the **Spacing** group for character and line spacing.
- Keep profile selection, preview, import, export, defaults and the existing **Apply**, **OK** and **Cancel** behavior even where the illustration shows only part of the window.

## Toolbars and dialogs

Group related actions and keep frequently used controls in stable positions. Use familiar icons for actions such as saving and searching. Add short labels for ambiguous actions, accessible names for icon buttons and shortcuts in tooltips. Show enabled modes with a mark or shape in addition to color.

Give segmented controls and input fields the same fill, border, rounded corners and soft shadow as a standard button. Draw one shadow around the joined buttons. In a two-way switch, show the selected button pressed without a checkmark. Slightly mute the other label while keeping it brighter than disabled text. Keep keyboard focus distinct from selection.

Use platform shortcut labels in buttons, menus, tooltips and instructions. On macOS, show Return as **↩**, including **⌘↩** and **⇧↩**. On Windows and Linux, use **Enter**, **Ctrl+Enter** and **Shift+Enter**.

When space runs out, move secondary toolbar actions to **More**. Keep them keyboard accessible and restore them once when the pane grows. Leave **Preview** and **Edit** in the same position in both modes.

Keep modal dialogs below the title bar and clear of system controls. On short windows, scroll the body while keeping the title and action buttons reachable.

## Review the result

- Compare the working screen with the original inventory. Exercise each moved action with the mouse and keyboard. Check that saved values survive reopening and that cancelling discards only unsaved changes.
- Check light and dark themes in English, Russian and Simplified Chinese. Resize with a menu or dialog open. Look for clipped labels, hidden buttons, overlapping controls and lost focus.
- Verify the affected workflows on each supported platform. Update the user guide and its localized screenshots when the interface ships.
