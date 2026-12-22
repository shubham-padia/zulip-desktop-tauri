import {defineConfig} from "vite";

export default defineConfig({
    root: "ui",
    // Keep the messages of cargo on the screen.
    clearScreen: false,
    server: {
        // tauri.conf.json has the same port.
        port: 1420,
        strictPort: true,
    },
    build: {
        outDir: "../dist/ui",
        emptyOutDir: true,
        // The oldest supported versions of macOS and WebKitGTK.
        target: "safari17",
    },
});
