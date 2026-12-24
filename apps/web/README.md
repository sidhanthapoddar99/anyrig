# anyrig's web app

One Vite app, served by the `anyrig` program itself. `ctl build` writes `dist/`, and the Rust build packs that folder into the program, so it runs with no Node and no web server.

- Develop it with `ctl dev web`, or `ctl dev` for the service as well. The dev server sends `/api` to the service. The ports are in the root `.env`; this app has no env file of its own.
- Test it with `bun run test`, and check it with `bun run typecheck` and `bun run lint`.
- `src/routes/-ready.ts` lists the pages that work. Every other page of the menu is drawn by `src/modules/planned/` from its description. A test holds the list to `apps/anyrig/schemas/samples/pages.json`.
- `src/lib/hooks/use-service.ts` keeps the numbers fresh and signs in. Everything else reads them with `useSnapshot()`.
- `src/lib/api/` is the only place that calls the service. It checks every answer, so the pages never see a shape they do not know.
- The logo comes from the root `assets/` folder. `public/favicon.svg` is the one image kept here.
