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
        // The web views of the oldest supported systems: WebKit on macOS 14 and
        // Linux, and WebView2. Newer CSS, such as light-dark(), is compiled for
        // them. Keep this the same as the versions in tauri.conf.json and
        // tauri.linux.conf.json.
        target: ["safari17", "chrome123"],
    },
});
