# The KopiaLens UI

React 19 with React Compiler, TypeScript, Vite and Tailwind. It replaces the page in `../frontend` when it is complete; until then KopiaLens serves it at `/next`, and the setting `ui` ("classic" or "new") decides what `/` opens.

## Commands

| Command | Does |
|---|---|
| `npm ci` | installs the packages |
| `npm run dev` | development server on port 7131, in front of a running KopiaLens |
| `npm run check` | types and lint; both must be clean |
| `python ../packaging/build_ui.py` | builds `dist/` when something changed (never committed) |
| `npm run preview` | serves `dist/` on port 7130, in front of a running KopiaLens |

The development and preview servers use the KopiaLens at `KOPIALENS_URL` (default `http://127.0.0.1:7123`). They refuse requests that change a repository unless `KOPIALENS_UI_WRITES` lists its id, or says `all` for a throwaway copy. New routes are refused until `vite/backend.ts` knows them.

Add `?lang=stretched` in development to see every text a third longer, the way a translation would be.

## Where things are

| Folder | Holds |
|---|---|
| `src/api` | the one way to make a request; `routes.ts` has every route of the server, `shapes.ts` what they take and answer. Both are written by hand, and `python packaging/api_routes.py` compares them with the server |
| `src/data` | the kept answers: their keys (`areas.ts`) and what makes them out of date (`stale.ts`) |
| `src/address` | which repository and tab is open, and the browser's address |
| `src/state` | saving preferences |
| `src/look` | theme, density, font, and the phone and touch questions |
| `src/text/en` | every text on screen, one file per screen |
| `src/actions` | what can be done to a file, a snapshot, a source: defined once |
| `src/ui` | shared pieces: the table, the panel frame, buttons, menus |
| `src/shell` | the header, the tabs and what surrounds a screen |
| `src/panels` | the panels that open over a screen |
| `src/screens` | the screens |

## Rules the pieces rely on

