# Cognis Web

Next.js frontend and API proxy routes for Cognis.

## Development

```powershell
npm install
npm run dev
```

Open `http://localhost:3000`.

The web app expects the Rust core to be reachable through `CORE_URL`, which
defaults to `http://localhost:8080`.

## Scripts

- `npm run dev` - start the local Next.js dev server
- `npm run build` - create a production build
- `npm run start` - serve the production build
- `npm run lint` - run ESLint
