# Project instructions

Before starting any task, read `private/AGENTS.md` if it exists and apply its additional instructions throughout the project.

## Cross-platform code

- Apply these rules to every feature with OS-specific behavior throughout the project, including changes to existing implementations.
- Keep the implementations in the same crate under one feature module. Before adding an OS, find the existing implementation and add a sibling module alongside it. Put shared logic and contract tests in the common parent.
- Define one platform-independent Rust trait for functionality used by other modules, crates or projects. Give each platform its own implementation of that trait. Keep the same methods, types and semantics across platforms, including how unsupported capabilities are reported.
- Select the implementation inside the owning module. Keep OS-specific types, dependencies and conditional compilation out of the public interface and its callers.

## Naming and code navigation

- Name files, modules, types and functions after the feature or UI element they implement. Keep the rendering entry point under the feature's module and use the same search term in its name. For example, a search for `TabView` or `render_tab` should lead to the tab's rendering code under `tabs/`.
- Name booleans for the precise state or decision they represent. Use `show_close_button` for visibility, `can_close_tab` for permission and `close_tab` for the action. Avoid ambiguous names such as `close` for a visibility flag.
- When moving or extending existing code, check that searching by the feature's name leads to its implementation and that callers can tell what each option controls.

## Interface changes

Follow the [Itinavis UI style reference](docs/STYLE_REFERENCE.md) when designing or changing the interface. Use mockups for visual direction. Pixel-perfect reproduction is unnecessary. Functionality takes priority over visual similarity. Preserve existing actions, settings, shortcuts and platform behavior unless a change is explicitly requested. Adapt the layout to fit controls missing from the mockup.

## Markdown

- Maintain public documentation for readers in English and Russian. English is the primary version and uses the plain `.md` suffix. The full Russian version uses the same base name and ends in `.ru.md`.
- Update both versions together. Put `English | Русский` above the title in each version, with the current language as plain text and the other as a relative link.
- Keep one `AGENTS.md` per scope. Use English for the root instructions and Russian for Markdown under `private/`, including its `AGENTS.md`.
- Keep public files focused on Itinavis. Keep product references, private design notes, and other internal material only under `private/`.

## README and user guide

- Keep `README.md` to a short introduction and two illustrated tasks. Link each example directly to the steps in `docs/USER_GUIDE.md`. Use the corresponding Russian files for Russian readers.
- Document each new workflow in the guide with prerequisites, numbered steps, exact UI labels and a way to check the result. Update affected steps, captions and screenshots in the same change. Remove obsolete instructions and links.
- Follow changed instructions in the current build. Check screenshots and labels in each language and verify links from the README and the guide's table of contents.

## Roadmaps

- Start `ROADMAP.md` and `ROADMAP.ru.md` with a table of release series, themes and links to the planned versions. Keep section order, examples and checks in sync. Verify links after moving or renaming sections.
- Give each release one theme. Use `## X.Y.Z - Theme` in ascending version order and `### Task` for each distinct outcome. Schedule prerequisites before the features that depend on them.
- During 0.x development, use a new minor series for a major capability or redesign. Patch releases can include fixes and related features. Breaking changes are allowed in either. Prefer a new minor series for incompatible settings, plugin API or SDK changes and describe the impact and migration.
- Assign new tasks to releases by default. Schedule bug fixes in the earliest suitable releases, quality-of-life improvements shortly afterward and small, straightforward new features a little further out.
- Keep fundamentally new capabilities in the final `Plans without a target version` section, grouped by topic, until a target is explicitly agreed. Leave room for future releases without planning toward 1.0.
- Describe the user goal, current limitation, steps or controls involved and expected result. Include relevant platforms, selection rules, edge cases and behavior to preserve.
- Add **Verification.** in English and **Проверка.** in Russian only when a task or group needs specific test conditions, such as a particular OS, permission level, session state or failure scenario. State the condition, action and observable result. Omit checks that only repeat the task.
- Use bullets for independent behaviors and tables for platform or action differences. Mark tentative examples clearly. Preserve details when moving tasks and avoid inventing requirements for open questions.

