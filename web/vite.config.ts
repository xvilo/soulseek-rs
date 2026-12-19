import { searchForWorkspaceRoot } from "vite";
import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  server: {
    // The fonts are the desktop app's, outside this folder.
    fs: { allow: [searchForWorkspaceRoot(process.cwd()), "../crates/slsk-gui/assets/fonts"] },
    proxy: {
      "/api": { target: "http://127.0.0.1:2280", ws: true },
    },
  },
  test: {
    environment: "node",
  },
});