- **Requests** go through `api`. Column values worked out in the background use `api.fill`, which leaves the browser's connections free for clicks.
- **Answers** are kept under `repoKey(area, repo, ...inputs)`. After something changes, call `markStale` with what happened; never clear or reload by hand. A screen asks with `useTabQuery` (`data/tabQuery.ts`): behind another tab it asks for nothing, and opened again it shows what it had and asks anew when that is more than a minute old. What the header's Refresh does beyond that, a screen says with `useRefresh`.
- **A tab stays when another one is opened**, hidden and ready. So while it is hidden it asks for nothing and listens to nothing on the page, and it never owns an `id` of the page: the same thing can be open in a panel or another tab. Look things up inside the component's own element.
- **Tabs that load before they are opened** (`shell/ahead.ts`): the one the pointer rests on when its first answer is slow, and quietly the ones that cost the server little. The server runs what they ask for behind everything a click asks for. A tab whose answer can start kopia or a disk scan never loads this way.
- **Tables** are described with `Column` (`ui/table/columns.ts`). A cell says what it is, and the table draws it. Nothing outside `ui/table/engine` knows which table library is used.
- **Actions** (`actions/action.ts`) carry their label, icon, permission, Pro feature and confirm. Menus, buttons and shortcuts are built from them.
- **Panels** use `Panel` (`ui/panel`) for their frame and `ask()` (`ui/confirm`) for a question. While one is open, or rows are selected, new data waits (`data/held.ts`).
- **Parts that start without the app** (Settings, Backblaze, the documentation, the repository windows) are made with `later()` (`ui/later.ts`): they are fetched once the first page stands, or when they are opened before that. First-time setup and the tour load only when they are shown.
- **A fault stays where it is:** each tab and each panel is drawn inside `Contained` (`ui/Contained.tsx`, for panels through `ui/panel/SafePanel.tsx`), which says so in that place and offers to try again.
- **A panel is one `Panel` from its first moment on.** One that swaps a loading frame for another when its data arrives opens again after it was closed in between.
- **Jobs** (anything long that kopia does) start with `startJob` (`panels/job`), which shows the panel. What a finished job makes out of date is in `data/jobs.ts`.
- **Messages:** what a click did goes through `ui/notice`; a lasting problem is a banner (`shell/Banners.tsx`); a view that couldn't load says so in its own place (`ui/ViewError.tsx`).
- **Texts** live in the text files, as whole sentences with plural forms (`_one`, `_other`). A wrong key or a missing value fails `npm run check`. `{{count}}` is written with the user's number format by itself; any other number goes through `format/format.ts` first.
- **Preferences** are saved with `savePrefs`, only what changed.
- **Motion** (`look/motion.css`): a tab waits a moment for its first content before it takes the place of the one before, so what stands in for something still loading is `Loading`, or calls `useStillLoading`. A table's first rows come in softly. A choice inside a page or panel goes in `Settling`, what folds in `Fold` or a plain `<details>`. Nothing that a table has to be laid out again for is animated.
- **Names for tests** are in `ui/testids.ts`.
- **Two layouts:** `phone:` for the phone layout, `touch:` for larger hit areas and anything that would otherwise need a right-click or a hover.
- **The New backup page works nothing out while it draws** (`screens/newbackup`): `choices.ts` keeps what was chosen, `facts.ts` asks about the folders, `plan.ts` is plain functions from both to what is left out and which policies are written, and `usePlan` puts them together for the `parts/`. The layouts in `NewBackup.tsx` only place the parts. Rules go where a folder gets its rules now, never into a list of its own, which would replace those (`writesFor`). A ready-made list is one entry in `lists.ts` and its texts in `newbackup.json`.
- **A page that is no tab** is a slug in `PAGES` (`address/places.ts`) and a line in `shell/Screen.tsx`.
- **What a user dismissed** on the page about all backups is kept by a name for the event, not for the kind of alert (`data/dismissed.ts`), so the same thing happening again is said again.
- **The page about all backups has three layers** (`screens/overview`): `facts/` ask and work things out, `cards/` draw them, and `board/` keeps which cards stand where. A new card is its component, a line in `cards/cards.ts` and a title in `overview.json`; it gets its facts and asks for nothing itself. A layout holds only what the user changed, so a new default reaches everyone else.
- **That page never says that all is well when it can't know.** What couldn't be read is a trouble of its own (`facts/troubles.ts`), and nothing is judged before every place has answered. A new source of facts says how it looks when it fails.
- **A repository that is still new** is asked about in one place (`data/firstIndex.ts`): empty, its first backup runs, or its first index is about to start. Tabs that live on the index are drawn inside `OnceBackedUp` (`shell/NothingYet.tsx`), which says that instead of showing an empty table.
- **What is kept for every window** (table layouts, cards, dismissed alerts) goes through `useKeptLayout(name)`: a change is a function from what is saved to what it becomes, so two windows don't undo each other.
- **Connecting a repository** is made of parts (`panels/repository/fields.tsx`): `useConnection` holds what is filled in and sends it, and the fields are components. The cards for a new place are `NewPlaceFields` (`Kinds.tsx`), the same in setup and in "Add repository". A folder that somebody typed keeps its card, so a suggestion that arrives later never replaces it.
- **A table's description stays the same object** as long as nothing in it changes (`useMemo`, by text rather than by a parsed object), and so do its rows: a new one builds the table anew and loses the selection.
- **What is typed into Search** is read by the server (`backend/server/src/typed.rs`): words, "exact text", `-word`, `OR`, and filters such as `ext:iso`. `inStep` (`screens/search/step.ts`) keeps the boxes and chips in step with the text. Whoever opens Search for one path passes it through `exactly`. A filter that can't be read never makes a list longer.
- **Themes** are the colours of `css/tokens.css` and a `Paint` on top (`look/paint.ts`): a main colour, the nine places it can go, single colours, corners. `look/appearance.ts` has the themes, the user's own ones, and what was changed. `index.html` puts the last paint on the page before the first draw. Text on a colour is chosen by contrast (`look/colour.ts`), never by hand.
- **Why something isn't backed up** (`screens/excluded/why.ts`) is one question with one answer per file: the rule of the closest backup, a limit, or no backup at all. New and changed files are a state and no reason. A click on the status opens the window with all reasons (`WhyWindow.tsx`).
- **"Back this up"** (`panels/excluded/BackUp.tsx`) depends on the reason. For rules, the server works out which policies change and what that adds (`backend/server/src/including.rs`): kopia follows an exception (`!…`) only when it stands after the rule, and cache folders and size limits need a policy on the folder itself. The page writes what the server answered and never makes up a rule.
- **A stopped backup is not a finished one.** `stopped` and `last_whole` of a source say so (`backend/server/src/listing.rs`), and whatever asks whether a folder is backed up in time goes by the last whole one. `screens/dashboard/stopped.ts` has the words, and a time cell's `flag` marks it without needing room.
- **Tools** (`screens/tools`): `Start.tsx` has the cards, each with a figure of the user's own, and `data.ts` the address keys. A drive's recovery is worked out and run by the server (`backend/server/src/recovering.rs`), so that a plan goes on after KopiaLens was closed. `Recovery.tsx` only looks, `PlanPage.tsx` shows a plan that was started.
- **A drive on an earlier day** is a page of its own inside Excluded (`Earlier.tsx`, with its dates in `days.ts`), since a drive's old list doesn't know what was backed up that day.
- **Times of day** that are kept as "22:00" are shown with `format.timeOfDay`, so they follow the user's clock.
- **Choices shown as cards** are `Options` (`ui/Options.tsx`).
- **Copying from a table:** its description names the columns that hold a name, a path and a source (`copy` in `TableSpec`). The "Copy" submenu and Ctrl+C come from that.
- **A new setting the page saves** is a line in `panels/settings/fields.ts`, its texts, and its default in `backend/state/src/defaults.json`.
- **On a home screen:** the files in `pwa/` use relative addresses, since KopiaLens can stand behind a prefix. There is no service worker: it would keep an old page in front of a new server.
- **Add-ons for developers** put their buttons into the phone's side bar with the event in `look/addons.ts`.