## Roadmap status and cross-platform checks

- Develop a release on the machine where the user asks to start it, usually Windows. A verification request on another machine keeps the original development machine and release scope. Use the existing implementation or package, run the requested checks and integrate any necessary fixes into the same release.
- Verify shared logic and platform-independent UI changes once on the primary machine. A shared layout change such as moving a button needs no repeat on another OS.
- Repeat only the affected checks on another OS when the change interacts with its APIs, SDKs or system services, or when a dependency gives a concrete reason to suspect different behavior. Use Docker on Windows for Linux checks it can cover. Record the platform-specific reason next to each additional check.
- Apply this scope to new and pending checks. Remove redundant repeats from both roadmaps and count a shared check once when deciding whether a task is complete.
- Update both roadmaps when work starts or changes state. Put `**IN PROGRESS**`, `**CHECKING**` or `**DONE**` on its own line below the release and task headings. Use the same labels in both languages and repeat the release status beside its index link. Leave unstarted work unmarked.
- Mark a task `IN PROGRESS` during implementation or fixes, `CHECKING` once implemented while any required check is pending, running or blocked, and `DONE` only after all required checks pass on every applicable platform.
- Mark the release `IN PROGRESS` from the first task until all tasks are implemented. Use `CHECKING` when only verification remains and `DONE` when every task is `DONE` and all release checks pass.
- When checks span platforms or sessions, list them under the task in both roadmaps before handing off. Make each line usable without chat history, for example `- [x] Windows - <build or commit>, <action and observed result>` and `- [ ] macOS - <setup, action and expected result>`. Leave failed or blocked checks open with the reason.
- When resuming verification, start with unchecked items for the current OS even if the release is still `IN PROGRESS`. Update the checklist and task and release statuses after each result. Reopen affected checks after relevant code changes.
- Keep completed tasks and checks visible until release unless the user explicitly requests pre-tag cleanup. Use the same cleanup steps below in either case.

## Release tags

- Use annotated tags named `vX.Y.Z`, matching the workspace version in `Cargo.toml`. The release script uses the annotation as the GitHub release notes.
- Read the previous release tag's annotation and compare its commit with the release commit. In the template below, replace `vX.Y.Z` with the new tag and `vA.B.C` with the previous release tag.
- Describe only user-visible changes since that release. Write concise English bullets followed by a full Russian translation in the same order. Use backticks for file names, commands and shortcuts. Keep the blank lines and match each underline to its heading.
- When asked to finalize a tag or draft its text, return the complete annotation in one copyable block. Leave both roadmaps unchanged unless the user also requests cleanup, either now or later.
- For cleanup, carry unfinished work and pending checks forward with their current status. Remove the target release section and its index link and status from both `ROADMAP.md` and `ROADMAP.ru.md`. Update the series summary or remove the row if empty. Verify the remaining links in both files.
- The user creates the tag manually from the annotation. Neither finalization nor cleanup authorizes creating or pushing a tag.

```text
Itinavis vX.Y.Z

Changes since vA.B.C
--------------------

- <Change in English>

Изменения с vA.B.C
------------------

- <Same change in Russian>
```

## Local work

- On every OS, run Python scripts with `uv run path/to/script.py`. Declare the Python version and dependencies in each entry point's PEP 723 block. Keep local commands, CI and Docker free of manual virtual environment setup.
- Use only the workspace's `target/debug` and `target/release` for builds, tests and checks. Reuse these directories to limit SSD writes and disk usage. Never create or use alternate target directories, even for temporary builds or when an executable is locked. Leave all other target directories untouched.
- Keep the `/private/` directory ignored by Git and out of distributed artifacts. Preserve required license notices and attribution for any code that is later reused.
