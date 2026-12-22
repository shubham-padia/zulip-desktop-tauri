import {defineConfig} from "vite";

// Builds one script, which the app adds to the page of each organization.
export default defineConfig({
    root: "bridge",
    build: {
        outDir: "../dist/bridge",
        emptyOutDir: true,
        target: "safari17",
        // Other people read this script in their developer tools.
        minify: false,
        lib: {
            entry: "main.ts",
            formats: ["iife"],
            name: "zulip_desktop",
            fileName: () => "bridge.js",
        },
    },
});
