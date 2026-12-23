import {defineConfig} from "vitest/config";

// The options in vite.config.ts are only for the app's own page.
export default defineConfig({
    test: {setupFiles: "tools/strict-tests.ts"},
});
