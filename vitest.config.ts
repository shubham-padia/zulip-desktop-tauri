import {defineConfig} from "vitest/config";

// The options in vite.config.ts are only for the app's own page.
export default defineConfig({
    test: {
        setupFiles: "tools/strict-tests.ts",
        coverage: {
            include: ["bridge/**/*.ts", "ui/**/*.ts"],
            exclude: ["bridge/vite.config.ts", "ui/{example_state,main,test_shell}.ts"],
            reporter: ["text"],
            skipFull: true,
            thresholds: {
                "**/!(connection_page|organization_drag|updates).ts": {perFile: true, lines: 100},
                // These have one line each that TypeScript or ESLint asks for, but
                // that the app never reaches.
                "**/{connection_page,organization_drag,updates}.ts": {perFile: true, lines: -1},
            },
        },
    },
});
