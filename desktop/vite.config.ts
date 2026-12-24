import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    strictPort: true,
    port: 1420,
    watch: {
      // Rust compilers create temporary locked executables in this directory
      // on Windows; Vite must never attempt to watch them (EBUSY).
      ignored: [
        "**/src-tauri/target",
        "**/src-tauri/target/**",
        "**/target",
        "**/target/**",
      ],
    },
  },
  envPrefix: ["VITE_", "TAURI_"],
});
