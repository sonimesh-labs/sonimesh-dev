# Desktop UI

Vue/Vite interface with a standalone Tauri Windows shell. The browser preview
uses synthetic state. The shell provides output controls and launches the
separate controlled-lab listener; preview controls are not live audio features.

```powershell
npm ci
npm test
npm run build
npm run dev
```

Use [Build](../../docs/build.md) to package the shell with its listener and
Android lab APK. `src/bridge.ts` carries low-rate commands and state only;
PCM, encoded audio, and keys stay out of the UI bridge.
