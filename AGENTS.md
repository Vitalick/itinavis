# Project instructions

## Markdown

- Maintain public documentation for readers in English and Russian. English is the primary version and uses the plain `.md` suffix. The full Russian version uses the same base name and ends in `.ru.md`.
- Update both versions together. Put `English | Русский` above the title in each version, with the current language as plain text and the other as a relative link.
- Keep both roadmaps focused on unfinished work. Remove completed items as soon as they are implemented, retaining any open parts under the appropriate milestone or undated plans.
- Keep one `AGENTS.md` per scope. Use English for the root instructions and Russian for Markdown under `private/`, including its `AGENTS.md`.
- Keep public files focused on Itinavis. Keep product references, private design notes, and other internal material only under `private/`.

## Release tags

- Use annotated tags named `vX.Y.Z`, matching the workspace version in `Cargo.toml`. The release script uses the annotation as the GitHub release notes.
- Read the previous release tag's annotation and compare its commit with the release commit. In the template below, replace `vX.Y.Z` with the new tag and `vA.B.C` with the previous release tag.
- Describe only user-visible changes since that release. Write concise English bullets followed by a full Russian translation in the same order. Use backticks for file names, commands and shortcuts. Keep the blank lines and match each underline to its heading.
- When asked for tag text, return the complete annotation in one copyable block. Create or push a tag only when requested.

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

- Read `private/AGENTS.md` before working with private materials when that file is available.
- Keep the `/private/` directory ignored by Git and out of distributed artifacts. Preserve required license notices and attribution for any code that is later reused.
