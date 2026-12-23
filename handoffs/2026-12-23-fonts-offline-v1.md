# Handoff: the app ships its fonts (FONT-OFFLINE-001)

Date: 2026-12-23
Repo: yoyoCadence/AlphaFactorForge
Branch: claude/upbeat-cerf-velmjv
Baseline: `main` @ `735123b`
Status: delivered by #324

## Why

The skins got their fonts from Google. The desktop app's security rules block that, so all ten skins showed system fonts
there. The maintainer chose to ship the fonts ([decision 7](2026-12-22-open-decisions-v1.md)).

## What changed

- `src/assets/fonts` holds 294 font files (22.4 MB) of the 20 families that the skins name, their `@font-face` rules
  and `LICENSES.txt`. `main.tsx` imports the rules; the link to Google is gone.
- `npm run fonts` (`scripts/bundle-fonts.ts`) writes that folder from npm packages that are pinned by version and
  checksum. No dependency was added.
- The chart paints itself again when the font of its axes has been read, because a canvas does not do that alone.
- The Windows smoke test accepted the blocked Google request as known. A blocked font is an error there now.

## Decisions

- **Licences.** All 20 families are under the SIL Open Font License 1.1, which allows shipping them with an app. IBM
  reserves the name "Plex" for unmodified files, so those two families are IBM's own complete files. The others are the
  files Google publishes, unmodified. The licence text is installed as `licenses/fonts.txt`.
- **Which characters.** Google splits a Chinese font into parts of about 200 characters, sorted by frequency. The app
  takes every part that holds a character of its interface. That covers all 668 Chinese characters in use and about 3,100 of the
  5,401 frequent ones in Big5. Others, for example in a strategy name, show in a system font.
- **Size.** The installed app grows by 22 MB, and so does the repository. Taking only the interface's own characters
  would need about 3 MB, but it means editing the fonts, running the script for almost every new text, and mixed fonts
  in names that the user types. The rounded and the two Chiron families are 12 MB of the 22.
- **Security rules.** Unchanged: `default-src 'self'` allows the app's own font files. Vite must not turn small files
  into `data:` URLs, which are blocked (`assetsInlineLimit` in `vite.config.ts`).

## Verification

- 1,690 unit tests, 163 browser tests, the four tests of the smoke test's console rules, and the type check pass.
- The built app was opened under the CSP from `tauri.conf.json`: every skin loaded its fonts, nothing was blocked, and
  screenshots of all skins were made and six of them compared.
- The desktop program builds here and puts the licence file beside it.
- Four deliberate faults: a missing part, and no repaint of the chart, are caught by tests. Without the Vite setting
  three fonts became `data:` URLs; only the Windows smoke test would catch that, and only for a font it uses.

## Risks

- Not seen in the packaged Windows app.
- New Chinese text with a rare character fails `fonts.test.ts` until `npm run fonts` is run, which needs a network.

## Resolution

Delivered by [#324](https://github.com/yoyoCadence/AlphaFactorForge/pull/324): head `08b115ae15014ef0cb7b6c85ee0b0c794b07e89c`, merge `544b89a43f890cf4f7e9c385328ae8686edca93c`, workflow 51363400718.
All jobs passed on that head; the Codex review had no findings.
