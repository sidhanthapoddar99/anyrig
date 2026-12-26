# anyrig's web app

One Vite app, served by the `anyrig` program itself. `ctl build` writes `dist/`, and the Rust build packs that folder into the program, so it runs with no Node and no web server.

- Develop it with `ctl dev web`, or `ctl dev` for the service as well. The dev server sends `/api` to the service. The ports are in the root `.env`; this app has no env file of its own.
- From the repo root, run `fastgate run web.unit` for Vitest. Use `fastgate gate --delta main` to check the branch, including types, lint and the web build when affected.
- `src/routes/-ready.ts` lists the pages that work. Every other page of the menu is drawn by `src/modules/planned/` from its description. A test holds the list to `apps/anyrig/schemas/samples/pages.json`.
- `src/lib/hooks/use-service.ts` keeps the numbers fresh and signs in. Everything else reads them with `useSnapshot()`.
- `src/lib/api/` is the only place that calls the service. It checks every answer, so the pages never see a shape they do not know.
- The logo comes from the root `assets/` folder. `public/favicon.svg` is the one image kept here.

## What a page looks like

- Sizes are those of the Claude console: a header of 48 px, a sidebar of 256 px, rows of 36 px, buttons and inputs of 28 px, pages of 968 px and settings of 768 px. Black and white carry the look. Colour is only for a state, always beside a word, and there is one colour for charts.
- Type sizes: `text-sm` for content, `text-xs` for meta, `text-title` for a page's name, `text-heading` for a part of it, `text-number` for the number in a card. The last three bring their own weight, so no component sets one but to take it away from a table's head.
- An amount, a time, a date or a size never breaks over two lines, because half a price reads as another price. All digits have one width, because the font hides the dot of $7.12 otherwise. `lib/time.ts` and `lib/size.ts` join their parts with spaces that do not break, and a column of numbers never breaks inside a word.
- A list goes by its own width, not by the window's, because the menu takes a part of the window. It says what it needs, and with less room its rows are stacked by the `stacked:` variant of `globals.css`. With `beside:` the facts of a stacked row stand side by side while there is room.
